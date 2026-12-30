//! Statement-level discard rules for generic template precheck.
//!
//! Distinguishes implicit discard (`Stmt::Expr`), explicit `discard expr;`
//! and loop control so uncalled templates follow the same M2 statement rules
//! (`E1110`, `E1111`, `E1105`, `E1112`, `E1131`) as expanded instances.

use super::super::diagnostic::{
    discarded_print_value, discarded_unit_value, discarded_value, is_parenthesised,
};
use super::super::result_diagnostic::result_discarded;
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
        self.check_expr_subterms(expr, env, return_ty, tp, loop_depth)?;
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
        if let ExprKind::Print { args, kw_loc } = &inner.kind {
            for a in args {
                self.check_expr_bound(a, env, return_ty, tp, loop_depth)?;
            }
            return Ok(());
        }
        // Value-position errors inside the statement's subexpressions come
        // first; the statement's own discard type is judged on its result.
        self.check_expr_subterms(expr, env, return_ty, tp, loop_depth)?;
        if let Some(d) = self.discard_result_diagnostic(expr, env, return_ty, tp) {
            return Err(d);
        }
        Ok(())
    }

    fn check_expr_subterms(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Paren(inner)
            | ExprKind::Unary { operand: inner, .. }
            | ExprKind::Propagate { operand: inner, .. } => {
                self.check_expr_bound(inner, env, return_ty, tp, loop_depth)
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.check_expr_bound(lhs, env, return_ty, tp, loop_depth)?;
                self.check_expr_bound(rhs, env, return_ty, tp, loop_depth)
            }
            ExprKind::Call { args, .. } => {
                for a in args {
                    self.check_expr_bound(a, env, return_ty, tp, loop_depth)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn discard_result_diagnostic(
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
            // Blocks and branches have their own discard-tail rules handled
            // by the expanded instances; avoid double-joining here.
            if let ExprKind::Block(b) = &expr.kind
                && b.tail.is_none()
            {
                return None;
            }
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
