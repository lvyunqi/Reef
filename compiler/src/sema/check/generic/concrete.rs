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
    function_return_type, variable_called_as_function, variable_called_as_function_symbolic,
};
use super::super::operator_diagnostic::bad_unary_operand;
use super::super::record_diagnostic::{
    duplicate_initializer, field_access_non_record, field_order, missing_fields, positional_record,
    unknown_field,
};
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

    pub(super) fn check_concrete_field(
        &self,
        base: &Expr,
        name: &str,
        name_loc: &Location,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(ht) = self.concrete_htype(base, env, return_ty, tp) else {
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

    pub(super) fn check_concrete_construct(
        &self,
        site: (&str, &[ast::FieldInit], &Location, Context),
        scope: (&Env, Option<Type>, &str),
    ) -> Result<(), Diagnostic> {
        let (name, fields, name_loc, ctx) = site;
        let (env, return_ty, tp) = scope;
        let Some(rt) = self.records.get(name) else {
            if !self.functions.contains_key(name)
                && !self.templates.contains_key(name)
                && Self::env_has(env, name)
            {
                return Err(self.local_callee_error(name, name_loc, env, tp, ctx));
            }
            if let Some(&idx) = self.functions.get(name) {
                let declared = &self.program.functions[idx];
                let samples: Vec<&str> = declared
                    .params
                    .iter()
                    .map(|param| {
                        super::super::sample_value(super::super::ast_type(param.ty, self.records))
                    })
                    .collect();
                let call = format!("{name}({})", samples.join(", "));
                let loc = fields.first().map_or(*name_loc, |f| f.name_loc);
                return Err(super::super::record_diagnostic::named_function(
                    &loc, name, &call,
                ));
            }
            return Err(unknown_callee(name_loc, name, Context::Value));
        };
        for (index, f) in fields.iter().enumerate() {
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
            let expected = rt.fields.get(index).unwrap_or(declared);
            if declared.name != expected.name {
                return Err(field_order(&f.name_loc, rt, expected.name, &f.name));
            }
            if let Some(vht) = self.concrete_htype(&f.value, env, return_ty, tp)
                && vht != declared.ty
            {
                return Err(type_mismatch(f.value.location, declared.ty, vht));
            }
        }
        if fields.len() < rt.fields.len() {
            return Err(missing_fields(name_loc, rt, &rt.fields[fields.len()..]));
        }
        Ok(())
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

    pub(super) fn check_plain_call_concrete(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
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
        if let Some(variant) = self.records.variant(name) {
            return Err(super::super::sum_diagnostic::variant_as_value(
                callee_loc, variant,
            ));
        }
        if let Some(record) = self.records.get(name) {
            let loc = args.first().map_or(*callee_loc, |a| a.location);
            if args.is_empty() {
                return Err(missing_fields(&loc, record, record.fields));
            }
            return Err(positional_record(&loc, record));
        }
        if let Some(&idx) = self.functions.get(name.as_str()) {
            let declared = &self.program.functions[idx];
            if declared.params.len() != args.len() {
                let callee_return = function_return_type(declared, self.records);
                return Err(wrong_argument_count(WrongArgumentCall {
                    location: callee_loc,
                    name,
                    expected: declared.params.len(),
                    found: args.len(),
                    context: ctx,
                    callee_return,
                    parenthesised: false,
                    edition: Edition::M2,
                }));
            }
            for (arg, param) in args.iter().zip(&declared.params) {
                let pctx = self.expected_pos_context(param.ty, tp, false);
                if let Some(d) = self.unit_in_value_pos(arg, pctx, env, return_ty, tp) {
                    return Err(d);
                }
                if let Some(vht) = self.concrete_htype(arg, env, return_ty, tp)
                    && let Ok(pht) =
                        resolve_type_pos(param.ty, self.records, self.functions, Edition::M2, false)
                    && pht != vht
                    && pht != HType::Unit
                    && !is_result_type(pht)
                {
                    return Err(type_mismatch(arg.location, pht, vht));
                }
            }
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
            .filter(|ht| *ht != HType::Unit && !is_result_type(*ht));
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
