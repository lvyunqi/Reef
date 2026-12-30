//! Explicit control-flow graph construction for resource analysis.
//!
//! Builds [`ResourceGraph`]s both programmatically (via [`GraphBuilder`])
//! and from checked [`hir::Function`] bodies. Loops, branches, `match` arms,
//! `return`, `break`, `continue` and short-circuit operands become explicit
//! blocks and labeled edges with lexical scope exits.

use std::collections::HashMap;

use crate::ast::BinOp;
use crate::diag::Location;
use crate::hir::{self, HType};

use super::model::{
    BlockId, EdgeKind, LocalId, LocalInfo, ParamMode, ResourceGraph, ResourceOp, Terminator,
    ValueClass,
};

/// Determines the ownership class of an HIR type from its layout.
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) fn value_class_of(ty: HType) -> ValueClass {
    std::thread_local! {
        static VALUE_CLASS_CACHE: std::cell::RefCell<HashMap<HType, ValueClass>> =
            std::cell::RefCell::new(HashMap::new());
    }
    if let Some(cached) = VALUE_CLASS_CACHE.with(|c| c.borrow().get(&ty).copied()) {
        return cached;
    }
    let class = compute_value_class(ty);
    VALUE_CLASS_CACHE.with(|c| {
        c.borrow_mut().insert(ty, class);
    });
    class
}

fn compute_value_class(ty: HType) -> ValueClass {
    match ty {
        HType::Int | HType::Bool | HType::Unit => ValueClass::Copy,
        HType::Record(record) => {
            if record
                .fields
                .iter()
                .all(|f| value_class_of(f.ty) == ValueClass::Copy)
            {
                ValueClass::Copy
            } else {
                ValueClass::Owner
            }
        }
        HType::Variant(variant) => {
            if variant.cases.iter().all(|c| {
                c.payload
                    .is_none_or(|t| value_class_of(t) == ValueClass::Copy)
            }) {
                ValueClass::Copy
            } else {
                ValueClass::Owner
            }
        }
    }
}

#[derive(Clone, Copy)]
struct LoopFrame {
    header: BlockId,
    exit: BlockId,
    scope_floor: u32,
}

/// Builder for a [`ResourceGraph`].
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) struct GraphBuilder {
    locals: Vec<LocalInfo>,
    blocks: Vec<super::model::BasicBlock>,
    cur: BlockId,
    closed: bool,
    next_scope: u32,
    scopes: Vec<u32>,
    loops: Vec<LoopFrame>,
    slot_map: HashMap<u32, LocalId>,
    next_local: LocalId,
    /// Declarations per lexical scope depth for O(1) ordinal assignment.
    scope_counts: HashMap<u32, u32>,
}

// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
impl GraphBuilder {
    pub fn new() -> Self {
        Self {
            locals: Vec::new(),
            blocks: vec![super::model::BasicBlock {
                id: 0,
                ops: Vec::new(),
                term: Terminator::Return,
            }],
            cur: 0,
            closed: false,
            next_scope: 2,
            scopes: vec![1],
            loops: Vec::new(),
            slot_map: HashMap::new(),
            next_local: 0,
            scope_counts: HashMap::new(),
        }
    }

    pub fn cur_block(&self) -> BlockId {
        self.cur
    }

    pub fn new_block(&mut self) -> BlockId {
        let id = self.blocks.len();
        self.blocks.push(super::model::BasicBlock {
            id,
            ops: Vec::new(),
            term: Terminator::Return,
        });
        id
    }

    pub fn switch_to(&mut self, block: BlockId) {
        self.cur = block;
        self.closed = false;
    }

    fn ensure_open(&mut self) {
        if self.closed {
            let b = self.new_block();
            self.switch_to(b);
        }
    }

    pub fn emit(&mut self, op: ResourceOp) {
        self.ensure_open();
        self.blocks[self.cur].ops.push(op);
    }

    pub fn terminate(&mut self, term: Terminator) {
        if !self.closed {
            self.blocks[self.cur].term = term;
            self.closed = true;
        }
    }

    pub fn current_scope(&self) -> u32 {
        self.scopes.last().copied().unwrap_or(1)
    }

    pub fn start_scope(&mut self) -> u32 {
        self.ensure_open();
        let depth = self.next_scope;
        self.next_scope += 1;
        self.scopes.push(depth);
        depth
    }

    pub fn leave_scopes_above(&mut self, floor: u32) {
        let leaving: Vec<u32> = self
            .scopes
            .iter()
            .rev()
            .copied()
            .filter(|&d| d > floor)
            .collect();
        for scope_depth in leaving {
            self.emit(ResourceOp::LeaveScope { scope_depth });
        }
    }

    pub fn end_scope(&mut self) {
        if let Some(depth) = self.scopes.pop()
            && depth != 1
            && !self.closed
        {
            self.emit(ResourceOp::LeaveScope { scope_depth: depth });
        }
    }

    pub fn declare_local(
        &mut self,
        ty: HType,
        class: ValueClass,
        mutable: bool,
        mode: ParamMode,
        from_move: Option<LocalId>,
        name_loc: Location,
    ) -> LocalId {
        self.ensure_open();
        let id = self.next_local;
        self.next_local += 1;
        let depth = self.current_scope();
        let next_ord = self.scope_counts.entry(depth).or_insert(0);
        let ordinal = *next_ord;
        *next_ord += 1;
        self.locals.push(LocalInfo {
            id,
            ty,
            class,
            mutable,
            parameter: depth == 0,
            mode,
            ordinal,
            scope_depth: depth,
            name_loc,
        });
        self.emit(ResourceOp::Declare {
            local: id,
            scope_depth: depth,
            from_move,
        });
        id
    }

    pub fn bind_slot(&mut self, slot: u32, local: LocalId) {
        self.slot_map.insert(slot, local);
    }

    pub fn scopes_for_test(&mut self, first: u32, last: u32) {
        self.scopes = (first..=last).collect();
        self.next_scope = self.next_scope.max(last + 1);
    }

    pub fn declare_local_in_scope(
        &mut self,
        scope_depth: u32,
        ty: HType,
        class: ValueClass,
        mutable: bool,
        mode: ParamMode,
        name_loc: Location,
    ) -> LocalId {
        self.ensure_open();
        let id = self.next_local;
        self.next_local += 1;
        let next_ord = self.scope_counts.entry(scope_depth).or_insert(0);
        let ordinal = *next_ord;
        *next_ord += 1;
        self.locals.push(LocalInfo {
            id,
            ty,
            class,
            mutable,
            parameter: scope_depth == 0,
            mode,
            ordinal,
            scope_depth,
            name_loc,
        });
        self.emit(ResourceOp::Declare {
            local: id,
            scope_depth,
            from_move: None,
        });
        id
    }

    pub fn build(mut self, entry: BlockId) -> ResourceGraph {
        if !self.closed {
            self.leave_scopes_above(0);
            self.terminate(Terminator::Return);
        }
        ResourceGraph {
            locals: self.locals,
            blocks: self.blocks,
            entry,
        }
    }

    /// Lowers one checked HIR function into an explicit resource CFG.
    /// All current HIR values are Copy, so this exercises block structure,
    /// loops, short-circuit edges and scope exits on real programs.
    pub fn from_hir(function: &hir::Function) -> ResourceGraph {
        let mut g = Self::new();
        g.scopes = vec![0, 1];
        g.next_scope = 2;
        let mut param_loc = Location::start();
        for (i, ty) in function.param_types.iter().enumerate() {
            for u in &function.uses {
                if u.binding.0 == i as u32 && u.kind == hir::BindingUseKind::Declare {
                    param_loc = u.location;
                    break;
                }
            }
            let id = g.next_local;
            g.next_local += 1;
            g.locals.push(LocalInfo {
                id,
                ty: *ty,
                class: value_class_of(*ty),
                mutable: false,
                parameter: true,
                mode: ParamMode::Value,
                ordinal: i as u32,
                scope_depth: 0,
                name_loc: param_loc,
            });
            g.emit(ResourceOp::Declare {
                local: id,
                scope_depth: 0,
                from_move: None,
            });
            g.bind_slot(i as u32, id);
        }
        g.lower_root_body(&function.body);
        g.build(0)
    }

    fn lower_root_body(&mut self, block: &hir::Block) {
        for statement in &block.statements {
            self.lower_stmt(statement);
        }
        if !self.closed {
            if let Some(tail) = &block.tail {
                self.lower_expr(tail);
            }
            self.leave_scopes_above(0);
            self.terminate(Terminator::Return);
        }
    }

    fn lower_stmt(&mut self, statement: &hir::Stmt) {
        if self.closed {
            // Unreachable statements after an unconditional exit never run:
            // keep them in an isolated block that has no incoming edges.
            let dead = self.new_block();
            self.switch_to(dead);
        }
        match statement {
            hir::Stmt::Let {
                slot,
                mutable,
                init,
            } => {
                self.lower_expr(init);
                let local = self.declare_local(
                    init.ty,
                    value_class_of(init.ty),
                    *mutable,
                    ParamMode::Value,
                    None,
                    init.location,
                );
                self.bind_slot(*slot, local);
            }
            hir::Stmt::Assign { slot, value } => {
                self.lower_expr(value);
                if let Some(&local) = self.slot_map.get(slot) {
                    self.emit(ResourceOp::Assign {
                        local,
                        from_move: None,
                        location: value.location,
                    });
                }
            }
            hir::Stmt::If {
                branches,
                else_block,
            } => self.lower_if(branches, else_block.as_ref()),
            hir::Stmt::While { cond, body } => self.lower_while(cond, body),
            hir::Stmt::Loop { body } => self.lower_loop(body),
            hir::Stmt::Return { value } => {
                if let Some(value) = value {
                    self.lower_expr(value);
                }
                self.leave_scopes_above(0);
                self.terminate(Terminator::Return);
            }
            hir::Stmt::Break | hir::Stmt::Continue => {
                if let Some(&frame) = self.loops.last() {
                    let edge = if matches!(statement, hir::Stmt::Break) {
                        EdgeKind::Break
                    } else {
                        EdgeKind::Continue
                    };
                    let target = if matches!(edge, EdgeKind::Break) {
                        frame.exit
                    } else {
                        frame.header
                    };
                    self.leave_scopes_above(frame.scope_floor);
                    self.terminate(Terminator::Goto(vec![(target, edge)]));
                }
            }
            hir::Stmt::Discard(expr) | hir::Stmt::Expr(expr) => {
                self.lower_expr(expr);
            }
            hir::Stmt::Block(block) => {
                self.start_scope();
                self.lower_inner_body(block);
                self.end_scope();
            }
        }
    }

    fn lower_inner_body(&mut self, block: &hir::Block) {
        for statement in &block.statements {
            self.lower_stmt(statement);
        }
        if !self.closed
            && let Some(tail) = &block.tail
        {
            self.lower_expr(tail);
        }
    }

    fn lower_if(&mut self, branches: &[(hir::Expr, hir::Block)], else_block: Option<&hir::Block>) {
        let join = self.new_block();
        let mut any_reaches_join = false;
        for (cond, body) in branches {
            self.lower_expr(cond);
            let body_block = self.new_block();
            let next_block = self.new_block();
            self.terminate(Terminator::Branch {
                t: body_block,
                f: next_block,
            });
            self.switch_to(body_block);
            self.start_scope();
            self.lower_inner_body(body);
            self.end_scope();
            if !self.closed {
                self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
                any_reaches_join = true;
            }
            self.switch_to(next_block);
        }
        if let Some(else_body) = else_block {
            self.start_scope();
            self.lower_inner_body(else_body);
            self.end_scope();
            if !self.closed {
                self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
                any_reaches_join = true;
            }
        } else {
            self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
            any_reaches_join = true;
        }
        if any_reaches_join {
            self.switch_to(join);
        } else {
            // No path reaches the join point: stay in an isolated, unlinked
            // block (the next statement or `build` sees `self.closed` set on
            // it) without leaving an unclosed block reachable from entry.
            self.switch_to(join);
            self.terminate(Terminator::Return);
            self.closed = true;
        }
    }

    fn lower_while(&mut self, cond: &hir::Expr, body: &hir::Block) {
        let header = self.new_block();
        let body_block = self.new_block();
        let exit = self.new_block();
        self.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
        self.switch_to(header);
        self.lower_expr(cond);
        self.terminate(Terminator::Branch {
            t: body_block,
            f: exit,
        });
        let floor = self.current_scope();
        self.loops.push(LoopFrame {
            header,
            exit,
            scope_floor: floor,
        });
        self.switch_to(body_block);
        self.start_scope();
        self.lower_inner_body(body);
        self.end_scope();
        self.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
        self.loops.pop();
        self.switch_to(exit);
    }

    fn lower_loop(&mut self, body: &hir::Block) {
        let header = self.new_block();
        let exit = self.new_block();
        self.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
        self.switch_to(header);
        let floor = self.current_scope();
        self.loops.push(LoopFrame {
            header,
            exit,
            scope_floor: floor,
        });
        self.start_scope();
        self.lower_inner_body(body);
        self.end_scope();
        self.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
        self.loops.pop();
        self.switch_to(exit);
    }

    fn lower_expr(&mut self, expr: &hir::Expr) {
        match &expr.kind {
            hir::ExprKind::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
                ..
            } => {
                self.lower_expr(lhs);
                let rhs_block = self.new_block();
                let join = self.new_block();
                let (t, f) = if *op == BinOp::And {
                    (rhs_block, join)
                } else {
                    (join, rhs_block)
                };
                self.terminate(Terminator::Branch { t, f });
                self.switch_to(rhs_block);
                self.lower_expr(rhs);
                self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
                self.switch_to(join);
            }
            hir::ExprKind::If {
                branches,
                else_block,
            } => self.lower_if(branches, else_block.as_deref()),
            hir::ExprKind::Block(block) => {
                self.start_scope();
                self.lower_inner_body(block);
                self.end_scope();
            }
            hir::ExprKind::Match {
                scrutinee, arms, ..
            } => self.lower_match(scrutinee, arms),
            hir::ExprKind::Propagate { operand, .. } => self.lower_propagate(operand, expr),
            _ => {
                self.lower_children(expr);
                self.emit(ResourceOp::Eval {
                    location: expr.location,
                    ty: expr.ty,
                });
            }
        }
    }

    /// Lowers postfix `?` as an explicit tag branch: after evaluating the
    /// operand once, tag 0 (`Ok`) continues in `success` and tag 1 (`Err`)
    /// leaves every open lexical scope in reverse order (`leave_scopes_above(0)`)
    /// and returns from the enclosing function in `failure`. Short-circuit
    /// operators and nested `?` inside the operand lower their own branches
    /// before this one, so those paths naturally bypass `?`.
    fn lower_propagate(&mut self, operand: &hir::Expr, expr: &hir::Expr) {
        self.lower_expr(operand);
        if self.closed {
            return;
        }
        self.emit(ResourceOp::Eval {
            location: expr.location,
            ty: expr.ty,
        });
        let success = self.new_block();
        let failure = self.new_block();
        self.terminate(Terminator::Branch {
            t: success,
            f: failure,
        });
        self.switch_to(failure);
        self.leave_scopes_above(0);
        self.terminate(Terminator::Return);
        self.switch_to(success);
    }

    fn lower_match(&mut self, scrutinee: &hir::Expr, arms: &[hir::MatchArm]) {
        self.lower_expr(scrutinee);
        let scrut_loc = scrutinee.location;
        let join = self.new_block();
        let n = arms.len();
        let arm_blocks: Vec<BlockId> = (0..n).map(|_| self.new_block()).collect();

        // Wire the test chain explicitly so EVERY arm (including the last)
        // has a predecessor edge: the current block is the first test, then
        // intermediate tests branch between arm[i] and the next test, and the
        // final test branches between arm[n-2] and arm[n-1].
        if n == 0 {
            self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
        } else if n == 1 {
            self.terminate(Terminator::Goto(vec![(arm_blocks[0], EdgeKind::Normal)]));
        } else {
            let tests: Vec<BlockId> = (0..(n - 2)).map(|_| self.new_block()).collect();
            for i in 0..(n - 1) {
                if i > 0 {
                    self.switch_to(tests[i - 1]);
                }
                let miss_target = if i + 1 < n - 1 {
                    tests[i]
                } else {
                    arm_blocks[n - 1]
                };
                self.terminate(Terminator::Branch {
                    t: arm_blocks[i],
                    f: miss_target,
                });
            }
        }

        let mut any_reaches_join = false;
        for (index, arm) in arms.iter().enumerate() {
            self.switch_to(arm_blocks[index]);
            self.start_scope();
            if let Some((slot, ty)) = arm.binding {
                let local = self.declare_local(
                    ty,
                    value_class_of(ty),
                    false,
                    ParamMode::Value,
                    None,
                    scrut_loc,
                );
                self.bind_slot(slot, local);
            }
            self.lower_inner_body(&arm.body);
            self.end_scope();
            if !self.closed {
                self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
                any_reaches_join = true;
            }
        }
        self.switch_to(join);
        if !any_reaches_join {
            // Diverging match: no predecessor reaches `join`; mark this block
            // closed without an incoming edge so later statements stay on an
            // unreachable block (never linked to a Return from entry).
            self.terminate(Terminator::Return);
            self.closed = true;
        }
    }

    fn lower_children(&mut self, expr: &hir::Expr) {
        match &expr.kind {
            hir::ExprKind::Unary { operand, .. } => self.lower_expr(operand),
            hir::ExprKind::Binary { lhs, rhs, .. } => {
                self.lower_expr(lhs);
                self.lower_expr(rhs);
            }
            hir::ExprKind::Call { args, .. } | hir::ExprKind::Construct { args, .. } => {
                for arg in args {
                    self.lower_expr(arg);
                }
            }
            hir::ExprKind::Print { args } => {
                for arg in args {
                    if let hir::PrintArg::Expr(inner) = arg {
                        self.lower_expr(inner);
                    }
                }
            }
            hir::ExprKind::Field { base, .. } => self.lower_expr(base),
            hir::ExprKind::VariantCase {
                payload: Some(payload),
                ..
            } => self.lower_expr(payload),
            _ => {}
        }
    }
}
