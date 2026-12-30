//! `print` formatting, stack-buffer staging and decimal integer lowering.
//!
//! Split from `codegen.rs` to keep each lowering module focused. Every
//! `print` site in a function shares one bounded stack buffer and stages
//! expression arguments per nesting depth so partial writes and nested
//! `print` arguments cannot overwrite live values.

use super::*;

impl<'a, 'f> FunctionGen<'a, 'f> {
    /// Returns the function's print buffer, creating it on first use.
    ///
    /// Every `print` site in the function shares this one stack slot, so many
    /// print statements do not add a buffer each to the frame, and the slot is
    /// only as large as this function's widest `print` line.
    fn print_buffer_slot(&mut self) -> StackSlot {
        match self.print_buffer {
            Some(slot) => slot,
            None => {
                let slot = self.b.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    self.print_buffer_size as u32,
                    3,
                ));
                self.print_buffer = Some(slot);
                slot
            }
        }
    }

    /// Returns the shared print-argument staging slot for active nesting
    /// depth `depth`, creating it on first use. Sequential `print` sites at
    /// the same depth reuse the same slot; a nested `print` inside an outer
    /// `print`'s argument evaluation gets a distinct slot for its own depth.
    fn print_staging_slot(&mut self, depth: usize) -> StackSlot {
        while self.print_staging.len() <= depth {
            self.print_staging.push(None);
        }
        if let Some(slot) = self.print_staging[depth] {
            return slot;
        }
        let count = self
            .print_staging_sizes
            .get(depth)
            .copied()
            .unwrap_or(1)
            .max(1);
        let bytes = (std::mem::size_of::<i64>() * count) as u32;
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            bytes,
            3,
        ));
        #[cfg(test)]
        note_staging_slot(bytes);
        self.print_staging[depth] = Some(slot);
        slot
    }

    /// Returns the function's 24-byte integer digit scratch slot, creating
    /// it on first use; every `print_int` site shares it.
    fn int_scratch_slot(&mut self) -> StackSlot {
        match self.int_scratch {
            Some(slot) => slot,
            None => {
                let slot = self.b.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    24,
                    0,
                ));
                self.int_scratch = Some(slot);
                slot
            }
        }
    }

    /// Evaluates the non-literal arguments of a `print` left to right and
    /// stages them in the stack slot reserved for the current `print` nesting
    /// depth, so their SSA values do not stay live across all the formatting
    /// blocks of later arguments. Sequential `print` sites at the same depth
    /// share one slot; nested `print` calls inside argument evaluation run at
    /// `active_print_depth + 1` and use their own depth's slot, never
    /// overwriting an argument already staged for this `print`.
    /// Returns `None` when there are no expression arguments to stage.
    fn stage_print_arguments(&mut self, args: &[hir::PrintArg]) -> Option<StackSlot> {
        let staging = if args.iter().any(|arg| matches!(arg, hir::PrintArg::Expr(_))) {
            Some(self.print_staging_slot(self.active_print_depth))
        } else {
            None
        };
        let mut staging_index = 0usize;
        self.active_print_depth += 1;
        for arg in args {
            if let hir::PrintArg::Expr(expr) = arg {
                let value = self.expr(expr);
                if let Some(slot) = staging {
                    let offset = (std::mem::size_of::<i64>() * staging_index) as i32;
                    self.b.ins().stack_store(types::I64, value, slot, offset);
                }
                staging_index += 1;
            }
        }
        self.active_print_depth -= 1;
        staging
    }

    /// Emits a `print` call: formats all arguments into the function's
    /// fixed-size stack buffer and writes the buffer plus a trailing newline,
    /// retrying partial writes. A line longer than the buffer is written in
    /// several chunks, so the stack frame does not grow with the source text.
    pub(super) fn print(&mut self, args: &[hir::PrintArg]) -> Value {
        let staging = self.stage_print_arguments(args);
        let slot = self.print_buffer_slot();
        let base = self.b.ins().stack_addr(types::I64, slot, 0i32);
        let zero = self.iconst(0);
        self.b.def_var(self.temps.print_pos, zero);
        // A line whose worst case fits the buffer never needs a room check: the
        // whole line is formatted straight-line and written with one call. Only
        // a line that can outgrow the buffer reserves room as it goes, which
        // keeps one `write` for every line that fits (REQ-064) and keeps the
        // block count of an ordinary `print` constant.
        let fits = print_line_width(args) <= self.print_buffer_size;
        let mut staging_index = 0usize;
        for arg in args {
            match arg {
                // A literal chunk needs room only when the line can outgrow the
                // buffer; a line that fits is copied straight through.
                hir::PrintArg::Str(bytes) => self.print_bytes(base, bytes, !fits),
                hir::PrintArg::Expr(expr) => {
                    // Read the staged result back: the value computed above is
                    // dead as soon as it is stored, so its live range does not
                    // reach this site.
                    let value = match staging {
                        Some(slot) => {
                            let offset = (std::mem::size_of::<i64>() * staging_index) as i32;
                            self.b
                                .ins()
                                .stack_load(types::I64, types::I64, slot, offset)
                        }
                        None => self.iconst(0),
                    };
                    staging_index += 1;
                    match expr.ty {
                        HType::Bool => {
                            if !fits {
                                self.ensure_print_room(base, 5);
                            }
                            self.print_bool(base, value);
                        }
                        HType::Int => {
                            if !fits {
                                // Reserve the space the value actually needs, so
                                // a flush lands between values rather than
                                // splitting one.
                                let width = self.int_width(value);
                                self.ensure_print_room_value(base, width);
                            }
                            self.print_int(base, value);
                        }
                        HType::Unit | HType::Record(_) | HType::Variant(_) => {}
                    }
                }
            }
        }
        if !fits {
            self.ensure_print_room(base, 1);
        }
        let pos = self.b.use_var(self.temps.print_pos);
        let newline_at = self.b.ins().iadd(base, pos);
        let newline = self.b.ins().iconst(types::I8, 10i64);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), newline, newline_at, 0i32);
        let one = self.iconst(1);
        let length = self.b.ins().iadd(pos, one);
        let fd = self.b.ins().iconst(types::I32, 1i64);
        self.write_all(fd, base, length);
        self.iconst(0)
    }

    /// Appends a string literal to the print buffer in bounded chunks.
    ///
    /// The bytes live in the object's read-only data; each chunk is copied
    /// into the print buffer with one `memcpy` call. When `check_room` is
    /// false the caller has already proved the whole line fits the buffer, so
    /// no flush is possible and no room check is emitted.
    fn print_bytes(&mut self, base: Value, bytes: &[u8], check_room: bool) {
        let index =
            literal_index(self.literals, bytes).expect("string literal is in the literal table");
        let symbol = *self
            .literal_refs
            .get(&index)
            .expect("string literal reference is declared");
        let address = self.b.ins().symbol_value(types::I64, symbol);
        let mut offset: usize = 0;
        for chunk in bytes.chunks(self.print_buffer_size) {
            if check_room {
                self.ensure_print_room(base, chunk.len());
            }
            let start = self.b.use_var(self.temps.print_pos);
            let dest = self.b.ins().iadd(base, start);
            let offset_value = self.iconst(offset as i64);
            let src = self.b.ins().iadd(address, offset_value);
            let count = self.iconst(chunk.len() as i64);
            let call = self.b.ins().call(self.memcpy_ref, &[dest, src, count]);
            let _ = self.b.inst_results(call);
            let length = self.iconst(chunk.len() as i64);
            let next = self.b.ins().iadd(start, length);
            self.b.def_var(self.temps.print_pos, next);
            offset += chunk.len();
        }
    }

    /// Flushes the print buffer to standard output and resets its cursor.
    fn flush_print(&mut self, base: Value) {
        let pos = self.b.use_var(self.temps.print_pos);
        let fd = self.b.ins().iconst(types::I32, 1i64);
        self.write_all(fd, base, pos);
        let zero = self.iconst(0);
        self.b.def_var(self.temps.print_pos, zero);
    }

    /// Makes room for `need` more bytes in the print buffer, flushing it
    /// first when it is nearly full.
    fn ensure_print_room(&mut self, base: Value, need: usize) {
        #[cfg(test)]
        note_room_check();
        let pos = self.b.use_var(self.temps.print_pos);
        let limit = self.iconst((self.print_buffer_size - need) as i64);
        let full = self.b.ins().icmp(IntCC::SignedGreaterThan, pos, limit);
        let flush_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(full, flush_block, ok_block);
        self.enter(flush_block);
        self.flush_print(base);
        self.jump(ok_block);
        self.enter(ok_block);
    }

    /// Makes room for a runtime number of bytes in the print buffer.
    ///
    /// `ensure_print_room` reserves a worst-case width known at compile time,
    /// which can flush a line that would have fitted. This variant compares
    /// against the width the value actually has, so a line that fits is left
    /// for a single `write` (REQ-064).
    fn ensure_print_room_value(&mut self, base: Value, need: Value) {
        #[cfg(test)]
        note_room_check();
        let pos = self.b.use_var(self.temps.print_pos);
        let room = self.iconst(self.print_buffer_size as i64);
        let free = self.b.ins().isub(room, need);
        let full = self.b.ins().icmp(IntCC::SignedGreaterThan, pos, free);
        let flush_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(full, flush_block, ok_block);
        self.enter(flush_block);
        self.flush_print(base);
        self.jump(ok_block);
        self.enter(ok_block);
    }

    /// Returns the number of bytes the decimal form of `value` occupies,
    /// including its sign when the value is negative.
    ///
    /// The count is a straight-line sum of comparisons against powers of ten,
    /// so it cannot undercount and needs no loop or temporary. `value` is
    /// compared as unsigned because the magnitude of `i64::MIN` does not fit in
    /// a signed 64-bit integer.
    fn int_width(&mut self, value: Value) -> Value {
        let zero = self.iconst(0);
        let negative = self.b.ins().icmp(IntCC::SignedLessThan, value, zero);
        let mut width = self.b.ins().uextend(types::I64, negative);
        let negated = self.b.ins().ineg(value);
        let magnitude = self.b.ins().select(negative, negated, value);
        let one = self.iconst(1);
        width = self.b.ins().iadd(width, one);
        for power in [
            10,
            100,
            1_000,
            10_000,
            100_000,
            1_000_000,
            10_000_000,
            100_000_000,
            1_000_000_000,
            10_000_000_000,
            100_000_000_000,
            1_000_000_000_000,
            10_000_000_000_000,
            100_000_000_000_000,
            1_000_000_000_000_000,
            10_000_000_000_000_000,
            100_000_000_000_000_000,
            1_000_000_000_000_000_000,
        ] {
            let limit = self.iconst(power);
            let at_least = self
                .b
                .ins()
                .icmp(IntCC::UnsignedGreaterThanOrEqual, magnitude, limit);
            let at_least = self.b.ins().uextend(types::I64, at_least);
            width = self.b.ins().iadd(width, at_least);
        }
        width
    }

    /// Writes every byte of a buffer to a file descriptor by calling the
    /// object file's shared `write_all` helper.
    ///
    /// A `write` may accept only part of a buffer (REQ-064); the helper retries
    /// the remaining bytes, so a print or trap site carries one call instead of
    /// a copy of the retry loop and its blocks.
    pub(super) fn write_all(&mut self, fd: Value, buffer: Value, length: Value) {
        let write_ref = self.write_ref;
        let call = self.b.ins().call(write_ref, &[fd, buffer, length]);
        let _ = self.b.inst_results(call);
    }

    /// Appends `true` or `false` for a boolean value to the print buffer.
    fn print_bool(&mut self, base: Value, value: Value) {
        let true_block = self.b.create_block();
        let false_block = self.b.create_block();
        let done_block = self.b.create_block();
        self.brif(value, true_block, false_block);
        self.enter(true_block);
        self.print_str(base, b"true");
        self.jump(done_block);
        self.enter(false_block);
        self.print_str(base, b"false");
        self.jump(done_block);
        self.enter(done_block);
    }

    /// Appends a literal byte string to the print buffer.
    fn print_str(&mut self, base: Value, bytes: &[u8]) {
        let mut pos = self.b.use_var(self.temps.print_pos);
        for byte in bytes {
            let value = self.b.ins().iconst(types::I8, *byte as i64);
            let address = self.b.ins().iadd(base, pos);
            self.b
                .ins()
                .store(MemFlagsData::trusted(), value, address, 0i32);
            let one = self.iconst(1);
            pos = self.b.ins().iadd(pos, one);
        }
        self.b.def_var(self.temps.print_pos, pos);
    }

    /// Appends the decimal form of an integer value to the print buffer.
    fn print_int(&mut self, base: Value, value: Value) {
        let zero = self.iconst(0);
        let is_negative = self.b.ins().icmp(IntCC::SignedLessThan, value, zero);
        let is_negative = self.b.ins().uextend(types::I64, is_negative);
        let minus = self.b.ins().iconst(types::I8, 45i64);
        let blank = self.b.ins().iconst(types::I8, 0i64);
        let sign = self.b.ins().select(is_negative, minus, blank);
        let pos = self.b.use_var(self.temps.print_pos);
        let sign_at = self.b.ins().iadd(base, pos);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), sign, sign_at, 0i32);
        let one = self.iconst(1);
        let advance = self.b.ins().select(is_negative, one, zero);
        let pos = self.b.ins().iadd(pos, advance);
        self.b.def_var(self.temps.print_pos, pos);
        let negated = self.b.ins().ineg(value);
        let magnitude = self.b.ins().select(is_negative, negated, value);
        self.b.def_var(self.temps.print_mag, magnitude);
        let twenty_four = self.iconst(24);
        self.b.def_var(self.temps.print_idx, twenty_four);
        let scratch = self.int_scratch_slot();
        let scratch_base = self.b.ins().stack_addr(types::I64, scratch, 0i32);
        let digits_block = self.b.create_block();
        let copy_block = self.b.create_block();
        let done_block = self.b.create_block();
        self.jump(digits_block);
        self.enter(digits_block);
        let idx = self.b.use_var(self.temps.print_idx);
        let minus_one = self.iconst(-1);
        let idx = self.b.ins().iadd(idx, minus_one);
        self.b.def_var(self.temps.print_idx, idx);
        let magnitude = self.b.use_var(self.temps.print_mag);
        let ten = self.iconst(10);
        let digit = self.b.ins().urem(magnitude, ten);
        let quotient = self.b.ins().udiv(magnitude, ten);
        self.b.def_var(self.temps.print_mag, quotient);
        let forty_eight = self.iconst(48);
        let digit = self.b.ins().iadd(digit, forty_eight);
        let digit_at = self.b.ins().iadd(scratch_base, idx);
        let digit_byte = self.b.ins().ireduce(types::I8, digit);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), digit_byte, digit_at, 0i32);
        let zero = self.iconst(0);
        let more = self.b.ins().icmp(IntCC::NotEqual, quotient, zero);
        self.brif(more, digits_block, copy_block);
        self.enter(copy_block);
        let idx = self.b.use_var(self.temps.print_idx);
        let digit_at = self.b.ins().iadd(scratch_base, idx);
        let digit_byte = self
            .b
            .ins()
            .load(types::I8, MemFlagsData::trusted(), digit_at, 0i32);
        let pos = self.b.use_var(self.temps.print_pos);
        let out_at = self.b.ins().iadd(base, pos);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), digit_byte, out_at, 0i32);
        let one = self.iconst(1);
        let pos = self.b.ins().iadd(pos, one);
        self.b.def_var(self.temps.print_pos, pos);
        let idx = self.b.ins().iadd(idx, one);
        self.b.def_var(self.temps.print_idx, idx);
        let twenty_four = self.iconst(24);
        let below = self.b.ins().icmp(IntCC::SignedLessThan, idx, twenty_four);
        self.brif(below, copy_block, done_block);
        self.enter(done_block);
    }
}
