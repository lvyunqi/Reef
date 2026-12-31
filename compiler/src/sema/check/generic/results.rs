//! Shared `Result` constructor (`E1135`) and `Result` exit (`E1130`/`E1131`)
//! rules for uncalled generic templates.
//!
//! Only positions whose `Context` or concrete expression type is decided
//! without `T` are checked here: `Result::Ok`/`Result::Err` require an
//! enclosing `Result` `Context::Return`/`Context::Tail` exactly as in
//! `case_match::check_result_case`, and concrete `Result`-typed non-branch
//! expressions follow the ordinary `Store`/`Forward`/`Discard`/`Consume`
//! exit rule (`check_result_exit`).

use super::super::diagnostic::type_mismatch;
use super::super::result_diagnostic::{
    result_constructor_unresolved, result_discarded, result_stored,
};
use super::super::sum_diagnostic::unknown_case;
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ExitMode {
    Store,
    Forward,
    Consume,
    Discard,
}

fn exit_mode_for_rmode(rmode: ResultUse) -> ExitMode {
    match rmode {
        ResultUse::Forward => ExitMode::Forward,
        ResultUse::Consume => ExitMode::Consume,
        ResultUse::Discard => ExitMode::Discard,
        ResultUse::Store => ExitMode::Store,
    }
}

impl<'a> Specializer<'a> {
    /// Checks a `Result::Case` constructor in a template: unknown case names
    /// report `E1019`, and the constructor requires a concrete `Result`
    /// `Context::Return`/`Context::Tail` (`E1135` otherwise). Concrete
    /// payload mismatches report `E1101` through `type_mismatch`.
    pub(super) fn check_result_case_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Case {
            case,
            case_loc,
            value,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        if !matches!(case.as_str(), "Ok" | "Err") {
            return Err(unknown_case(case_loc, "Result", case, true));
        }
        let enclosing = match ctx {
            Context::Return(ht) | Context::Tail(ht) if matches!(ht, HType::Variant(v) if v.is_result()) => {
                ht
            }
            _ => return Err(result_constructor_unresolved(&expr.location, case)),
        };
        let HType::Variant(rv) = enclosing else {
            return Ok(());
        };
        let Some(payload_case) = rv.case(case) else {
            return Ok(());
        };
        if let (Some(v), Some(expected_ht)) = (value, payload_case.payload)
            && !is_result_type(expected_ht)
            && let Some(vht) = self.non_param_htype(v, env, return_ty, tp)
            && vht != expected_ht
        {
            return Err(type_mismatch(v.location, expected_ht, vht));
        }
        Ok(())
    }

    /// Verifies `Ok`/`Err` payload presence after `check_result_case_bound`
    /// has resolved the enclosing `Result` type (`E1135` takes precedence),
    /// matching `Checker::check_result_case` -> `check_case_payload_shape`.
    pub(super) fn check_result_payload_shape_bound(
        &self,
        expr: &Expr,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Case {
            case,
            value,
            parenthesised,
            open_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        let ht = match ctx {
            Context::Return(ht) | Context::Tail(ht) => ht,
            _ => return Ok(()),
        };
        let HType::Variant(rv) = ht else {
            return Ok(());
        };
        if !rv.is_result() {
            return Ok(());
        }
        let Some(decl) = rv.case(case.as_str()) else {
            return Ok(());
        };
        let open_loc = *open_loc;
        match (decl.payload, value.as_deref()) {
            (None, Some(inner)) => Err(super::super::sum_diagnostic::case_payload_shape(
                &open_loc.unwrap_or(inner.location),
                rv,
                decl,
                true,
            )),
            (None, None) if *parenthesised => {
                Err(super::super::sum_diagnostic::case_payload_shape(
                    &open_loc.unwrap_or(expr.location),
                    rv,
                    decl,
                    true,
                ))
            }
            (Some(_), None) => Err(super::super::sum_diagnostic::case_payload_shape(
                &open_loc.unwrap_or(expr.location),
                rv,
                decl,
                false,
            )),
            _ => Ok(()),
        }
    }

    /// Checks a non-branch expression whose concrete type is `Result<T, E>`
    /// against the surrounding position's `Result` consumption mode:
    /// `Store` rejects with `E1130`, `Discard` with `E1131` (following the outer
    /// `ResultUse`). Untyped `Context::Value` positions are left to position helpers (`print` args,
    /// discard statements, branch tails) so each position's exact code is
    /// preserved.
    pub(super) fn check_result_exit_bound(
        &self,
        expr: &Expr,
        _ctx: Context,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if matches!(
            expr.kind,
            ExprKind::If { .. }
                | ExprKind::Match { .. }
                | ExprKind::Block(_)
                | ExprKind::Paren(_)
                | ExprKind::Propagate { .. }
        ) {
            return Ok(());
        }
        let Some(ty) = self.expr_type(expr, env, return_ty, tp) else {
            return Ok(());
        };
        if !matches!(ty, Type::Result(..)) {
            return Ok(());
        }
        // Concrete `Result` AST types never mention the template `T` in a
        // position the precheck inspects (resolve via `is_result_type`).
        let Ok(ht) = resolve_type_pos(ty, self.records, self.functions, Edition::M2, true) else {
            return Ok(());
        };
        if !is_result_type(ht) {
            return Ok(());
        }
        let exit_loc = self.expr_outer_loc.get().unwrap_or(expr.location);
        match exit_mode_for_rmode(self.expr_rmode.get()) {
            ExitMode::Store => Err(result_stored(&exit_loc, ht.name())),
            ExitMode::Discard => Err(result_discarded(&exit_loc, ht.name())),
            ExitMode::Forward | ExitMode::Consume => Ok(()),
        }
    }

    /// Checks a `return`/function-tail operand against a `Result` expected
    /// type: concrete non-`Result` values report `E1101` like `return_value`.
    /// Checks `print` arguments for a `Result` value (`E1131`, matching the
    /// ordinary `print_arguments` check before its `Result` type check).
    pub(super) fn check_print_result_arg(
        &self,
        arg: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let mut inner = arg;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(
            inner.kind,
            ExprKind::If { .. }
                | ExprKind::Match { .. }
                | ExprKind::Block(_)
                | ExprKind::Case { .. }
        ) {
            // Mirrors `probe_type`, which returns `None` for case constructors
            // and branch expressions: `Result::Ok`/`Err` then report `E1135`
            // (unresolved constructor context) before `Result` type rules.
            return Ok(());
        }
        if let Some(ty) = self.expr_type(inner, env, return_ty, tp)
            && matches!(ty, Type::Result(..))
            && let Ok(ht) = resolve_type_pos(ty, self.records, self.functions, Edition::M2, true)
            && is_result_type(ht)
        {
            return Err(result_discarded(&arg.location, ht.name()));
        }
        Ok(())
    }
}
