//! Shared `return`, unannotated `let` and postfix `?` rules for templates.
//!
//! Reuses the ordinary checker's diagnostic constructors so uncalled
//! `Copy`-bounded templates reject concrete `E1105`/`E1107`/`E1111` and
//! `E1132`–`E1134` mistakes with the same codes as plain functions, while
//! leaving `T`-dependent value types to instantiation.

use super::super::diagnostic::{
    bare_return_in_value_function, bare_return_with_label, is_parenthesised, missing_value_at_name,
    missing_value_with_label, type_mismatch, type_mismatch_in_unit_return, unit_in_unit_return,
    unit_return_where_value, unit_where_value_for_init, unit_where_value_parenthesised,
};
use super::super::flow::BodySummary;
use super::super::flow::body_summary;
use super::super::operator_diagnostic::{
    mismatch_in_operator_position, type_mismatch_in_return, type_mismatch_in_tail,
    type_mismatch_in_unit_tail_with_bare_return,
};
use super::super::outer_binary_operator;
use super::super::result_diagnostic::{
    question_error_domain, question_in_non_result_fn, question_in_non_result_fn_with_label,
    question_non_result,
};
use super::branch::is_branch_expr;
use super::*;

impl<'a> Specializer<'a> {
    /// Function-level missing-return precheck for non-unit return types.
    /// A `T: Copy` substitution can never be `()`, so `-> T` is also non-unit.
    pub(super) fn check_template_return_completeness(
        &self,
        f: &ast::Function,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(rt) = f.return_type else {
            return Ok(());
        };
        let summary = self
            .current_template_body
            .borrow()
            .unwrap_or_else(|| body_summary(&f.body, &f.name));
        if !summary.completes || f.body.tail.is_some() {
            return Ok(());
        }
        if type_mentions_param(rt, tp) {
            // A `T: Copy` return type is never unit; report the real written
            // type name (`T`, `Option<T>`, ...) rather than an `Int` placeholder.
            return Err(missing_value_with_label(
                &f.name_loc,
                &f.name,
                &rt.display(),
            ));
        }
        let Ok(rt_ht) = resolve_type_pos(rt, self.records, self.functions, Edition::M2, true)
        else {
            return Ok(());
        };
        if rt_ht == HType::Unit {
            return Ok(());
        }
        Err(missing_value_at_name(&f.name_loc, &f.name, rt_ht))
    }

    pub(super) fn check_bare_return_bound(
        &self,
        kw_loc: &Location,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(rt) = return_ty else {
            return Ok(());
        };
        if let Some(summary) = *self.current_template_body.borrow() {
            if type_mentions_param(rt, tp) {
                return Err(bare_return_with_label(
                    kw_loc,
                    &rt.display(),
                    "value",
                    summary,
                ));
            }
            let Ok(rt_ht) = resolve_type_pos(rt, self.records, self.functions, Edition::M2, true)
            else {
                return Ok(());
            };
            if rt_ht == HType::Unit {
                return Ok(());
            }
            return Err(bare_return_in_value_function(kw_loc, rt_ht, summary));
        }
        Ok(())
    }

    pub(super) fn check_return_concrete_value(
        &self,
        v: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        is_tail: bool,
    ) -> Result<(), Diagnostic> {
        if self.mentions(v, env, return_ty, tp) || is_branch_expr(v) {
            return Ok(());
        }
        let mut inner = v;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return Ok(());
        }
        let Some(found) = self.tail_concrete_htype(v, env, return_ty, tp) else {
            return Ok(());
        };
        if found == HType::Unit {
            // A `T`-dependent return type (`T` or `Option<T>`) is never unit
            // under `T: Copy`, so `return gu(1);` / a unit tail in such a
            // template is always `E1105` even before instantiation. Never
            // substitute an `Int` placeholder for the symbolic type name.
            if return_ty.is_some_and(|rt| type_mentions_param(rt, tp)) {
                return Err(super::super::diagnostic::unit_where_value(v.location));
            }
        }
        let want = match return_ty {
            None => HType::Unit,
            Some(rt) if !type_mentions_param(rt, tp) => self.return_htype(Some(rt)),
            Some(_) => return Ok(()),
        };
        if found == HType::Unit {
            if is_tail && want == HType::Unit {
                return Ok(());
            }
            let wrapped = is_parenthesised(v);
            return Err(match (is_tail, want == HType::Unit) {
                (true, false) => unit_where_value_parenthesised(v.location, Context::Tail(want), v),
                (true, true) => {
                    unit_where_value_parenthesised(v.location, Context::Expected(want), v)
                }
                (false, true) => unit_in_unit_return(v.location, wrapped),
                (false, false) => unit_return_where_value(v.location, want, wrapped),
            });
        }
        if found == want {
            return Ok(());
        }
        let facts = self.template_facts();
        if !is_tail {
            return Err(return_mismatch_help(v, want, found, facts));
        }
        Err(tail_mismatch_help(v, want, found, facts))
    }

    pub(super) fn check_let_unit_init(
        &self,
        init: &Expr,
        ty: Option<Type>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if self.mentions(init, env, return_ty, tp) {
            return Ok(());
        }
        let mut inner = init;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) || is_branch_expr(inner) {
            return Ok(());
        }
        if !self.value_is_unit(inner, env, return_ty, tp) {
            return Ok(());
        }
        let Some(want) = ty else {
            return Err(unit_where_value_for_init(init.location, init));
        };
        if type_mentions_param(want, tp) {
            return Err(super::super::diagnostic::unit_where_value_for_init(
                init.location,
                init,
            ));
        }
        if let Ok(ht) = resolve_type_pos(want, self.records, self.functions, Edition::M2, true)
            && ht != HType::Unit
            && !is_result_type(ht)
        {
            return Err(unit_where_value_parenthesised(
                init.location,
                Context::ExpectedInit(ht),
                init,
            ));
        }
        Ok(())
    }

    fn template_facts(&self) -> BodySummary {
        (*self.current_template_body.borrow()).unwrap_or(BodySummary {
            completes: true,
            reaches_tail: true,
            has_tail: true,
            value_returns: 1,
            bare_return: false,
            recursive: false,
        })
    }

    pub(super) fn check_propagate_htype(
        &self,
        operand_ht: Option<HType>,
        q_loc: Location,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if let Some(oht) = operand_ht {
            let is_result = matches!(oht, HType::Variant(v) if v.is_result());
            if !is_result {
                return Err(question_non_result(&q_loc, oht));
            }
        }
        if let Some(rt) = return_ty
            && type_mentions_param(rt, tp)
        {
            return Err(question_in_non_result_fn_with_label(&q_loc, &rt.display()));
        }
        let rt_ht = self.return_htype(return_ty);
        let HType::Variant(enclosing_variant) = rt_ht else {
            return Err(question_in_non_result_fn(&q_loc, rt_ht));
        };
        if !enclosing_variant.is_result() {
            return Err(question_in_non_result_fn(&q_loc, rt_ht));
        }
        if let Some(HType::Variant(ov)) = operand_ht
            && let Some(oerr) = ov.case("Err").and_then(|c| c.payload)
        {
            let rerr = enclosing_variant
                .case("Err")
                .and_then(|c| c.payload)
                .unwrap_or(HType::Int);
            if oerr != rerr {
                return Err(question_error_domain(&q_loc, oerr.name(), rerr.name()));
            }
        }
        Ok(())
    }

    fn return_htype(&self, return_ty: Option<Type>) -> HType {
        return_ty
            .and_then(|rt| {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
            })
            .unwrap_or(HType::Unit)
    }

    fn value_is_unit(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> bool {
        if matches!(expr.kind, ExprKind::Print { .. }) {
            return true;
        }
        if is_branch_expr(expr) {
            return false;
        }
        if self.expr_is_unit(expr, env, return_ty, tp) {
            return true;
        }
        self.expr_type(expr, env, return_ty, tp).and_then(|t| {
            resolve_type_pos(t, self.records, self.functions, Edition::M2, false).ok()
        }) == Some(HType::Unit)
    }
}

fn return_mismatch_help(v: &Expr, want: HType, found: HType, facts: BodySummary) -> Diagnostic {
    if want == HType::Unit {
        return type_mismatch_in_unit_return(v.location, found);
    }
    if let Some(op) = outer_binary_operator(v) {
        return mismatch_in_operator_position(v.location, want, found, op, Context::Return(want));
    }
    type_mismatch_in_return(v.location, want, found, facts)
}

fn tail_mismatch_help(v: &Expr, want: HType, found: HType, facts: BodySummary) -> Diagnostic {
    if want == HType::Unit {
        if facts.bare_return {
            return type_mismatch_in_unit_tail_with_bare_return(v.location, found);
        }
        return type_mismatch(v.location, want, found);
    }
    if let Some(op) = outer_binary_operator(v) {
        return mismatch_in_operator_position(v.location, want, found, op, Context::Tail(want));
    }
    type_mismatch_in_tail(
        v.location,
        want,
        found,
        facts.value_returns > 0,
        facts.recursive,
    )
}
