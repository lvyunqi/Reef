//! Aggregate value construction, projection and storage helpers (split from `codegen.rs`).
use super::*;
impl FunctionGen<'_, '_> {
    /// Returns an owned snapshot of a value: an aggregate's bytes are copied
    /// into a fresh stack slot so later side effects cannot mutate a value
    /// already produced; scalars already travel by SSA value.
    pub(super) fn snapshot_value(&mut self, value: Value, ty: HType) -> Value {
        match aggregate_size(ty) {
            Some(size) => {
                let dest = self.value_slot(size);
                self.copy_bytes(dest, value, size);
                dest
            }
            None => value,
        }
    }
    /// Emits a record construction: each field value is evaluated and written
    /// into the fresh stack slot in declaration order before the next field
    /// runs (`memcpy` for nested records, word store for scalars), so a later
    /// field's side effect cannot overwrite a nested field already stored.
    pub(super) fn construct(&mut self, record: &'static RecordType, args: &[hir::Expr]) -> Value {
        let dest = self.record_slot(record);
        for (field, arg) in record.fields.iter().zip(args.iter()) {
            let value = self.expr(arg);
            match aggregate_size(field.ty) {
                Some(size) => {
                    let field_dest = self.record_address(dest, field.offset);
                    self.copy_bytes(field_dest, value, size);
                }
                None => {
                    self.b
                        .ins()
                        .store(MemFlagsData::trusted(), value, dest, field.offset as i32);
                }
            }
        }
        dest
    }
    /// Emits a field projection: the value of a scalar field, or the address
    /// of a nested record field.
    pub(super) fn field(&mut self, base: &hir::Expr, offset: u32, ty: HType) -> Value {
        let base_ptr = self.expr(base);
        if self.terminated {
            self.ensure_open();
        }
        match aggregate_size(ty) {
            Some(_) => self.record_address(base_ptr, offset),
            _ => self
                .b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), base_ptr, offset as i32),
        }
    }
    /// Creates a stack slot for one record value, aligned to 8 bytes, and
    /// returns its address as an `I64` pointer.
    pub(super) fn record_slot(&mut self, record: &'static RecordType) -> Value {
        self.value_slot(record.size)
    }
    /// Creates a stack slot of `size` bytes aligned to 8 bytes, returning its
    /// address as an `I64` pointer.
    pub(super) fn value_slot(&mut self, size: u32) -> Value {
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            size.max(8),
            3,
        ));
        self.b.ins().stack_addr(types::I64, slot, 0i32)
    }
    /// Returns the address of the field at `offset` bytes inside the record
    /// storage at `base`.
    pub(super) fn record_address(&mut self, base: Value, offset: u32) -> Value {
        if offset == 0 {
            return base;
        }
        let offset_value = self.iconst(i64::from(offset));
        self.b.ins().iadd(base, offset_value)
    }
    /// Copies `bytes` bytes from `source` to `dest` with one `memcpy` call.
    pub(super) fn copy_bytes(&mut self, dest: Value, source: Value, bytes: u32) {
        let count = self.iconst(i64::from(bytes));
        let call = self.b.ins().call(self.memcpy_ref, &[dest, source, count]);
        let _ = self.b.inst_results(call);
    }
    /// Emits a variant or `Option` construction: tag word at offset 0, then
    /// payload at offset 8 (inactive payload bytes zeroed first).
    pub(super) fn construct_variant(
        &mut self,
        variant: &'static crate::hir::VariantType,
        tag: u32,
        payload: Option<&hir::Expr>,
    ) -> Value {
        let value = payload.map(|expr| self.expr(expr));
        if self.terminated {
            self.ensure_open();
        }
        let dest = self.value_slot(variant.size);
        let tag_val = self.iconst(i64::from(tag));
        self.b
            .ins()
            .store(MemFlagsData::trusted(), tag_val, dest, 0i32);
        if variant.size > 8 {
            self.zero_bytes(dest, variant.size - 8);
        }
        if let Some(value) = value {
            let payload_ty = variant
                .case_by_tag(tag)
                .and_then(|case| case.payload)
                .unwrap_or(HType::Int);
            if let Some(size) = aggregate_size(payload_ty) {
                let field_dest = self.record_address(dest, 8);
                self.copy_bytes(field_dest, value, size);
            } else {
                self.b
                    .ins()
                    .store(MemFlagsData::trusted(), value, dest, 8i32);
            }
        }
        dest
    }
    /// Zeroes the payload area (after the 8-byte tag) of `size - 8` bytes at
    /// `base` in 8-byte words.
    pub(super) fn zero_bytes(&mut self, base: Value, bytes: u32) {
        let zero = self.iconst(0);
        let mut offset = 0u32;
        while offset < bytes {
            #[cfg(test)]
            record_propagate_store(offset + 8, 8, true);
            let addr = self.record_address(base, offset + 8);
            self.b
                .ins()
                .store(MemFlagsData::trusted(), zero, addr, 0i32);
            offset += 8;
        }
    }
}
