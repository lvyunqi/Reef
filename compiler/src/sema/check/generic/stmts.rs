//! Statement-level discard rules for generic template precheck.
//!
//! Distinguishes implicit discard (`Stmt::Expr`), explicit `discard expr;`
//! and loop control so uncalled templates follow the same M2 statement rules
//! (`E1110`, `E1111`, `E1105`, `E1112`, `E1131`) as expanded instances.

use super::super::diagnostic::{discarded_print_value, discarded_unit_value, is_parenthesised};
use super::branch::{PosSpec, is_branch_expr};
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
        if self
            .bridge_explicit_discard(expr, env, return_ty, tp, loop_depth)?
            .is_some()
        {
            return Ok(());
        }
        let spec = PosSpec {
            ctx: Context::Value,
            rmode: ResultUse::Discard,
            outer_loc: expr.location,
            opt_inner: None,
        };
        if is_branch_expr(expr) {
            self.check_branch_pos(expr, spec, env, return_ty, tp, loop_depth)?;
            return Ok(());
        }
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if let ExprKind::Print { kw_loc, .. } = &inner.kind {
            self.check_expr_bound(
                inner,
                env,
                return_ty,
                tp,
                loop_depth,
                Context::Expected(HType::Unit),
            )?;
            return Err(discarded_print_value(*kw_loc, is_parenthesised(expr)));
        }
        self.check_expr_bound_rmode(
            expr,
            env,
            return_ty,
            tp,
            loop_depth,
            (Context::Value, Some(ResultUse::Discard)),
        )?;
        if self.tail_concrete_htype(inner, env, return_ty, tp) == Some(HType::Unit) {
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
        if self.bridge_discarded_expr(expr, env, return_ty, tp, loop_depth)? {
            return Ok(());
        }
        if is_branch_expr(expr) {
            self.check_branch_pos(
                expr,
                PosSpec::from_context(Context::Discarded, expr.location),
                env,
                return_ty,
                tp,
                loop_depth,
            )?;
            return Ok(());
        }
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return self.check_expr_bound(
                inner,
                env,
                return_ty,
                tp,
                loop_depth,
                Context::Expected(HType::Unit),
            );
        }
        self.check_discarded_tail_nonbranch(expr, env, return_ty, tp, loop_depth)
    }
}
