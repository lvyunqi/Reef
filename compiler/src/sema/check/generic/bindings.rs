//! Binding, mutability and case-constructor rules for templates.
//!
//! Mirrors the ordinary checker's `let`, assignment and `case` rules so
//! uncalled `Copy`-bounded templates reject `E1001`, `E1008`, `E1009`,
//! `E1017`–`E1019`, `E1121` and `E1106` with the same codes.

use super::super::declaration_diagnostic::{duplicate_binding, shadowed_parameter};
use super::super::diagnostic::{assign_to_immutable, assign_to_parameter_with_local};
use super::super::name_diagnostic::{
    function_as_assignment_target, function_used_as_symbolic_return, function_used_as_value,
    undefined_assignment_target, undefined_variable,
};
use super::super::record_diagnostic::record_as_value;
use super::super::sum_diagnostic::{
    case_path_error, case_payload_shape, unknown_case, variant_as_value,
};
use super::*;

impl<'a> Specializer<'a> {
    pub(super) fn check_binding_shadowing(
        &self,
        env: &Env,
        name: &str,
        name_loc: Location,
    ) -> Result<(), Diagnostic> {
        if env.last().is_some_and(|s| s.contains_key(name)) {
            return Err(duplicate_binding(&name_loc, name));
        }
        // M2 forbids shadowing a parameter in any nested block scope.
        if env.contains_outer_parameter(name) {
            return Err(shadowed_parameter(&name_loc, name));
        }
        Ok(())
    }

    pub(super) fn check_immutable_assign(
        &self,
        name: &str,
        name_loc: Location,
        parameter: bool,
        fresh_local: &str,
    ) -> Result<(), Diagnostic> {
        if parameter {
            return Err(assign_to_parameter_with_local(&name_loc, name, fresh_local));
        }
        Err(assign_to_immutable(&name_loc, name, false))
    }

    pub(super) fn check_assign_non_binding_target(
        &self,
        name: &str,
        name_loc: &Location,
    ) -> Result<(), Diagnostic> {
        if let Some(record) = self.records.get(name) {
            return Err(record_as_value(name_loc, record));
        }
        if let Some(variant) = self.records.variant(name) {
            return Err(variant_as_value(name_loc, variant));
        }
        if self.functions.contains_key(name) || self.templates.contains_key(name) {
            return Err(function_as_assignment_target(name_loc, name));
        }
        Err(undefined_assignment_target(name_loc, name))
    }

    pub(super) fn check_var_reference_bound(
        &self,
        name: &str,
        name_loc: &Location,
        env: &Env,
        site: (Context, bool),
    ) -> Result<(), Diagnostic> {
        let (ctx, parenthesised) = site;
        if Self::env_has(env, name) {
            return Ok(());
        }
        if let Some(&idx) = self
            .functions
            .get(name)
            .or_else(|| self.templates.get(name))
        {
            let f = &self.program.functions[idx];
            let tname = f.type_param.as_ref().map(|p| p.name.as_str()).unwrap_or("");
            if let Some(rt) = f.return_type
                && type_mentions_param(rt, tname)
            {
                return Err(function_used_as_symbolic_return(
                    name_loc,
                    name,
                    ctx,
                    parenthesised,
                ));
            }
            let rt = match f.return_type {
                None => HType::Unit,
                Some(t) => resolve_type_pos(t, self.records, self.functions, Edition::M2, true)?,
            };
            return Err(function_used_as_value(name_loc, name, rt, ctx));
        }
        if let Some(record) = self.records.get(name) {
            return Err(record_as_value(name_loc, record));
        }
        if let Some(variant) = self.records.variant(name) {
            return Err(variant_as_value(name_loc, variant));
        }
        Err(undefined_variable(name_loc, name, ctx))
    }

    /// Checks qualifier/case names and payload presence shape (E1128, E1019,
    /// E1017) that do not depend on the type parameter substitution.
    /// Payload element types mentioning `T` are left to `check_case_bound`.
    pub(super) fn check_concrete_case_bound(&self, expr: &Expr) -> Result<(), Diagnostic> {
        let ExprKind::Case {
            qualifier,
            qualifier_loc,
            case,
            case_loc,
            value,
            parenthesised,
            open_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        let case = case.as_str();
        let value = value.as_deref();
        let parenthesised = *parenthesised;
        let open_loc = *open_loc;
        let case_loc = *case_loc;
        let qualifier_loc = *qualifier_loc;
        let Some(q) = qualifier.as_deref() else {
            return Ok(());
        };
        if q == "Option" {
            if case != "None" && case != "Some" {
                return Err(unknown_case(&case_loc, "Option", case, true));
            }
            // Option::None/Some payload types depend on T or context; only
            // check surplus payload on None when value is concrete and simple.
            return Ok(());
        }
        if q == "Result" {
            if case != "Ok" && case != "Err" {
                return Err(unknown_case(&case_loc, "Result", case, true));
            }
            return Ok(());
        }
        let Some(variant) = self.records.variant(q) else {
            return Err(case_path_error(&qualifier_loc, q));
        };
        let Some(decl) = variant.case(case) else {
            return Err(unknown_case(&case_loc, variant.name, case, true));
        };
        let loc = open_loc.unwrap_or(value.map_or(expr.location, |v| v.location));
        match (decl.payload, value) {
            (None, Some(_)) => {
                return Err(case_payload_shape(&loc, variant, decl, true));
            }
            (None, None) if parenthesised => {
                return Err(case_payload_shape(&loc, variant, decl, true));
            }
            (Some(_), None) => {
                return Err(case_payload_shape(&loc, variant, decl, false));
            }
            _ => {}
        }
        Ok(())
    }
}
