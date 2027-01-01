//! Expression, operator, branch and match lowering (split from `codegen.rs`).
use super::*;
impl FunctionGen<'_, '_> {
    /// Emits an expression and returns the machine value that holds it.
    ///
    /// Unit-typed expressions produce a dummy zero value that callers
    /// discard.
    pub(super) fn expr(&mut self, expr: &hir::Expr) -> Value {
        match &expr.kind {
            hir::ExprKind::Int(value) => self.b.ins().iconst(types::I64, *value),
            hir::ExprKind::Bool(value) => {
                let value = if *value { 1 } else { 0 };
                self.b.ins().iconst(types::I64, value)
            }
            hir::ExprKind::Var(slot) => self.read_slot(*slot),
            hir::ExprKind::Call { function, args } => self.call(*function, args, expr.ty),
            hir::ExprKind::Binary {
                op,
                op_location,
                lhs,
                rhs,
            } => self.binary(op, op_location, lhs, rhs),
            hir::ExprKind::Unary {
                op,
                op_location,
                operand,
            } => self.unary(op, op_location, operand),
            hir::ExprKind::Print { args } => self.print(args),
            hir::ExprKind::If {
                branches,
                else_block,
            } => self.if_expression(branches, else_block.as_deref(), expr.ty),
            hir::ExprKind::Block(block) => self.block_expression(block),
            hir::ExprKind::Construct { record, args } => self.construct(record, args),
            hir::ExprKind::Field { base, offset } => self.field(base, *offset, expr.ty),
            hir::ExprKind::VariantCase {
                variant,
                tag,
                payload,
            } => self.construct_variant(variant, *tag, payload.as_deref()),
            hir::ExprKind::Match {
                scrutinee,
                arms,
                completes,
            } => self.match_expression(scrutinee, arms, *completes, expr.ty),
            hir::ExprKind::Propagate { operand, error_ty } => {
                self.propagate_expression(operand, *error_ty, expr.ty)
            }
        }
    }
    /// Emits a block expression: its statements run in source order and its
    /// tail value, when present, is the expression's value. A block without
    /// a tail only reaches here in a unit position, where the value is a
    /// dummy zero; a value-position block always has a tail because the
    /// checker rejects a unit block there.
    pub(super) fn block_expression(&mut self, block: &hir::Block) -> Value {
        for statement in &block.statements {
            self.statement(statement);
        }
        // A statement may have terminated the current block (a return, break
        // or continue); continue in a fresh block so the tail still emits.
        self.ensure_open();
        match &block.tail {
            Some(tail) => self.expr(tail),
            None => self.iconst(0),
        }
    }
    /// Emits an `if` expression: each condition selects its branch in turn,
    /// a continuing branch contributes its value to the join block, and the
    /// `else` block supplies the last path. A branch that always returns,
    /// breaks or continues has already terminated its block and adds no join
    /// operand. A unit-typed `if` joins nothing and returns a dummy zero.
    pub(super) fn if_expression(
        &mut self,
        branches: &[(hir::Expr, hir::Block)],
        else_block: Option<&hir::Block>,
        ty: HType,
    ) -> Value {
        if ty == HType::Unit {
            self.if_statement(branches, else_block);
            return self.iconst(0);
        }
        let mut join: Option<Block> = None;
        for (cond, block) in branches {
            let cond_value = self.expr(cond);
            let body_block = self.b.create_block();
            let next_block = self.b.create_block();
            self.brif(cond_value, body_block, next_block);
            self.enter(body_block);
            if let Some(value) = self.branch_value(block) {
                let target = join_target(&mut self.b, &mut join);
                self.b.ins().jump(target, &[BlockArg::Value(value)]);
            }
            self.enter(next_block);
        }
        if let Some(block) = else_block
            && let Some(value) = self.branch_value(block)
        {
            let target = join_target(&mut self.b, &mut join);
            self.b.ins().jump(target, &[BlockArg::Value(value)]);
        }
        match join {
            Some(block) => {
                self.enter(block);
                self.b.block_params(block)[0]
            }
            None => {
                // Every path has left the function or loop: no value reaches
                // the join. Continue lowering in an unreachable block so a
                // caller can still emit its closing terminator.
                self.ensure_open();
                self.iconst(0)
            }
        }
    }
    /// Emits one continuing branch of a value `if`: its statements, then its
    /// tail value. Returns `None` when the branch has already left the
    /// function or loop and so contributes no value to the join.
    pub(super) fn branch_value(&mut self, block: &hir::Block) -> Option<Value> {
        for statement in &block.statements {
            self.statement(statement);
        }
        if self.terminated {
            return None;
        }
        match &block.tail {
            Some(tail) => Some(self.expr(tail)),
            None => {
                // A branch that left the function or loop through an
                // unreachable path (such as the exit of a loop with no
                // break) has no tail to join; end that path at a trap.
                self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
                self.terminated = true;
                None
            }
        }
    }
    /// Emits a checked binary operation, including short-circuit evaluation.
    pub(super) fn binary(
        &mut self,
        op: &BinOp,
        op_location: &Location,
        lhs: &hir::Expr,
        rhs: &hir::Expr,
    ) -> Value {
        match op {
            BinOp::And => {
                let left = self.expr(lhs);
                let zero = self.iconst(0);
                self.b.def_var(self.temps.and_tmp, zero);
                let rhs_block = self.b.create_block();
                let done_block = self.b.create_block();
                self.brif(left, rhs_block, done_block);
                self.enter(rhs_block);
                let right = self.expr(rhs);
                let tmp = self.temps.and_tmp;
                self.b.def_var(tmp, right);
                self.jump(done_block);
                self.enter(done_block);
                let tmp = self.temps.and_tmp;
                self.b.use_var(tmp)
            }
            BinOp::Or => {
                let left = self.expr(lhs);
                let one = self.iconst(1);
                self.b.def_var(self.temps.or_tmp, one);
                let rhs_block = self.b.create_block();
                let done_block = self.b.create_block();
                self.brif(left, done_block, rhs_block);
                self.enter(rhs_block);
                let right = self.expr(rhs);
                let tmp = self.temps.or_tmp;
                self.b.def_var(tmp, right);
                self.jump(done_block);
                self.enter(done_block);
                let tmp = self.temps.or_tmp;
                self.b.use_var(tmp)
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let (result, overflow) = match op {
                    BinOp::Add => self.b.ins().sadd_overflow(left, right),
                    BinOp::Sub => self.b.ins().ssub_overflow(left, right),
                    _ => self.b.ins().smul_overflow(left, right),
                };
                let overflow = self.b.ins().uextend(types::I64, overflow);
                self.trap_if(overflow, "integer overflow", op_location);
                result
            }
            BinOp::Div | BinOp::Rem => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let zero = self.iconst(0);
                let is_zero = self.b.ins().icmp(IntCC::Equal, right, zero);
                let is_zero = self.b.ins().uextend(types::I64, is_zero);
                self.trap_if(is_zero, "division by zero", op_location);
                let min = self.iconst(i64::MIN);
                let neg_one = self.iconst(-1);
                let left_is_min = self.b.ins().icmp(IntCC::Equal, left, min);
                let right_is_neg_one = self.b.ins().icmp(IntCC::Equal, right, neg_one);
                let left_is_min = self.b.ins().uextend(types::I64, left_is_min);
                let right_is_neg_one = self.b.ins().uextend(types::I64, right_is_neg_one);
                let overflow = self.b.ins().band(left_is_min, right_is_neg_one);
                self.trap_if(overflow, "integer overflow", op_location);
                match op {
                    BinOp::Div => self.b.ins().sdiv(left, right),
                    _ => self.b.ins().srem(left, right),
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let condition = match op {
                    BinOp::Eq => IntCC::Equal,
                    BinOp::Ne => IntCC::NotEqual,
                    BinOp::Lt => IntCC::SignedLessThan,
                    BinOp::Le => IntCC::SignedLessThanOrEqual,
                    BinOp::Gt => IntCC::SignedGreaterThan,
                    _ => IntCC::SignedGreaterThanOrEqual,
                };
                let compared = self.b.ins().icmp(condition, left, right);
                self.b.ins().uextend(types::I64, compared)
            }
        }
    }
    /// Emits a checked unary operation.
    pub(super) fn unary(
        &mut self,
        op: &UnOp,
        op_location: &Location,
        operand: &hir::Expr,
    ) -> Value {
        let value = self.expr(operand);
        match op {
            UnOp::Neg => {
                let min = self.iconst(i64::MIN);
                let is_min = self.b.ins().icmp(IntCC::Equal, value, min);
                let is_min = self.b.ins().uextend(types::I64, is_min);
                self.trap_if(is_min, "integer overflow", op_location);
                self.b.ins().ineg(value)
            }
            UnOp::Not => {
                let zero = self.iconst(0);
                let is_zero = self.b.ins().icmp(IntCC::Equal, value, zero);
                self.b.ins().uextend(types::I64, is_zero)
            }
        }
    }
    /// Emits postfix `?` (M2 edition): evaluates the operand once, reads its
    /// tag at offset 0; tag 1 (`Err`) copies the error payload into the
    /// enclosing function's `Result` return destination (tag `1`) and returns
    /// early, while tag 0 (`Ok`) continues and yields the `Ok` payload `ty`.
    pub(super) fn propagate_expression(
        &mut self,
        operand: &hir::Expr,
        error_ty: HType,
        ty: HType,
    ) -> Value {
        let source = self.expr(operand);
        if self.terminated {
            self.ensure_open();
        }
        let return_record = self
            .return_record
            .expect("checker guarantees `?` only in a Result-returning function");
        let tag = self
            .b
            .ins()
            .load(types::I64, MemFlagsData::trusted(), source, 0i32);
        let one = self.iconst(1);
        let is_err = self.b.ins().icmp(IntCC::Equal, tag, one);
        let fail_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(is_err, fail_block, ok_block);

        self.enter(fail_block);
        #[cfg(test)]
        begin_propagate_zero_trace(return_record.size);
        if return_record.size > 8 {
            // Zero the entire payload area first so inactive payload bytes
            // beyond the error value never retain stale destination bytes,
            // matching ordinary variant construction (compiler.md layout).
            self.zero_bytes(return_record.dest, return_record.size - 8);
        }
        self.b
            .ins()
            .store(MemFlagsData::trusted(), one, return_record.dest, 0i32);
        #[cfg(test)]
        record_propagate_store(0, 8, false);
        let src_err = self.record_address(source, 8);
        let dst_err = self.record_address(return_record.dest, 8);
        match aggregate_size(error_ty) {
            Some(size) => {
                self.copy_bytes(dst_err, src_err, size);
            }
            None => {
                let err_word =
                    self.b
                        .ins()
                        .load(types::I64, MemFlagsData::trusted(), src_err, 0i32);
                self.b
                    .ins()
                    .store(MemFlagsData::trusted(), err_word, dst_err, 0i32);
            }
        }
        #[cfg(test)]
        record_propagate_store(8, 8, false);
        self.b.ins().return_(&[]);
        self.terminated = true;

        self.enter(ok_block);
        let src_ok = self.record_address(source, 8);
        match aggregate_size(ty) {
            Some(size) => {
                let snapshot = self.value_slot(size);
                self.copy_bytes(snapshot, src_ok, size);
                snapshot
            }
            None => self
                .b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), src_ok, 0i32),
        }
    }
    /// Emits a checked `match` expression: the scrutinee is evaluated once,
    /// its tag (or `Bool`/`Int` value) branches to the matching arm block, and
    /// continuing arms join into `join_block`.
    pub(super) fn match_expression(
        &mut self,
        scrutinee: &hir::Expr,
        arms: &[hir::MatchArm],
        completes: bool,
        ty: HType,
    ) -> Value {
        let scrutinee_val = self.expr(scrutinee);
        if self.terminated {
            self.ensure_open();
        }
        let is_variant = matches!(scrutinee.ty, HType::Variant(_));
        let discriminant = if is_variant {
            self.b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), scrutinee_val, 0i32)
        } else {
            scrutinee_val
        };
        let result_slot: Option<Value> = aggregate_size(ty).map(|size| self.value_slot(size));
        let join_block = self.b.create_block();
        let wants_value = ty != HType::Unit && result_slot.is_none() && completes;
        if wants_value {
            self.b.append_block_param(join_block, types::I64);
        }

        let n = arms.len();
        let chain_blocks: Vec<Block> = (0..n).map(|_| self.b.create_block()).collect();
        let body_blocks: Vec<Block> = (0..n).map(|_| self.b.create_block()).collect();

        // Jump into the comparison chain from the scrutinee block.
        if let Some(&first) = chain_blocks.first() {
            self.jump(first);
        }
        for index in 0..n {
            self.enter(chain_blocks[index]);
            let is_last = index + 1 == n;
            match arms[index].selector {
                hir::MatchSelector::Wildcard => {
                    self.jump(body_blocks[index]);
                }
                selector => {
                    if is_last {
                        // Exhaustiveness guarantees the last arm matches every
                        // remaining value, so no extra comparison is needed.
                        self.jump(body_blocks[index]);
                    } else {
                        let target_value = match selector {
                            hir::MatchSelector::Tag(tag) => i64::from(tag),
                            hir::MatchSelector::Bool(b) => i64::from(u8::from(b)),
                            hir::MatchSelector::Int(v) => v,
                            hir::MatchSelector::Wildcard => 0,
                        };
                        let constant = self.iconst(target_value);
                        let eq = self.b.ins().icmp(IntCC::Equal, discriminant, constant);
                        self.brif(eq, body_blocks[index], chain_blocks[index + 1]);
                    }
                }
            }
        }

        for index in 0..n {
            self.enter(body_blocks[index]);
            self.emit_match_arm(
                &arms[index],
                scrutinee_val,
                result_slot,
                join_block,
                ty,
                completes,
            );
        }

        if !completes {
            // Every arm left the function or loop: nothing joins.
            self.ensure_open();
            return self.iconst(0);
        }
        self.enter(join_block);
        if let Some(slot) = result_slot {
            return slot;
        }
        if wants_value {
            self.b.block_params(join_block)[0]
        } else {
            self.iconst(0)
        }
    }
    /// Emits one arm of a `match`: binds the payload local (pointing at the
    /// payload bytes inside the scrutinee storage at offset 8), emits the arm
    /// statements and tail, and joins the tail value.
    pub(super) fn emit_match_arm(
        &mut self,
        arm: &hir::MatchArm,
        scrutinee_addr: Value,
        result_slot: Option<Value>,
        join_block: Block,
        ty: HType,
        completes: bool,
    ) {
        if let Some((slot, binding_ty)) = arm.binding {
            let payload_addr = self.record_address(scrutinee_addr, 8);
            // Bind the payload as an independent local value (value copy of
            // aggregate payloads), not an alias into the scrutinee's storage,
            // so assigning to the scrutinee binding inside the arm cannot
            // change the bound payload.
            let bound_value = match aggregate_size(binding_ty) {
                Some(size) => {
                    let dest = self.value_slot(size);
                    self.copy_bytes(dest, payload_addr, size);
                    dest
                }
                None => self
                    .b
                    .ins()
                    .load(types::I64, MemFlagsData::trusted(), payload_addr, 0i32),
            };
            self.define_slot(slot, bound_value);
        }
        for statement in &arm.body.statements {
            self.statement(statement);
        }
        if self.terminated {
            return;
        }
        if let Some(tail) = &arm.body.tail {
            let tail_value = self.expr(tail);
            if self.terminated {
                return;
            }
            if !completes {
                // The scrutinee never completes normally, so join_block is
                // never entered and must not be referenced from this arm.
                self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
                self.terminated = true;
                return;
            }
            if let Some(slot) = result_slot
                && let Some(size) = aggregate_size(ty)
            {
                self.copy_bytes(slot, tail_value, size);
                self.jump(join_block);
                return;
            }
            if ty != HType::Unit {
                self.b
                    .ins()
                    .jump(join_block, &[BlockArg::Value(tail_value)]);
                self.terminated = true;
                return;
            }
        }
        if !completes {
            self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
            self.terminated = true;
            return;
        }
        if ty == HType::Unit || result_slot.is_some() {
            self.jump(join_block);
        } else {
            // A completing arm without a tail in a value match only happens
            // when its statements terminated on unreachable paths.
            self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
            self.terminated = true;
        }
    }
}
