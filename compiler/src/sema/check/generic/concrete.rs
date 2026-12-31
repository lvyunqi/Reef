//! Ordinary concrete-type checks for non-`T` parts of generic templates.
//!
//! Reuses the ordinary checker's `check_binary_operand_types` and diagnostic
//! builders so concrete mistakes inside a template report the same codes as
//! the same code in a non-generic function, even when the template is unused.
//! Multi-branch expressions (`if`/`match`) are left to the ordinary checker
//! on expanded instances to avoid join-order false positives.

use super::super::diagnostic::{
    is_parenthesised, print_argument_type, type_mismatch, unit_where_value_parenthesised,
};
use super::super::name_diagnostic::{
    variable_called_as_function, variable_called_as_function_symbolic,
};
use super::super::operator_diagnostic::bad_unary_operand;
use super::super::record_diagnostic::{
    duplicate_initializer, field_access_non_record, field_order, missing_fields, positional_record,
    unknown_field,
};
use super::bound::{bound_body_op, bound_concrete_mismatch};
use super::check_binary_operand_types;
use super::*;

impl<'a> Specializer<'a> {
    pub(super) fn is_direct_str(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Str(_) => true,
            ExprKind::Paren(inner) => self.is_direct_str(inner),
            _ => false,
        }
    }

    pub(super) fn check_concrete_unary_htype(
        &self,
        expr: &Expr,
        ht: HType,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Unary {
            operand,
            op_loc,
            op,
        } = &expr.kind
        else {
            return Ok(());
        };
        let wanted = HType::unary_operand(*op);
        if is_result_type(ht) {
            return Ok(());
        }
        if ht != wanted {
            return Err(bad_unary_operand(
                *op_loc,
                *op,
                ht,
                ctx,
                is_parenthesised(operand),
                operand.span,
            ));
        }
        Ok(())
    }

    pub(super) fn check_concrete_binary_htype(
        &self,
        expr: &Expr,
        lht: HType,
        rht: HType,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Binary {
            lhs,
            rhs,
            op_loc,
            op,
        } = &expr.kind
        else {
            return Ok(());
        };
        if is_result_type(lht) || is_result_type(rht) {
            return Ok(());
        }
        check_binary_operand_types(
            *op_loc,
            *op,
            lht,
            rht,
            is_parenthesised(lhs),
            is_parenthesised(rhs),
            ctx,
        )?;
        Ok(())
    }

    pub(super) fn check_concrete_print_arg_htype(
        &self,
        arg: &Expr,
        ht: HType,
    ) -> Result<(), Diagnostic> {
        if ht == HType::Unit {
            return Err(unit_where_value_parenthesised(
                arg.location,
                Context::Value,
                arg,
            ));
        }
        if !is_result_type(ht) && !matches!(ht, HType::Int | HType::Bool) {
            return Err(print_argument_type(arg.location, ht));
        }
        Ok(())
    }

    pub(super) fn non_param_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        self.concrete_htype(expr, env, return_ty, tp)
    }

    /// Checks a field projection `base.name` in a non-bridged position.
    /// Mirrors `Checker::check_field`: the base is checked in `Context::Value`
    /// (so a `Result` base is `ResultUse::Store` and a unit-producing call is
    /// reported as `E1119` at `name_loc`, never `E1105`), then the base's
    /// resolved concrete type decides field existence. Branch bases return
    /// their checked type from the branch walker, and nested field bases
    /// resolve their projected type recursively; `T`-dependent or unknown
    /// bases return `None` without substituting an `Int` placeholder.
    pub(super) fn check_field_bound(
        &self,
        base: &Expr,
        name: &str,
        name_loc: &Location,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        let ht_opt = self.check_base_htype(base, env, return_ty, tp, loop_depth)?;
        if self.mentions(base, env, return_ty, tp) {
            return Err(bound_body_op(name_loc, "field access on `T`"));
        }
        let Some(ht) = ht_opt else {
            return Ok(());
        };
        match ht {
            HType::Record(r) => {
                if !r.fields.iter().any(|f| f.name == name) {
                    return Err(unknown_field(name_loc, r, name, false));
                }
            }
            HType::Int | HType::Bool | HType::Unit | HType::Variant(_) => {
                return Err(field_access_non_record(name_loc, name, ht));
            }
        }
        Ok(())
    }

    /// Checks `expr` in `Context::Value` and resolves its concrete value
    /// `HType` without `T` or `Int` placeholders. Branches come from
    /// `check_branch_pos`; non-branches run `check_expr_bound` in `Context::Value`
    /// and take `tail_concrete_htype` (which maps unit calls and `print` to
    /// `HType::Unit`), falling back to field-declaration lookup or `expr_type`
    /// for field/`Result` types not covered by `tail_concrete_htype`.
    fn check_base_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<HType>, Diagnostic> {
        if super::branch::is_branch_expr(expr) {
            return self.check_branch_pos(
                expr,
                super::branch::PosSpec::from_context(Context::Value, expr.location),
                env,
                return_ty,
                tp,
                loop_depth,
            );
        }
        self.check_expr_bound(expr, env, return_ty, tp, loop_depth, Context::Value)?;
        if let Some(ht) = self.tail_concrete_htype(expr, env, return_ty, tp) {
            return Ok(Some(ht));
        }
        if let ExprKind::Field {
            base,
            name,
            name_loc,
        } = &expr.kind
            && let Some(base_ht) = self.check_base_htype(base, env, return_ty, tp, loop_depth)?
            && let HType::Record(r) = base_ht
        {
            if let Some(f) = r.fields.iter().find(|f| f.name == name.as_str()) {
                return Ok(Some(f.ty));
            }
            if !self.mentions(base, env, return_ty, tp) {
                return Err(unknown_field(name_loc, r, name, false));
            }
        }
        if let Some(ty) = self.expr_type(expr, env, return_ty, tp)
            && !type_mentions_param(ty, tp)
            && let Ok(ht) = resolve_type_pos(ty, self.records, self.functions, Edition::M2, true)
        {
            return Ok(Some(ht));
        }
        Ok(None)
    }

    /// Validates one field slot's name, non-duplication and declaration
    /// position (the field-shape half of `Checker::check_construct`'s loop
    /// body, before the field's value is checked).
    pub(super) fn check_construct_field_shape(
        &self,
        rt: &'static crate::hir::RecordType,
        fields: &[ast::FieldInit],
        index: usize,
    ) -> Result<(), Diagnostic> {
        let f = &fields[index];
        let Some(declared) = rt
            .fields
            .iter()
            .find(|declared| declared.name == f.name.as_str())
        else {
            return Err(unknown_field(&f.name_loc, rt, &f.name, true));
        };
        if fields[..index].iter().any(|e| e.name == f.name) {
            return Err(duplicate_initializer(&f.name_loc, rt, &f.name));
        }
        let Some(expected) = rt.fields.get(index) else {
            return Err(duplicate_initializer(&f.name_loc, rt, &f.name));
        };
        if declared.name != expected.name {
            return Err(field_order(&f.name_loc, rt, expected.name, &f.name));
        }
        Ok(())
    }

    /// Validates the constructor head of a record construction (the callee
    /// part of `Checker::check_construct`, before any field is checked).
    pub(super) fn check_construct_callee(
        &self,
        site: (&str, &[ast::FieldInit], &Location, Context),
        scope: (&Env, &str),
    ) -> Result<Option<&'static crate::hir::RecordType>, Diagnostic> {
        let (name, fields, name_loc, ctx) = site;
        let (env, tp) = scope;
        if let Some(&idx) = self.functions.get(name) {
            let declared = &self.program.functions[idx];
            let samples: Vec<String> = declared
                .params
                .iter()
                .map(|param| Self::param_sample_text(param.ty, self.records, tp))
                .collect();
            let call = format!("{name}({})", samples.join(", "));
            let loc = fields.first().map_or(*name_loc, |f| f.name_loc);
            return Err(super::super::record_diagnostic::named_function(
                &loc, name, &call,
            ));
        }
        let Some(rt) = self.records.get(name) else {
            if Self::env_has(env, name) {
                return Err(self.local_callee_error(name, name_loc, env, tp, ctx));
            }
            return Err(unknown_callee(name_loc, name, ctx));
        };
        Ok(Some(rt))
    }

    /// Checks one record field's value against its declared field type,
    /// matching `Checker::check_construct`'s `self.expected(value, declared.ty)`.
    pub(super) fn check_construct_field_value(
        &self,
        field: &ast::FieldInit,
        declared_ty: HType,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        let fctx = Context::Expected(declared_ty);
        self.check_expr_bound(&field.value, env, return_ty, tp, loop_depth, fctx)?;
        if let Some(d) = self.unit_in_value_pos(&field.value, fctx, env, return_ty, tp) {
            return Err(d);
        }
        if self.tail_concrete_htype(&field.value, env, return_ty, tp) == Some(HType::Unit)
            && declared_ty != HType::Unit
        {
            return Err(unit_where_value_parenthesised(
                field.value.location,
                fctx,
                &field.value,
            ));
        }
        let Some(f_ast) = super::subst::value_htype_to_ast(declared_ty, field.name_loc) else {
            return Ok(());
        };
        if self.mentions(&field.value, env, return_ty, tp) {
            return Err(bound_concrete_mismatch(&field.name_loc, f_ast, tp));
        }
        if let Some(vt) = self.expr_type(&field.value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && let Some(d) = self.ast_type_mismatch(field.value.location, f_ast, vt)
        {
            return Err(d);
        }
        Ok(())
    }

    fn is_type_param_ref(ty: Type, records: &RecordTable) -> bool {
        match ty {
            Type::Record(name, _) => records.get(name).is_none() && records.variant(name).is_none(),
            Type::Option(inner, _) => Self::is_type_param_ref(*inner, records),
            Type::Result(ok, err, _) => {
                Self::is_type_param_ref(*ok, records) || Self::is_type_param_ref(*err, records)
            }
            Type::Int | Type::Bool => false,
        }
    }

    /// Sample argument text for `named_function` help (`E1120`): a parameter
    /// whose type is (or contains) a type parameter must never fall back to
    /// `ast_type`'s `Int` placeholder (`0`).
    pub(super) fn param_sample_text(param_ty: Type, records: &RecordTable, tp: &str) -> String {
        if type_mentions_param(param_ty, tp) || Self::is_type_param_ref(param_ty, records) {
            return "value".to_string();
        }
        super::super::sample_value(super::super::ast_type(param_ty, records)).to_string()
    }

    pub(super) fn check_concrete_let_init(
        &self,
        init: &Expr,
        want: Type,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if type_mentions_param(want, tp) {
            return Ok(());
        }
        let Some(it) = self.expr_type(init, env, return_ty, tp) else {
            return Ok(());
        };
        if let Some(d) = self.ast_type_mismatch(init.location, want, it) {
            return Err(d);
        }
        Ok(())
    }

    /// Checks one argument's value fit against one parameter type
    /// (unit-in-value and concrete `HType` mismatch), matching the
    /// per-argument body of `Checker::check_call`'s `self.expected` call.
    pub(super) fn check_single_param_concrete_fit(
        &self,
        arg: &Expr,
        param_ty: Type,
        scope: (&Env, Option<Type>, &str),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp) = scope;
        let pctx = self.expected_pos_context(param_ty, tp, false);
        if let Some(d) = self.unit_in_value_pos(arg, pctx, env, return_ty, tp) {
            return Err(d);
        }
        if let Some(vht) = self.concrete_htype(arg, env, return_ty, tp)
            && let Ok(pht) =
                resolve_type_pos(param_ty, self.records, self.functions, Edition::M2, false)
            && pht != vht
            && pht != HType::Unit
            && !is_result_type(pht)
        {
            return Err(type_mismatch(arg.location, pht, vht));
        }
        Ok(())
    }

    /// Reports callee errors for non-function callees (records, variants,
    /// local variables, unknown names) before any argument is checked,
    /// matching `Checker::check_call`.
    pub(super) fn check_plain_call_concrete(
        &self,
        expr: &Expr,
        call_site: (Context, &Env, &str),
    ) -> Result<(), Diagnostic> {
        let (ctx, env, tp) = call_site;
        let ExprKind::Call {
            name,
            args,
            callee_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        if self.templates.contains_key(name.as_str()) {
            return Ok(());
        }
        if let Some(record) = self.records.get(name) {
            let ExprKind::Call { close_loc, .. } = &expr.kind else {
                unreachable!()
            };
            if args.is_empty() {
                return Err(missing_fields(close_loc, record, record.fields));
            }
            return Err(positional_record(&args[0].location, record));
        }
        if let Some(variant) = self.records.variant(name) {
            return Err(super::super::sum_diagnostic::variant_as_value(
                callee_loc, variant,
            ));
        }
        if self.functions.contains_key(name.as_str()) {
            return Ok(());
        }
        if Self::env_has(env, name) {
            return Err(self.local_callee_error(name, callee_loc, env, tp, ctx));
        }
        Err(unknown_callee(callee_loc, name, ctx))
    }

    fn local_callee_error(
        &self,
        name: &str,
        callee_loc: &Location,
        env: &Env,
        tp: &str,
        ctx: Context,
    ) -> Diagnostic {
        let concrete_ht = Self::env_get(env, name)
            .filter(|t| !type_mentions_param(*t, tp))
            .and_then(|t| {
                resolve_type_pos(t, self.records, self.functions, Edition::M2, false).ok()
            })
            .filter(|ht| *ht != HType::Unit);
        match concrete_ht {
            Some(vht) => variable_called_as_function(callee_loc, name, vht, ctx),
            None => variable_called_as_function_symbolic(callee_loc, name, ctx),
        }
    }

    fn concrete_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        if expr_is_multi_branch(expr) {
            return None;
        }
        let ty = self.expr_type(expr, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        let ht = resolve_type_pos(ty, self.records, self.functions, Edition::M2, false).ok()?;
        if is_result_type(ht) || ht == HType::Unit {
            return None;
        }
        Some(ht)
    }

    pub(super) fn ast_type_mismatch(
        &self,
        loc: Location,
        expected: Type,
        found: Type,
    ) -> Option<Diagnostic> {
        if matches!(expected, Type::Result(..)) || matches!(found, Type::Result(..)) {
            return None;
        }
        if same_type(expected, found) {
            return None;
        }
        let eht =
            resolve_type_pos(expected, self.records, self.functions, Edition::M2, false).ok()?;
        let fht = resolve_type_pos(found, self.records, self.functions, Edition::M2, false).ok()?;
        if eht == fht {
            return None;
        }
        Some(type_mismatch(loc, eht, fht))
    }
}

fn expr_is_multi_branch(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } => true,
        ExprKind::Paren(inner) => expr_is_multi_branch(inner),
        ExprKind::Block(b) => b.tail.as_ref().is_none_or(expr_is_multi_branch),
        _ => false,
    }
}
