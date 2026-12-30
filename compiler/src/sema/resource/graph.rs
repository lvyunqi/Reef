//! Explicit control-flow graph construction for resource analysis.
//!
//! Builds [`ResourceGraph`]s both programmatically (via [`GraphBuilder`])
//! and from checked [`hir::Function`] bodies. Loops, branches, `match` arms,
//! `return`, `break`, `continue` and short-circuit operands become explicit
//! blocks and labeled edges with lexical scope exits.

use std::collections::{HashMap, HashSet};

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
        let ordinal = self
            .locals
            .iter()
            .filter(|l| l.scope_depth == depth)
            .count() as u32;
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
        let ordinal = self
            .locals
            .iter()
            .filter(|l| l.scope_depth == scope_depth)
            .count() as u32;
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
        let mut assigned = HashSet::new();
        collect_assigned(&function.body, &mut assigned);
        g.lower_root_body(&function.body, &assigned);
        g.build(0)
    }

    fn lower_root_body(&mut self, block: &hir::Block, assigned: &HashSet<u32>) {
        for statement in &block.statements {
            self.lower_stmt(statement, assigned);
        }
        if !self.closed {
            if let Some(tail) = &block.tail {
                self.lower_expr(tail);
            }
            self.leave_scopes_above(0);
            self.terminate(Terminator::Return);
        }
    }

    fn lower_stmt(&mut self, statement: &hir::Stmt, assigned: &HashSet<u32>) {
        if self.closed {
            self.ensure_open();
        }
        match statement {
            hir::Stmt::Let { slot, init } => {
                self.lower_expr(init);
                let mutable = assigned.contains(slot);
                let local = self.declare_local(
                    init.ty,
                    value_class_of(init.ty),
                    mutable,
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
            } => self.lower_if(branches, else_block.as_deref(), assigned),
            hir::Stmt::While { cond, body } => self.lower_while(cond, body, assigned),
            hir::Stmt::Loop { body } => self.lower_loop(body, assigned),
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
                self.lower_inner_body(block, assigned);
                self.end_scope();
            }
        }
    }

    fn lower_inner_body(&mut self, block: &hir::Block, assigned: &HashSet<u32>) {
        for statement in &block.statements {
            self.lower_stmt(statement, assigned);
        }
        if !self.closed
            && let Some(tail) = &block.tail
        {
            self.lower_expr(tail);
        }
    }

    fn lower_if(
        &mut self,
        branches: &[(hir::Expr, hir::Block)],
        else_block: Option<&hir::Block>,
        assigned: &HashSet<u32>,
    ) {
        let join = self.new_block();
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
            self.lower_inner_body(body, assigned);
            self.end_scope();
            self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
            self.switch_to(next_block);
        }
        if let Some(else_body) = else_block {
            self.start_scope();
            self.lower_inner_body(else_body, assigned);
            self.end_scope();
        }
        self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
        self.switch_to(join);
    }

    fn lower_while(&mut self, cond: &hir::Expr, body: &hir::Block, assigned: &HashSet<u32>) {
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
        self.lower_inner_body(body, assigned);
        self.end_scope();
        self.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
        self.loops.pop();
        self.switch_to(exit);
    }

    fn lower_loop(&mut self, body: &hir::Block, assigned: &HashSet<u32>) {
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
        self.lower_inner_body(body, assigned);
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
            } => self.lower_if(branches, else_block.as_deref(), &HashSet::new()),
            hir::ExprKind::Block(block) => {
                self.start_scope();
                self.lower_inner_body(block, &HashSet::new());
                self.end_scope();
            }
            hir::ExprKind::Match {
                scrutinee, arms, ..
            } => self.lower_match(scrutinee, arms),
            _ => {
                self.lower_children(expr);
                self.emit(ResourceOp::Eval {
                    location: expr.location,
                    ty: expr.ty,
                });
            }
        }
    }

    fn lower_match(&mut self, scrutinee: &hir::Expr, arms: &[hir::MatchArm]) {
        self.lower_expr(scrutinee);
        let scrut_loc = scrutinee.location;
        let join = self.new_block();
        let arm_blocks: Vec<BlockId> = arms.iter().map(|_| self.new_block()).collect();
        let chain_blocks: Vec<BlockId> = (1..arms.len()).map(|_| self.new_block()).collect();

        if let Some(&first) = chain_blocks.first() {
            self.terminate(Terminator::Goto(vec![(first, EdgeKind::Normal)]));
        } else if let Some(&only) = arm_blocks.first() {
            self.terminate(Terminator::Goto(vec![(only, EdgeKind::Normal)]));
        } else {
            self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
        }

        for (chain_idx, &chain) in chain_blocks.iter().enumerate() {
            self.switch_to(chain);
            let arm_index = chain_idx;
            let next_chain = chain_blocks.get(chain_idx + 1).copied().unwrap_or(join);
            self.terminate(Terminator::Goto(vec![
                (arm_blocks[arm_index], EdgeKind::Normal),
                (next_chain, EdgeKind::False),
            ]));
        }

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
            self.lower_inner_body(&arm.body, &HashSet::new());
            self.end_scope();
            self.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
        }
        self.switch_to(join);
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
            hir::ExprKind::VariantCase { payload, .. } => {
                if let Some(payload) = payload {
                    self.lower_expr(payload);
                }
            }
            _ => {}
        }
    }
}

fn collect_assigned(block: &hir::Block, out: &mut HashSet<u32>) {
    for statement in &block.statements {
        match statement {
            hir::Stmt::Let { init, .. } => collect_assigned_expr(init, out),
            hir::Stmt::Assign { slot, value } => {
                out.insert(*slot);
                collect_assigned_expr(value, out);
            }
            hir::Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    collect_assigned_expr(cond, out);
                    collect_assigned(body, out);
                }
                if let Some(body) = else_block {
                    collect_assigned(body, out);
                }
            }
            hir::Stmt::While { cond, body } => {
                collect_assigned_expr(cond, out);
                collect_assigned(body, out);
            }
            hir::Stmt::Loop { body } | hir::Stmt::Block(body) => collect_assigned(body, out),
            hir::Stmt::Return { value } => {
                if let Some(value) = value {
                    collect_assigned_expr(value, out);
                }
            }
            hir::Stmt::Discard(expr) | hir::Stmt::Expr(expr) => collect_assigned_expr(expr, out),
            hir::Stmt::Break | hir::Stmt::Continue => {}
        }
    }
    if let Some(tail) = &block.tail {
        collect_assigned_expr(tail, out);
    }
}

fn collect_assigned_expr(expr: &hir::Expr, out: &mut HashSet<u32>) {
    match &expr.kind {
        hir::ExprKind::Unary { operand, .. } => collect_assigned_expr(operand, out),
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            collect_assigned_expr(lhs, out);
            collect_assigned_expr(rhs, out);
        }
        hir::ExprKind::Call { args, .. } | hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                collect_assigned_expr(arg, out);
            }
        }
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(inner) = arg {
                    collect_assigned_expr(inner, out);
                }
            }
        }
        hir::ExprKind::Field { base, .. } => collect_assigned_expr(base, out),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                collect_assigned_expr(payload, out);
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, body) in branches {
                collect_assigned_expr(cond, out);
                collect_assigned(body, out);
            }
            if let Some(body) = else_block {
                collect_assigned(body, out);
            }
        }
        hir::ExprKind::Block(body) => collect_assigned(body, out),
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_assigned_expr(scrutinee, out);
            for arm in arms {
                collect_assigned(&arm.body, out);
            }
        }
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
    }
}
