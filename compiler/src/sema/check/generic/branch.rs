//! Context-aware `if`/`match`/block checks for generic templates.
//!
//! Mirrors the ordinary checker's `Context` split: statement-like positions
//! (`Discarded`, `Expected(Unit)`, `Tail(Unit)`) discard branch tails and
//! allow a missing `else`, whereas value positions require one value type
//! across completing branches (`E1113`, `E1114`/`E1129`, `E1105`). Symbolic
//! `T` branches keep their `Copy`-bound (`E1137`) checks via `bound.rs`.

use super::super::diagnostic::{
    block_unit_value, branch_type_mismatch, branch_unit_value, discarded_value, missing_if_value,
    non_bool_condition, print_where_value_in, type_mismatch,
};
use super::super::flow::block_completes;
use super::super::operand_context::required_type;
use super::super::result_diagnostic::result_discarded;
use super::super::sum_diagnostic::{invalid_match_target, match_branch_type_mismatch};
use super::bound::bound_body_op;
use super::*;

#[derive(Clone, Copy)]
enum BranchPos {
    Discard,
    Value(Context),
}

impl BranchPos {
    fn is_statement_like(self) -> bool {
        match self {
            BranchPos::Discard => true,
            BranchPos::Value(ctx) => matches!(
                ctx,
                Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
            ),
        }
    }

    fn context(self) -> Context {
        match self {
            BranchPos::Discard => Context::Discarded,
            BranchPos::Value(ctx) => ctx,
        }
    }

    fn wanted(self) -> Option<HType> {
        if self.is_statement_like() {
            None
        } else {
            required_type(self.context())
        }
    }

    fn tail_pos(self, expected: HType) -> BranchPos {
        let ctx = match self.context() {
            Context::Return(_) | Context::Tail(_) => Context::Tail(expected),
            _ => Context::Expected(expected),
        };
        BranchPos::Value(ctx)
    }

    fn untyped_tail_pos(self) -> BranchPos {
        BranchPos::Value(Context::Value)
    }

    fn fallback_ht(self) -> HType {
        if let Some(w) = self.wanted() {
            return w;
        }
        match self.context() {
            Context::Return(ty) => ty,
            Context::Condition => HType::Bool,
            _ => HType::Int,
        }
    }
}

#[derive(Clone, Copy)]
struct BranchScope<'e> {
    env: &'e Env,
    return_ty: Option<Type>,
    tp: &'e str,
    loop_depth: usize,
}

fn bscope<'e>(
    env: &'e Env,
    return_ty: Option<Type>,
    tp: &'e str,
    loop_depth: usize,
) -> BranchScope<'e> {
    BranchScope {
        env,
        return_ty,
        tp,
        loop_depth,
    }
}

struct JoinState {
    change_others: bool,
    current: Option<HType>,
}

impl JoinState {
    fn new(pos: BranchPos) -> Self {
        let wanted = pos.wanted();
        Self {
            change_others: wanted.is_none(),
            current: wanted,
        }
    }

    fn expected(&self) -> Option<HType> {
        self.current
    }

    fn accept(
        &mut self,
        tail_loc: Location,
        ht: Option<HType>,
    ) -> Result<Option<HType>, Diagnostic> {
        let Some(ht) = ht else {
            return Ok(None);
        };
        if ht == HType::Unit {
            return Err(branch_unit_value(tail_loc, self.current));
        }
        if is_result_type(ht) {
            return Ok(None);
        }
        if let Some(expected) = self.current
            && expected != ht
        {
            return Err(branch_type_mismatch(
                tail_loc,
                expected,
                ht,
                self.change_others,
            ));
        }
        if self.current.is_none() {
            self.current = Some(ht);
        }
        Ok(Some(ht))
    }
}

impl<'a> Specializer<'a> {
    pub(super) fn check_stmt_if_bound(
        &self,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let scope = bscope(env, return_ty, tp, loop_depth);
        self.check_if_conditions(branches, scope)?;
        for (_, b) in branches {
            self.check_discard_block_bound(b, scope)?;
        }
        if let Some(b) = else_block {
            self.check_discard_block_bound(b, scope)?;
        }
        Ok(())
    }

    pub(super) fn check_function_tail_branches(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let scope = bscope(env, return_ty, tp, loop_depth);
        let pos = match return_ty {
            Some(rt) if type_mentions_param(rt, tp) => BranchPos::Value(Context::Value),
            _ => BranchPos::Value(Context::Tail(self.return_ht(return_ty))),
        };
        self.check_branch_in_pos(tail, pos, scope)?;
        Ok(())
    }

    pub(super) fn check_return_operand_branches(
        &self,
        value: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let scope = bscope(env, return_ty, tp, loop_depth);
        if let Some(rt) = return_ty
            && type_mentions_param(rt, tp)
        {
            self.check_branch_in_pos(value, BranchPos::Value(Context::Value), scope)?;
            return Ok(());
        }
        let rt_ht = self.return_ht(return_ty);
        let pos = BranchPos::Value(Context::Return(rt_ht));
        if let Some(found) = self.check_branch_in_pos(value, pos, scope)?
            && found != rt_ht
        {
            return Err(type_mismatch(value.location, rt_ht, found));
        }
        Ok(())
    }

    pub(super) fn check_let_init_branches(
        &self,
        init: &Expr,
        ty: Option<Type>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let scope = bscope(env, return_ty, tp, loop_depth);
        let pos = match ty {
            Some(want) if !type_mentions_param(want, tp) => {
                let Some(ht) = self.scope_htype(want, false) else {
                    return Ok(());
                };
                BranchPos::Value(Context::ExpectedInit(ht))
            }
            Some(_) => return Ok(()),
            None => BranchPos::Value(Context::Init),
        };
        self.check_branch_in_pos(init, pos, scope)?;
        Ok(())
    }

    pub(super) fn check_assign_value_branches(
        &self,
        value: &Expr,
        target: Type,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if type_mentions_param(target, tp) {
            return Ok(());
        }
        let Some(ht) = self.scope_htype(target, false) else {
            return Ok(());
        };
        let scope = bscope(env, return_ty, tp, loop_depth);
        self.check_branch_in_pos(value, BranchPos::Value(Context::Expected(ht)), scope)?;
        Ok(())
    }

    /// Checks `if`/`match`/block in either a discarded position
    /// (`value_context == false`) or an explicit `discard` value position
    /// (`value_context == true`), returning its concrete type when known.
    pub(super) fn check_discard_value_branches(
        &self,
        expr: &Expr,
        value_context: bool,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<HType>, Diagnostic> {
        let scope = bscope(env, return_ty, tp, loop_depth);
        let pos = if value_context {
            BranchPos::Value(Context::Value)
        } else {
            BranchPos::Discard
        };
        self.check_branch_in_pos(expr, pos, scope)
    }

    fn scope_htype(&self, ty: Type, allow_result: bool) -> Option<HType> {
        let ht =
            resolve_type_pos(ty, self.records, self.functions, Edition::M2, allow_result).ok()?;
        if !allow_result && is_result_type(ht) {
            return None;
        }
        Some(ht)
    }

    fn return_ht(&self, return_ty: Option<Type>) -> HType {
        return_ty
            .and_then(|rt| self.scope_htype(rt, true))
            .unwrap_or(HType::Unit)
    }

    fn check_if_conditions(
        &self,
        branches: &[(Expr, ast::Block)],
        scope: BranchScope<'_>,
    ) -> Result<(), Diagnostic> {
        for (cond, _) in branches {
            self.check_cond_for_if(cond, scope)?;
        }
        Ok(())
    }

    fn check_cond_for_if(&self, cond: &Expr, scope: BranchScope<'_>) -> Result<(), Diagnostic> {
        self.check_expr_bound(cond, scope.env, scope.return_ty, scope.tp, scope.loop_depth)?;
        self.check_branch_in_pos(cond, BranchPos::Value(Context::Condition), scope)?;
        if self.expr_mentions_param(cond, scope) {
            return Err(bound_body_op(&cond.location, "an `if` condition on `T`"));
        }
        if let Some(ht) = self.non_branch_htype(cond, scope)
            && ht != HType::Bool
        {
            return Err(non_bool_condition(cond.location, "if", ht));
        }
        Ok(())
    }

    fn expr_mentions_param(&self, expr: &Expr, scope: BranchScope<'_>) -> bool {
        self.expr_type(expr, scope.env, scope.return_ty, scope.tp)
            .is_some_and(|t| type_mentions_param(t, scope.tp))
    }

    fn non_branch_htype(&self, expr: &Expr, scope: BranchScope<'_>) -> Option<HType> {
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(
            inner.kind,
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
        ) {
            return None;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return Some(HType::Unit);
        }
        if self.expr_is_unit(inner, scope.env, scope.return_ty, scope.tp) {
            return Some(HType::Unit);
        }
        let ty = self.expr_type(inner, scope.env, scope.return_ty, scope.tp)?;
        if type_mentions_param(ty, scope.tp) {
            return None;
        }
        self.scope_htype(ty, true)
    }

    fn check_branch_in_pos(
        &self,
        expr: &Expr,
        pos: BranchPos,
        scope: BranchScope<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        match &expr.kind {
            ExprKind::Paren(inner) => self.check_branch_in_pos(inner, pos, scope),
            ExprKind::If {
                branches,
                else_block,
            } => self.check_if_in_pos(expr.location, branches, else_block.as_deref(), pos, scope),
            ExprKind::Match {
                scrutinee,
                arms,
                kw_loc,
                ..
            } => self.check_match_in_pos(scrutinee, arms, *kw_loc, pos, scope),
            ExprKind::Block(b) => self.check_block_in_pos(expr.location, b, pos, scope),
            _ => Ok(None),
        }
    }

    /// Checks a block in a `discard_block` position (block statement, loop
    /// body, or statement branch): statements via `check_body_bound`, and a
    /// completing tail as an implicitly discarded value.
    pub(super) fn check_discard_block(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        self.check_discard_block_bound(block, bscope(env, return_ty, tp, loop_depth))
    }

    fn check_discard_block_bound(
        &self,
        block: &ast::Block,
        scope: BranchScope<'_>,
    ) -> Result<(), Diagnostic> {
        self.check_body_bound(
            block,
            scope.env,
            scope.return_ty,
            scope.tp,
            false,
            scope.loop_depth,
        )?;
        if !block_completes(block) {
            return Ok(());
        }
        if let Some(tail) = &block.tail {
            self.check_tail_discarded(tail, scope)?;
        }
        Ok(())
    }

    fn check_tail_discarded(&self, tail: &Expr, scope: BranchScope<'_>) -> Result<(), Diagnostic> {
        if let ExprKind::Paren(inner) = &tail.kind {
            self.check_tail_discarded(inner, scope)?;
            return Ok(());
        }
        if matches!(
            tail.kind,
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
        ) {
            self.check_branch_in_pos(tail, BranchPos::Discard, scope)?;
            return Ok(());
        }
        if let Some(ht) = self.non_branch_htype(tail, scope)
            && ht != HType::Unit
        {
            if is_result_type(ht) {
                return Err(result_discarded(&tail.location, ht.name()));
            }
            let rt_ht = self.return_ht(scope.return_ty);
            return Err(discarded_value(tail.location, ht, rt_ht));
        }
        Ok(())
    }

    fn check_if_in_pos(
        &self,
        location: Location,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        pos: BranchPos,
        scope: BranchScope<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        self.check_if_conditions(branches, scope)?;
        if pos.is_statement_like() {
            for (_, b) in branches {
                self.check_discard_block_bound(b, scope)?;
            }
            if let Some(eb) = else_block {
                self.check_discard_block_bound(eb, scope)?;
            }
            return Ok(Some(HType::Unit));
        }
        let mut join = JoinState::new(pos);
        for (_, b) in branches {
            self.check_if_value_branch(b, &mut join, pos, scope, false)?;
        }
        let Some(eb) = else_block else {
            return Err(missing_if_value(location, join.expected()));
        };
        self.check_if_value_branch(eb, &mut join, pos, scope, false)?;
        Ok(Some(join.current.unwrap_or_else(|| pos.fallback_ht())))
    }

    fn check_if_value_branch(
        &self,
        body: &ast::Block,
        join: &mut JoinState,
        pos: BranchPos,
        scope: BranchScope<'_>,
        is_match: bool,
    ) -> Result<(), Diagnostic> {
        if !block_completes(body) {
            self.check_discard_block_bound(body, scope)?;
            return Ok(());
        }
        self.check_body_bound(
            body,
            scope.env,
            scope.return_ty,
            scope.tp,
            false,
            scope.loop_depth,
        )?;
        let expected = join.expected();
        let Some(tail) = &body.tail else {
            return Err(branch_unit_value(body.location, expected));
        };
        let tail_pos = match expected {
            Some(exp) => pos.tail_pos(exp),
            None => pos.untyped_tail_pos(),
        };
        let ht = self.value_tail_htype(tail, tail_pos, scope)?;
        if is_match {
            let Some(ht) = ht else {
                return Ok(());
            };
            if ht == HType::Unit {
                return Err(branch_unit_value(tail.location, expected));
            }
            if is_result_type(ht) {
                return Ok(());
            }
            if let Some(exp) = expected
                && exp != ht
            {
                return Err(match_branch_type_mismatch(
                    &tail.location,
                    exp,
                    ht,
                    join.change_others,
                ));
            }
            if join.current.is_none() {
                join.current = Some(ht);
            }
            return Ok(());
        }
        join.accept(tail.location, ht)?;
        Ok(())
    }

    fn value_tail_htype(
        &self,
        tail: &Expr,
        tail_pos: BranchPos,
        scope: BranchScope<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if let ExprKind::Paren(inner) = &tail.kind {
            return self.value_tail_htype(inner, tail_pos, scope);
        }
        if matches!(
            tail.kind,
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
        ) {
            return self.check_branch_in_pos(tail, tail_pos, scope);
        }
        if let ExprKind::Print { kw_loc, .. } = &tail.kind {
            self.check_expr_bound(tail, scope.env, scope.return_ty, scope.tp, scope.loop_depth)?;
            return Err(print_where_value_in(*kw_loc, tail_pos.context(), false));
        }
        Ok(self.non_branch_htype(tail, scope))
    }

    fn check_block_in_pos(
        &self,
        location: Location,
        body: &ast::Block,
        pos: BranchPos,
        scope: BranchScope<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if pos.is_statement_like() || !block_completes(body) {
            self.check_discard_block_bound(body, scope)?;
            let ht = if pos.is_statement_like() {
                HType::Unit
            } else {
                pos.fallback_ht()
            };
            return Ok(Some(ht));
        }
        self.check_body_bound(
            body,
            scope.env,
            scope.return_ty,
            scope.tp,
            false,
            scope.loop_depth,
        )?;
        let wanted = pos.wanted();
        match (&body.tail, wanted) {
            (Some(tail), Some(expected)) => {
                self.check_body_bound_body_tail_only(tail, scope)?;
                let th = self
                    .value_tail_htype(tail, pos.tail_pos(expected), scope)?
                    .unwrap_or(expected);
                if th == HType::Unit {
                    return Err(block_unit_value(tail.location, Some(expected)));
                }
                if th != expected {
                    return Err(type_mismatch(tail.location, expected, th));
                }
                Ok(Some(th))
            }
            (Some(tail), None) => {
                self.check_body_bound_body_tail_only(tail, scope)?;
                let th = self
                    .value_tail_htype(tail, pos.untyped_tail_pos(), scope)?
                    .unwrap_or_else(|| pos.fallback_ht());
                if th == HType::Unit {
                    return Err(block_unit_value(tail.location, None));
                }
                Ok(Some(th))
            }
            (None, wanted_ty) => Err(block_unit_value(location, wanted_ty)),
        }
    }

    fn check_body_bound_body_tail_only(
        &self,
        tail: &Expr,
        scope: BranchScope<'_>,
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound(tail, scope.env, scope.return_ty, scope.tp, scope.loop_depth)
    }

    fn check_match_in_pos(
        &self,
        scrutinee: &Expr,
        arms: &[ast::MatchArm],
        kw_loc: Location,
        pos: BranchPos,
        scope: BranchScope<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        self.check_expr_bound(
            scrutinee,
            scope.env,
            scope.return_ty,
            scope.tp,
            scope.loop_depth,
        )?;
        let sty = self.expr_type(scrutinee, scope.env, scope.return_ty, scope.tp);
        if sty.is_some_and(|t| matches!(t, Type::Record(name, _) if name == scope.tp)) {
            return Err(bound_body_op(&kw_loc, "a `match` scrutinee of type `T`"));
        }
        if let Some(ht) = sty.and_then(|t| self.scope_htype(t, true))
            && (ht == HType::Unit || matches!(ht, HType::Record(_)))
        {
            return Err(invalid_match_target(&scrutinee.location, ht));
        }
        self.check_template_match_patterns(scrutinee, sty, arms, &kw_loc, scope.tp)?;
        if pos.is_statement_like() {
            for arm in arms {
                let arm_env = self.arm_env_for(sty, arm, scope);
                self.check_discard_block_bound(
                    &arm.body,
                    BranchScope {
                        env: &arm_env,
                        ..scope
                    },
                )?;
            }
            return Ok(Some(HType::Unit));
        }
        let mut join = JoinState::new(pos);
        for arm in arms {
            let arm_env = self.arm_env_for(sty, arm, scope);
            self.check_if_value_branch(
                &arm.body,
                &mut join,
                pos,
                BranchScope {
                    env: &arm_env,
                    ..scope
                },
                true,
            )?;
        }
        Ok(Some(join.current.unwrap_or_else(|| pos.fallback_ht())))
    }

    fn arm_env_for(&self, sty: Option<Type>, arm: &ast::MatchArm, scope: BranchScope<'_>) -> Env {
        let binding = arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
        env_with_arm_binding(scope.env, binding)
    }
}
