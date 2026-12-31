//! Statement-level discard rules for generic template precheck.
//!
//! Distinguishes implicit discard (`Stmt::Expr`), explicit `discard expr;`
//! and loop control so uncalled templates follow the same M2 statement rules
//! (`E1110`, `E1111`, `E1105`, `E1112`, `E1131`) as expanded instances.

use super::super::diagnostic::{
    discarded_print_value, discarded_unit_value, discarded_value, is_parenthesised,
};
use super::super::result_diagnostic::result_discarded;
use super::branch::is_branch_expr;
use super::*;

impl<'a> Specializer<'a> {
    pub(super) fn check_discard_stmt(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if is_branch_expr(expr) {
            let spec = super::branch::PosSpec {
                ctx: Context::Value,
                rmode: ResultUse::Discard,
                outer_loc: expr.location,
            };
            self.check_branch_pos(expr, spec, env, return_ty, tp, loop_depth)?;
        } else {
            self.check_expr_bound(expr, env, return_ty, tp, loop_depth, Context::Value)?;
        }
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if let ExprKind::Print { kw_loc, .. } = &inner.kind {
            return Err(discarded_print_value(*kw_loc, is_parenthesised(expr)));
        }
        if self.expr_is_unit(inner, env, return_ty, tp) {
            return Err(discarded_unit_value(expr.location, is_parenthesised(expr)));
        }
        if let Some(ht) = self.expr_type(inner, env, return_ty, tp)
            && matches!(ht, Type::Result(..))
            && let Ok(rht) = resolve_type_pos(ht, self.records, self.functions, Edition::M2, true)
            && is_result_type(rht)
        {
            return Err(result_discarded(&expr.location, rht.name()));
        }
        Ok(())
    }

    pub(super) fn check_implicit_discard_stmt(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        self.check_expr_bound(expr, env, return_ty, tp, loop_depth, Context::Discarded)?;
        if is_branch_expr(expr) {
            return Ok(());
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return Ok(());
        }
        if let Some(d) = self.discard_result_diagnostic(inner, env, return_ty, tp) {
            return Err(d);
        }
        Ok(())
    }

    pub(super) fn discard_result_diagnostic(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<Diagnostic> {
        if matches!(
            expr.kind,
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_) | ExprKind::Paren(_)
        ) {
            return None;
        }
        if self.expr_is_unit(expr, env, return_ty, tp) {
            return None;
        }
        let ty = self.expr_type(expr, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        let ht = resolve_type_pos(ty, self.records, self.functions, Edition::M2, false).ok()?;
        if ht == HType::Unit {
            return None;
        }
        if is_result_type(ht) {
            return Some(result_discarded(&expr.location, ht.name()));
        }
        let rt_ht = return_ty
            .and_then(|rt| {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
            })
            .unwrap_or(HType::Unit);
        Some(discarded_value(expr.location, ht, rt_ht))
    }
}
