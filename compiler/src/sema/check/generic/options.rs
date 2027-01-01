//! Context-aware `Option::None` / `Option::Some` checks for generic templates.
//!
//! Mirrors `case_match::check_option_case`: an enclosing concrete `Option<T>`
//! expectation (from `required_type(ctx)`) supplies the element type; without
//! one, `None` (or bare `Some` without a payload) reports `E1021` in concrete
//! positions, while `Some(value)` infers from `value` itself rather than
//! forcing the template's type parameter `T`.
//!
//! Positions whose expectation depends on the template's own `T` carry
//! `Context::SymbolicParam` in the precheck so their element type is checked
//! after monomorphization (for example `fn f<T: Copy>() -> Option<T> { Option::None }`),
//! while container shape rules (`Option::None(1)` -> `E1017`) still run.

use super::super::operand_context::required_type;
use super::super::sum_diagnostic::{case_payload_shape, unknown_case, unresolved_option_type};
use super::subst::value_htype_to_ast;
use super::*;

fn ov_shape(records: &RecordTable) -> &'static crate::hir::VariantType {
    records.option(HType::Int)
}

#[derive(Clone, Copy)]
struct OptionCaseSite<'e> {
    case: &'e str,
    loc: Location,
    value: Option<&'e Expr>,
    parenthesised: bool,
    variant: &'static crate::hir::VariantType,
}

impl<'a> Specializer<'a> {
    /// Checks an `Option::...` expression in a template and returns
    /// `Some(payload_target_type)` when the payload must match a specific
    /// element type (from context), or `None` when `Some` infers from its
    /// argument (or in a `T`-dependent position where inference is deferred).
    pub(super) fn check_option_case_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        pos: (Context, Option<OptInnerCtx>),
    ) -> Result<Option<Type>, Diagnostic> {
        let (ctx, opt_inner) = pos;
        let ExprKind::Case {
            case,
            case_loc,
            value,
            parenthesised,
            open_loc,
            ..
        } = &expr.kind
        else {
            return Ok(None);
        };
        if !matches!(case.as_str(), "None" | "Some") {
            return Err(unknown_case(case_loc, "Option", case, true));
        }
        let expected_option: Option<&'static crate::hir::VariantType> = match required_type(ctx) {
            Some(HType::Variant(v)) if v.builtin_name == Some("Option") => Some(v),
            _ => None,
        };
        let loc = open_loc.unwrap_or(expr.location);
        if let Some(ov) = expected_option {
            let site = OptionCaseSite {
                case,
                loc,
                value: value.as_deref(),
                parenthesised: *parenthesised,
                variant: ov,
            };
            return self.check_expected_option_payload(expr, site, env, return_ty, tp, loop_depth);
        }
        if let Some(opt_ctx) = opt_inner {
            return self.check_symbolic_option_payload(
                (
                    expr.location,
                    loc,
                    case,
                    value.as_deref(),
                    *parenthesised,
                    ov_shape(self.records),
                ),
                (opt_ctx, env, return_ty, tp, loop_depth),
            );
        }
        // No concrete `Option` expectation in `ctx`.
        if case == "None" {
            if matches!(ctx, Context::SymbolicParam(_)) {
                if value.is_some() || *parenthesised {
                    let ov = self.records.option(HType::Int);
                    let decl_case = ov.case("None").expect("Option has None");
                    let at = open_loc.unwrap_or(expr.location);
                    return Err(case_payload_shape(&at, ov, decl_case, true));
                }
                // Reached with `expected_option_inner == None`: the surrounding
                // position expects bare `T`, not an `Option` container, so
                // `Option::None` has no `Option` element context to infer from
                // (`Option<T>`'s `Some` payload of type `T`, `let v: T`, etc.).
                // Report `E1021` just like `Checker::option_none_layout` when
                // no `Option` type is required by the position.
                return Err(unresolved_option_type(&expr.location, "None"));
            }
            // Matches `Checker::option_none_layout`: without an expected
            // `Option<T>`, `None` cannot be resolved and reports `E1021` at
            // `expr.location` before any surplus payload expression is checked.
            return Err(unresolved_option_type(&expr.location, "None"));
        }
        // `case == "Some"` without a known expected Option.
        let Some(v) = value.as_ref() else {
            if matches!(ctx, Context::SymbolicParam(_)) {
                let ov = self.records.option(HType::Int);
                let decl_case = ov.case("Some").expect("Option has Some");
                return Err(case_payload_shape(&expr.location, ov, decl_case, false));
            }
            return Err(unresolved_option_type(&expr.location, "Some"));
        };
        self.check_expr_bound(v, env, return_ty, tp, loop_depth, Context::Value)?;
        // `Option::Some()` empty parentheses: ordinary checker checks
        // payload shape after inferring from value (value is Some syntactically
        // with `parenthesised: true` and inner expr, so shape is valid unless
        // value is unit).
        if self.tail_concrete_htype(v, env, return_ty, tp) == Some(HType::Unit) {
            return Err(super::super::diagnostic::unit_where_value_for_init(
                v.location, v,
            ));
        }
        Ok(None)
    }

    fn check_symbolic_option_payload(
        &self,
        site: (
            Location,
            Location,
            &str,
            Option<&Expr>,
            bool,
            &'static crate::hir::VariantType,
        ),
        pos: (OptInnerCtx, &Env, Option<Type>, &str, usize),
    ) -> Result<Option<Type>, Diagnostic> {
        let (expr_loc, loc, case, value, parenthesised, ov) = site;
        let (opt_ctx, env, return_ty, tp, loop_depth) = pos;
        let inner_ty = opt_ctx.ty;
        if case == "None" {
            if value.is_some() || parenthesised {
                let decl_case = ov.case("None").expect("Option has None");
                return Err(case_payload_shape(&loc, ov, decl_case, true));
            }
            return Ok(None);
        }
        let Some(v) = value else {
            let decl_case = ov.case("Some").expect("Option has Some");
            return Err(case_payload_shape(&expr_loc, ov, decl_case, false));
        };
        if opt_ctx.belongs_to_outer_tp && type_mentions_param(inner_ty, tp) {
            let next_opt_inner = outer_opt_inner_ctx(match inner_ty {
                Type::Option(nested, _) => Some(*nested),
                _ => None,
            });
            let vctx = self.expected_pos_context(inner_ty, tp, false);
            self.check_expr_bound_opt(v, env, return_ty, tp, loop_depth, (vctx, next_opt_inner))?;
            self.check_option_payload_type(v, inner_ty, env, return_ty, tp)?;
        } else {
            // `inner_ty` belongs to a *callee* template's parameter (e.g. `U` in
            // `f(Option::Some(x))` with `f` taking `Option<U>`), not the enclosing
            // template's `T`. Unifying `U` with the payload's type is handled by
            // `infer_template_call` right after argument checks; here we only
            // check the payload's own inner errors and non-unit shape.
            self.check_expr_bound(v, env, return_ty, tp, loop_depth, Context::Value)?;
            if self.tail_concrete_htype(v, env, return_ty, tp) == Some(HType::Unit) {
                return Err(super::super::diagnostic::unit_where_value_for_init(
                    v.location, v,
                ));
            }
        }
        Ok(None)
    }

    fn check_expected_option_payload(
        &self,
        expr: &Expr,
        ctx_site: OptionCaseSite<'_>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<Type>, Diagnostic> {
        let OptionCaseSite {
            case,
            loc,
            value,
            parenthesised,
            variant: ov,
        } = ctx_site;
        let decl_case = ov.case(case).expect("Option has None and Some");
        if case == "None" {
            if value.is_some() || parenthesised {
                return Err(case_payload_shape(&loc, ov, decl_case, true));
            }
            return Ok(None);
        }
        let Some(v) = value else {
            return Err(case_payload_shape(&expr.location, ov, decl_case, false));
        };
        let pty = decl_case
            .payload
            .and_then(|pht| value_htype_to_ast(pht, expr.location));
        let vctx = pty
            .map(|pt| self.expected_pos_context(pt, tp, false))
            .unwrap_or(Context::Value);
        self.check_expr_bound(v, env, return_ty, tp, loop_depth, vctx)?;
        if let Some(pty) = pty {
            self.check_option_payload_type(v, pty, env, return_ty, tp)?;
        }
        Ok(None)
    }

    fn check_option_payload_type(
        &self,
        v: &Expr,
        pty: Type,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        // An `Option<T>` element is non-unit under `T: Copy` too: a unit
        // payload such as `Option::Some(gu(1))` or `Option::Some(u())` must
        // report `E1105` at definition time rather than passing `resolve_type_pos`
        // (which cannot resolve symbolic `T`) and failing later or escaping.
        if type_mentions_param(pty, tp)
            && !self.mentions(v, env, return_ty, tp)
            && self.tail_concrete_htype(v, env, return_ty, tp) == Some(HType::Unit)
        {
            return Err(super::super::diagnostic::unit_where_value(v.location));
        }
        if let Ok(pht) = resolve_type_pos(pty, self.records, self.functions, Edition::M2, false)
            && pht != HType::Unit
            && !is_result_type(pht)
            && let Some(d) = self.unit_in_value_pos(v, Context::Expected(pht), env, return_ty, tp)
        {
            return Err(d);
        }
        let vt_opt = self.expr_type(v, env, return_ty, tp);
        if type_mentions_param(pty, tp) {
            // Structural agreement for `T` / `Option<T>` expectations: `T`,
            // `Option<T>` and `Option<Option<T>>` are distinct shapes. Concrete
            // non-`T` payloads such as `Option::Some(1)` in `-> Option<T>` (or
            // `Option::None` in an `Option::Some` payload expecting bare `T`,
            // handled above via `E1021`) do not satisfy arbitrary `T`.
            // Diverging (`Never`) payloads yield `None` from `expr_type` and
            // adapt to the expected `T`-dependent type.
            if let Some(vt) = vt_opt
                && !same_type(pty, vt)
            {
                return Err(super::bound::bound_concrete_mismatch(
                    &v.location,
                    pty,
                    &vt.display(),
                ));
            }
            return Ok(());
        }
        if let Some(vt) = vt_opt {
            if type_mentions_param(vt, tp) {
                return Err(super::bound::bound_concrete_mismatch(&v.location, pty, tp));
            }
            if let Some(d) = self.ast_type_mismatch(v.location, pty, vt) {
                return Err(d);
            }
        }
        Ok(())
    }
}
