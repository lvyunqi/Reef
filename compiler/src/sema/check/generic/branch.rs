//! Context-aware `if`/`match`/block checks for generic templates.
//!
//! Distinguishes statement-like positions (branches discarded, `else`
//! optional, non-unit tails rejected with `E1112`) from value positions
//! (`else` required with `E1113`, completing branches must produce one
//! non-unit type with `E1114`/`E1105`), while reusing `Copy`-bound checks on
//! every condition and body.

use super::super::diagnostic::{
    branch_type_mismatch, branch_unit_value, discarded_value, missing_if_value,
};
use super::super::flow::block_completes;
use super::bound::bound_body_op;
use super::*;

impl<'a> Specializer<'a> {
    pub(super) fn check_if_conditions(
        &self,
        branches: &[(Expr, ast::Block)],
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        for (cond, _) in branches {
            self.check_cond_for_if(cond, env, return_ty, tp, loop_depth)?;
        }
        Ok(())
    }

    fn check_cond_for_if(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound(cond, env, return_ty, tp, loop_depth)?;
        let mentions = self
            .expr_type(cond, env, return_ty, tp)
            .is_some_and(|t| type_mentions_param(t, tp));
        if mentions {
            return Err(bound_body_op(&cond.location, "an `if` condition on `T`"));
        }
        if let Some(ht) = self.concrete_cond_htype(cond, env, return_ty, tp)
            && ht != HType::Bool
        {
            return Err(super::super::diagnostic::non_bool_condition(
                cond.location,
                "if",
                ht,
            ));
        }
        Ok(())
    }

    fn concrete_cond_htype(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        if matches!(cond.kind, ExprKind::If { .. } | ExprKind::Match { .. }) {
            return None;
        }
        let ty = self.expr_type(cond, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        resolve_type_pos(ty, self.records, self.functions, Edition::M2, false).ok()
    }

    /// Extra concrete branch-join validation for a value `if` (`E1113`/`E1114`/`E1105`).
    pub(super) fn check_value_if_join(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        self.check_value_if_join_with_expected(expr, None, env, return_ty, tp)
    }

    pub(super) fn check_value_if_join_with_expected(
        &self,
        expr: &Expr,
        expected: Option<Type>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let ExprKind::If {
            branches,
            else_block,
        } = &expr.kind
        else {
            return Ok(());
        };
        let mut branch_ht: Option<HType> = expected
            .filter(|want| !type_mentions_param(*want, tp))
            .and_then(|want| {
                resolve_type_pos(want, self.records, self.functions, Edition::M2, true).ok()
            })
            .filter(|ht| *ht != HType::Unit);
        for (_, b) in branches {
            self.merge_if_branch_ht(b, &mut branch_ht, env, return_ty, tp)?;
        }
        let Some(else_body) = else_block else {
            return Err(missing_if_value(expr.location, branch_ht));
        };
        self.merge_if_branch_ht(else_body, &mut branch_ht, env, return_ty, tp)?;
        Ok(())
    }

    fn merge_if_branch_ht(
        &self,
        body: &ast::Block,
        branch_ht: &mut Option<HType>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if !block_completes(body) {
            return Ok(());
        }
        let Some(tail) = &body.tail else {
            return Err(branch_unit_value(body.location, *branch_ht));
        };
        let Some(ht) = self.concrete_tail_htype(tail, env, return_ty, tp) else {
            // Symbolic `T` branch or unknown: symbolic agreement is checked
            // by `check_types_agree_on_param`; skip concrete comparison.
            return Ok(());
        };
        if ht == HType::Unit {
            return Err(branch_unit_value(tail.location, *branch_ht));
        }
        match *branch_ht {
            Some(expected) if expected != ht => {
                return Err(branch_type_mismatch(tail.location, expected, ht, true));
            }
            None => *branch_ht = Some(ht),
            Some(_) => {}
        }
        Ok(())
    }

    fn concrete_tail_htype(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        let mut inner = tail;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return Some(HType::Unit);
        }
        if self.expr_is_unit(inner, env, return_ty, tp) {
            return Some(HType::Unit);
        }
        if matches!(inner.kind, ExprKind::If { .. } | ExprKind::Match { .. }) {
            return None;
        }
        let ty = self.expr_type(inner, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        let ht = resolve_type_pos(ty, self.records, self.functions, Edition::M2, false).ok()?;
        if is_result_type(ht) {
            return None;
        }
        Some(ht)
    }

    /// Statement-position `if`/`match`/block: `Copy`-bound check conditions
    /// and statements, and apply the discard-tail rule (`E1112`) on any
    /// branch tail producing a concrete non-unit value.
    pub(super) fn check_statement_like_branch(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Paren(inner) => {
                self.check_statement_like_branch(inner, env, return_ty, tp, loop_depth)
            }
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    self.check_cond_for_if(cond, env, return_ty, tp, loop_depth)?;
                    self.check_discard_branch_body(b, env, return_ty, tp, loop_depth)?;
                }
                if let Some(b) = else_block {
                    self.check_discard_branch_body(b, env, return_ty, tp, loop_depth)?;
                }
                Ok(())
            }
            ExprKind::Block(b) => self.check_discard_branch_body(b, env, return_ty, tp, loop_depth),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                if self
                    .expr_type(scrutinee, env, return_ty, tp)
                    .is_some_and(|t| type_mentions_param(t, tp))
                {
                    return Err(bound_body_op(
                        &scrutinee.location,
                        "a `match` scrutinee of type `T`",
                    ));
                }
                self.check_expr_bound(scrutinee, env, return_ty, tp, loop_depth)?;
                for arm in arms {
                    let binding = arm_pattern_binding(
                        &arm.pattern,
                        self.expr_type(scrutinee, env, return_ty, tp),
                        self.records,
                        self.functions,
                    );
                    let arm_env = env_with_arm_binding(env, binding);
                    self.check_discard_branch_body(&arm.body, &arm_env, return_ty, tp, loop_depth)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(super) fn check_stmt_if_bound(
        &self,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        for (cond, b) in branches {
            self.check_cond_for_if(cond, env, return_ty, tp, loop_depth)?;
            self.check_discard_branch_body(b, env, return_ty, tp, loop_depth)?;
        }
        if let Some(b) = else_block {
            self.check_discard_branch_body(b, env, return_ty, tp, loop_depth)?;
        }
        Ok(())
    }

    pub(super) fn check_discard_branch_body(
        &self,
        body: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        self.check_body_bound(body, env, return_ty, tp, false, loop_depth)?;
        let Some(tail) = &body.tail else {
            return Ok(());
        };
        if !block_completes(body) {
            // `check_body_bound` with check_tail=false already checked the
            // tail's inner `Copy` bound.
            return Ok(());
        }
        if let Some(ht) = self.concrete_tail_htype(tail, env, return_ty, tp)
            && ht != HType::Unit
        {
            let rt_ht = return_ty
                .and_then(|rt| {
                    resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
                })
                .unwrap_or(HType::Unit);
            return Err(discarded_value(tail.location, ht, rt_ht));
        }
        Ok(())
    }

    pub(super) fn check_return_position_if_value(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(rt) = return_ty else {
            return Ok(());
        };
        if !type_mentions_param(rt, tp)
            && let Ok(ht) = resolve_type_pos(rt, self.records, self.functions, Edition::M2, true)
            && ht == HType::Unit
        {
            return Ok(());
        }
        self.check_value_if_join_with_expected(tail, Some(rt), env, return_ty, tp)
    }
}
