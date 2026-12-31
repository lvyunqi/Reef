//! Statement and control-flow lowering for `FunctionGen` (split from `codegen.rs`).
use super::*;
impl FunctionGen<'_, '_> {
    /// Emits the body of a function, ending every open path.
    pub(super) fn compile_body(&mut self, function: &hir::Function) {
        for statement in &function.body.statements {
            self.statement(statement);
        }
        if self.terminated {
            return;
        }
        // Statements already returned above (`self.terminated`), so reaching
        // this point means control can reach the tail expression even when the
        // tail itself always returns (and `function.completes_normally` is
        // false). Emit the tail here; when all of its paths leave the function
        // it jumps straight out and never uses the dummy join value below.
        if let Some(return_record) = self.return_record {
            if let Some(tail) = &function.body.tail {
                let source = self.expr(tail);
                self.copy_bytes(return_record.dest, source, return_record.size);
                self.b.ins().return_(&[]);
                self.terminated = true;
                return;
            }
            // A non-unit `sret` function must never return without writing a
            // value into the caller's destination buffer.
            self.trap_missing_return_value();
        } else if self.returns_value {
            if let Some(tail) = &function.body.tail {
                let value = self.expr(tail);
                self.b.ins().return_(&[value]);
                self.terminated = true;
            } else {
                // Open blocks left behind by unreachable loop exits or
                // diverging branches must never synthesize a default `0`.
                self.trap_missing_return_value();
            }
        } else {
            if let Some(tail) = &function.body.tail {
                let _ = self.expr(tail);
            }
            self.b.ins().return_(&[]);
            self.terminated = true;
        }
    }
    /// Terminates the current block with a trap when a non-unit value path
    /// unexpectedly reaches an exit without a value. Never emits a dummy `0`.
    pub(super) fn trap_missing_return_value(&mut self) {
        self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
        self.terminated = true;
    }
    /// Emits all statements of a block, discarding any tail value.
    pub(super) fn statements(&mut self, block: &hir::Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
        if let Some(tail) = &block.tail {
            self.ensure_open();
            let _ = self.expr(tail);
        }
    }
    /// Emits one statement in the current open block.
    pub(super) fn statement(&mut self, statement: &hir::Stmt) {
        self.ensure_open();
        match statement {
            hir::Stmt::Let { slot, init, .. } => {
                let value = self.expr(init);
                let value = match aggregate_size(init.ty) {
                    Some(size) => {
                        // An aggregate binding owns its own storage: copy the
                        // initializer's bytes into a fresh slot and keep the
                        // address as the binding's value.
                        let dest = self.value_slot(size);
                        self.copy_bytes(dest, value, size);
                        dest
                    }
                    None => value,
                };
                self.define_slot(*slot, value);
            }
            hir::Stmt::Assign { slot, value } => {
                let checked = self.expr(value);
                match aggregate_size(value.ty) {
                    Some(size) => {
                        // Assigning an aggregate replaces the bytes in the
                        // binding's own storage, so other bindings copied
                        // from it keep their values.
                        let dest = self.read_slot(*slot);
                        self.copy_bytes(dest, checked, size);
                    }
                    None => self.define_slot(*slot, checked),
                }
            }
            hir::Stmt::If {
                branches,
                else_block,
            } => self.if_statement(branches, else_block.as_ref()),
            hir::Stmt::While { cond, body } => self.while_statement(cond, body),
            hir::Stmt::Loop { body } => self.loop_statement(body),
            hir::Stmt::Return { value } => {
                if let Some(return_record) = self.return_record {
                    if let Some(value) = value {
                        let source = self.expr(value);
                        self.copy_bytes(return_record.dest, source, return_record.size);
                        self.b.ins().return_(&[]);
                        self.terminated = true;
                    } else {
                        self.trap_missing_return_value();
                    }
                } else if self.returns_value {
                    if let Some(value) = value {
                        let value = self.expr(value);
                        self.b.ins().return_(&[value]);
                        self.terminated = true;
                    } else {
                        self.trap_missing_return_value();
                    }
                } else {
                    if let Some(value) = value {
                        let _ = self.expr(value);
                    }
                    self.b.ins().return_(&[]);
                    self.terminated = true;
                }
            }
            hir::Stmt::Break => {
                if let Some(target) = self.loops.last().copied() {
                    self.jump(target.break_block);
                }
            }
            hir::Stmt::Continue => {
                if let Some(target) = self.loops.last().copied() {
                    self.jump(target.continue_block);
                }
            }
            hir::Stmt::Discard(expr) => {
                let _ = self.expr(expr);
            }
            hir::Stmt::Expr(expr) => {
                let _ = self.expr(expr);
            }
            hir::Stmt::Block(block) => self.statements(block),
        }
    }
    /// Emits an `if` chain with an optional `else` block.
    pub(super) fn if_statement(
        &mut self,
        branches: &[(hir::Expr, hir::Block)],
        else_block: Option<&hir::Block>,
    ) {
        let end_block = self.b.create_block();
        for (cond, block) in branches {
            let cond_value = self.expr(cond);
            let body_block = self.b.create_block();
            let next_block = self.b.create_block();
            self.brif(cond_value, body_block, next_block);
            self.enter(body_block);
            self.statements(block);
            if !self.terminated {
                self.jump(end_block);
            }
            self.enter(next_block);
        }
        if let Some(block) = else_block {
            self.statements(block);
        }
        if !self.terminated {
            self.jump(end_block);
        }
        self.enter(end_block);
    }
    /// Emits a `while` loop.
    pub(super) fn while_statement(&mut self, cond: &hir::Expr, body: &hir::Block) {
        let cond_block = self.b.create_block();
        let body_block = self.b.create_block();
        let exit_block = self.b.create_block();
        self.jump(cond_block);
        self.enter(cond_block);
        let cond_value = self.expr(cond);
        self.brif(cond_value, body_block, exit_block);
        self.enter(body_block);
        self.loops.push(LoopTargets {
            break_block: exit_block,
            continue_block: cond_block,
        });
        self.statements(body);
        self.loops.pop();
        if !self.terminated {
            self.jump(cond_block);
        }
        self.enter(exit_block);
    }
    /// Emits an unconditional `loop`.
    pub(super) fn loop_statement(&mut self, body: &hir::Block) {
        let body_block = self.b.create_block();
        let exit_block = self.b.create_block();
        self.jump(body_block);
        self.enter(body_block);
        self.loops.push(LoopTargets {
            break_block: exit_block,
            continue_block: body_block,
        });
        self.statements(body);
        self.loops.pop();
        if !self.terminated {
            self.jump(body_block);
        }
        self.enter(exit_block);
    }
}
