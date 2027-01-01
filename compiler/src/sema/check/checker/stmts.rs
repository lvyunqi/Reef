//! Statement, condition and discarded-block checks for the semantic checker.
//!
//! Split out of `checker.rs` (pure code movement, no behaviour change).

use super::super::diagnostic::{
    type_mismatch, type_mismatch_in_main, type_mismatch_in_unit_return, unit_in_unit_return,
    unit_return_where_value, unit_where_value_parenthesised,
};
use super::super::operator_diagnostic::{
    mismatch_in_operator_position, type_mismatch_in_return, type_mismatch_in_tail,
    type_mismatch_in_unit_tail_with_bare_return,
};
use super::*;
impl Checker<'_> {
    pub(in crate::sema::check) fn statement(
        &mut self,
        statement: &Stmt,
    ) -> Result<hir::Stmt, Diagnostic> {
        match statement {
            Stmt::Let {
                name,
                name_loc,
                mutable,
                ty,
                init,
                ..
            } => self.let_statement(name, name_loc, *mutable, *ty, init),
            Stmt::Assign {
                name,
                name_loc,
                value,
            } => self.assign_statement(name, name_loc, value),
            Stmt::If {
                branches,
                else_block,
            } => self.if_statement(branches, else_block.as_ref()),
            Stmt::While { cond, body } => self.while_statement(cond, body),
            Stmt::Loop { body } => {
                self.loop_depth += 1;
                let body = self.discard_block(body)?;
                self.loop_depth -= 1;
                Ok(hir::Stmt::Loop { body })
            }
            Stmt::Return { kw_loc, value } => self.return_statement(kw_loc, value.as_ref()),
            Stmt::Break { kw_loc } => {
                check_loop_control(kw_loc, "break", self.loop_depth > 0)?;
                Ok(hir::Stmt::Break)
            }
            Stmt::Continue { kw_loc } => {
                check_loop_control(kw_loc, "continue", self.loop_depth > 0)?;
                Ok(hir::Stmt::Continue)
            }
            Stmt::Discard { expr, .. } => Ok(hir::Stmt::Discard(self.discard_expression(expr)?)),
            Stmt::Expr { expr } => Ok(hir::Stmt::Expr(self.discarded(expr)?)),
            Stmt::Block(block) => Ok(hir::Stmt::Block(self.discard_block(block)?)),
        }
    }
    /// Checks a `let` statement: the annotated initializer runs through
    /// `expected_let_init`, the unannotated one through `value_in` with the
    /// `Init` context, and the binding is recorded after the initializer.
    pub(super) fn let_statement(
        &mut self,
        name: &str,
        name_loc: &Location,
        mutable: bool,
        ty: Option<Type>,
        init: &ast::Expr,
    ) -> Result<hir::Stmt, Diagnostic> {
        // The M2 edition rejects a `let` whose name is already bound in this
        // block and any `let` that shadows a parameter (RFC 0007 REQ-005).
        // A local in an enclosing block may still be hidden by an inner
        // block's local; M1 keeps allowing both.
        if self.edition == Edition::M2 {
            let duplicate_in_block = self
                .scopes
                .last()
                .is_some_and(|scope| scope.contains_key(name));
            let nearest_is_parameter = self.lookup(name).is_some_and(|b| b.parameter);
            check_let_shadowing_m2(duplicate_in_block, nearest_is_parameter, name_loc, name)?;
        }
        // The declaration is recorded at its name token, before the
        // initializer is checked, so the use list is in source order. The
        // binding itself is not in scope until after the initializer runs
        // (REQ-023), so the initializer still resolves to any outer binding.
        let slot = self.allocate_slot();
        let id = self.allocate_binding();
        self.record_use(id, hir::BindingUseKind::Declare, *name_loc);
        let (init, binding_type) = match ty {
            Some(annotation) => {
                let annotation = resolve_type(annotation, self.records, self.names, self.edition)?;
                // `expected_let_init` keeps the annotated context
                // through the unit, print and undefined-name helpers,
                // so their help names the binding's value.
                let init = self.expected_let_init(name, init, annotation)?;
                (init, annotation)
            }
            None => {
                let checked = self.value_in(init, Context::Init)?;
                if checked.ty == HType::Unit {
                    return Err(unit_where_value_for_init(checked.location, init));
                }
                let ty = checked.ty;
                (checked, ty)
            }
        };
        self.bind(
            name.to_string(),
            Binding {
                ty: binding_type,
                slot,
                id,
                mutable,
                parameter: false,
                placeholder_ty: false,
            },
        );
        Ok(hir::Stmt::Let {
            slot,
            mutable,
            init,
        })
    }
    /// Checks an assignment statement: the target must be a mutable binding
    /// and the value must have its type.
    pub(super) fn assign_statement(
        &mut self,
        name: &str,
        name_loc: &Location,
        value: &ast::Expr,
    ) -> Result<hir::Stmt, Diagnostic> {
        let Some(binding) = self.lookup(name) else {
            let is_fn = self.names.contains_key(name) || self.templates.contains_key(name);
            return Err(assign_non_binding_target_error(
                self.records,
                is_fn,
                name_loc,
                name,
            ));
        };
        if !binding.mutable {
            return Err(immutable_assignment_error(
                name_loc,
                name,
                binding.parameter,
                self.edition,
                || self.fresh_local_name(name),
            ));
        }
        // The target name is written before its right-hand side is read.
        self.record_use(binding.id, hir::BindingUseKind::Write, *name_loc);
        let value = self.expected(value, binding.ty)?;
        Ok(hir::Stmt::Assign {
            slot: binding.slot,
            value,
        })
    }
    /// Checks an `if` statement: every condition is `Bool` and every branch
    /// body is discarded.
    pub(super) fn if_statement(
        &mut self,
        branches: &[(ast::Expr, ast::Block)],
        else_block: Option<&ast::Block>,
    ) -> Result<hir::Stmt, Diagnostic> {
        let mut checked = Vec::with_capacity(branches.len());
        for (cond, body) in branches {
            let cond = self.condition(cond, "if")?;
            let body = self.discard_block(body)?;
            checked.push((cond, body));
        }
        let else_block = match else_block {
            Some(block) => Some(self.discard_block(block)?),
            None => None,
        };
        Ok(hir::Stmt::If {
            branches: checked,
            else_block,
        })
    }
    /// Checks a `while` statement: the condition is `Bool` and the body is
    /// discarded with one more loop in scope.
    pub(super) fn while_statement(
        &mut self,
        cond: &ast::Expr,
        body: &ast::Block,
    ) -> Result<hir::Stmt, Diagnostic> {
        let cond = self.condition(cond, "while")?;
        self.loop_depth += 1;
        let body = self.discard_block(body)?;
        self.loop_depth -= 1;
        Ok(hir::Stmt::While { cond, body })
    }
    /// Checks a `return` statement: a value is checked against the function's
    /// return type, and a bare `return` is valid only in a unit function.
    pub(super) fn return_statement(
        &mut self,
        kw_loc: &Location,
        value: Option<&ast::Expr>,
    ) -> Result<hir::Stmt, Diagnostic> {
        match value {
            Some(value) => {
                let value = self.return_value(value)?;
                Ok(hir::Stmt::Return { value: Some(value) })
            }
            None => {
                if self.return_type != HType::Unit {
                    return Err(bare_return_in_value_function(
                        kw_loc,
                        self.return_type,
                        self.body_facts(),
                    ));
                }
                Ok(hir::Stmt::Return { value: None })
            }
        }
    }
    /// Checks the expression of an M2 `discard` statement (RFC 0007
    /// REQ-002): the expression is a value position, so its own errors come
    /// first. A `print` inside the outer parentheses writes a line and
    /// produces nothing, so it is E1111 with the statement step; any other
    /// expression that produces unit is E1105 because there is no value to
    /// consume.
    pub(super) fn discard_expression(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if let ExprKind::Print { kw_loc, args } = &inner.kind {
            // Check the `print` arguments before rejecting its result type,
            // matching the value-position ordering of `print`.
            self.print_arguments(args)?;
            return Err(discarded_print_value(*kw_loc, is_parenthesised(expr)));
        }
        let checked =
            self.infer_with_use(expr, Context::Value, ResultUse::Discard, expr.location)?;
        check_discard_unit_htype(checked.location, Some(checked.ty), expr)?;
        Ok(checked)
    }
    /// Checks a block whose value is discarded.
    pub(super) fn discard_block(&mut self, block: &ast::Block) -> Result<hir::Block, Diagnostic> {
        self.push_scope();
        let mut statements = Vec::with_capacity(block.statements.len());
        for statement in &block.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match &block.tail {
            Some(tail) => Some(self.discarded(tail)?),
            None => None,
        };
        self.pop_scope();
        Ok(hir::Block { statements, tail })
    }
    /// Checks a condition, which must have type `Bool`.
    pub(super) fn condition(
        &mut self,
        expr: &ast::Expr,
        keyword: &str,
    ) -> Result<hir::Expr, Diagnostic> {
        let mut inner = expr;
        let mut wrapped = false;
        while let ExprKind::Paren(next) = &inner.kind {
            wrapped = true;
            inner = next;
        }
        if let ExprKind::Print { kw_loc, args } = &inner.kind {
            // Check the arguments before rejecting the result type. A
            // condition needs a Bool, so the help names the statement plus a
            // Bool condition (print(1); if true { }) instead of leaving an
            // empty condition behind. A parenthesised print in
            // a condition is rejected the same way, naming the parentheses.
            if let Err(diagnostic) = self.print_arguments(args) {
                return Err(super::super::diagnostic::print_condition_arg_error(
                    diagnostic, wrapped,
                ));
            }
            return Err(print_where_value_in(*kw_loc, Context::Condition, wrapped));
        }
        let checked =
            self.infer_with_use(expr, Context::Condition, ResultUse::Store, expr.location)?;
        check_condition_htype(checked.location, keyword, checked.ty)?;
        Ok(checked)
    }
}

/// Shared non-binding assignment target rule, used verbatim by
/// `Checker::assign_statement` and template precheck when the target name does
/// not resolve to a visible local binding: a record name reports `E1121`
/// (`record_as_value`), a variant name reports `E1018` (`variant_as_value`),
/// a declared function or generic template name reports `E1008`
/// (`function_as_assignment_target`), and anything else reports `E1001`
/// (`undefined_assignment_target`). Callers still resolve the target before
/// checking RHS mutability/value so target errors keep precedence.
pub(in crate::sema::check) fn assign_non_binding_target_error(
    records: &RecordTable,
    is_function_or_template: bool,
    name_loc: &Location,
    name: &str,
) -> Diagnostic {
    if let Some(record) = records.get(name) {
        return record_as_value(name_loc, record);
    }
    if let Some(variant) = records.variant(name) {
        return variant_as_value(name_loc, variant);
    }
    if is_function_or_template {
        return function_as_assignment_target(name_loc, name);
    }
    undefined_assignment_target(name_loc, name)
}

/// Shared M2 `let` shadowing rule (RFC 0007 REQ-005, `E1009`), used verbatim
/// by `Checker::let_statement` and template precheck so both agree on which
/// binding a `let` would hide: only the innermost visible binding matters,
/// so a non-parameter binding (such as a `match` payload binding) hiding a
/// parameter already shields that parameter from a further inner `let`.
pub(in crate::sema::check) fn check_let_shadowing_m2(
    duplicate_in_block: bool,
    nearest_is_parameter: bool,
    name_loc: &Location,
    name: &str,
) -> Result<(), Diagnostic> {
    if duplicate_in_block {
        return Err(duplicate_binding(name_loc, name));
    }
    if nearest_is_parameter {
        return Err(shadowed_parameter(name_loc, name));
    }
    Ok(())
}

/// Picks a fresh mutable local name for `E1106` parameter-assignment help
/// (`{name}_mut`, or `{name}_mut2`, ...) avoiding every name in `taken`.
/// Shared by `Checker::fresh_local_name` and template precheck's parameter
/// assignment check so both suggest the same collision-free name from the
/// same set of used names.
pub(in crate::sema::check) fn fresh_local_name_for(taken: &HashSet<String>, name: &str) -> String {
    let base = format!("{name}_mut");
    if !taken.contains(&base) {
        return base;
    }
    for number in 2u32.. {
        let candidate = format!("{base}{number}");
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!("a fresh local name always exists")
}

/// Shared `E1106` diagnostic for assigning to an immutable binding, used
/// verbatim by `Checker::assign_statement` and template precheck: under M2 an
/// immutable parameter names a collision-free fresh local (`fresh_local` is
/// evaluated lazily and only when needed), while M1 or a plain non-`mut` local
/// uses `assign_to_immutable`.
pub(in crate::sema::check) fn immutable_assignment_error(
    location: &Location,
    name: &str,
    parameter: bool,
    edition: Edition,
    fresh_local: impl FnOnce() -> String,
) -> Diagnostic {
    if parameter && edition == Edition::M2 {
        return assign_to_parameter_with_local(location, name, &fresh_local());
    }
    assign_to_immutable(location, name, parameter)
}

/// Shared `return expr;` type-mismatch rule for non-`main` functions and
/// template precheck (`E1101`): a unit expected return type rejects any value
/// (`type_mismatch_in_unit_return`), a binary expression in return position
/// names the operator-position mismatch (`mismatch_in_operator_position`),
/// and any other mismatch uses `type_mismatch_in_return` with the enclosing
/// body's return facts. Unit-valued operands (`E1105`) and `main` returns are
/// handled by each caller before this rule.
pub(in crate::sema::check) fn return_operand_mismatch(
    location: Location,
    want: HType,
    found: HType,
    outer_op: Option<BinOp>,
    facts: BodySummary,
) -> Diagnostic {
    if want == HType::Unit {
        return type_mismatch_in_unit_return(location, found);
    }
    if let Some(op) = outer_op {
        return mismatch_in_operator_position(location, want, found, op, Context::Return(want));
    }
    type_mismatch_in_return(location, want, found, facts)
}

/// Shared `Unit`-expectation type-mismatch choice (`is_main` first, then a
/// body containing `return;`, then plain `type_mismatch`) for a non-`Unit`
/// value operand. Used verbatim by `Checker::expected` and template precheck
/// `tail_mismatch_help`. Unit operands (`E1105`), parenthesised `print`
/// transparency and `main` tail unit handling stay in each caller.
pub(in crate::sema::check) fn unit_value_mismatch(
    location: Location,
    want: HType,
    found: HType,
    is_main: bool,
    bare_return: bool,
) -> Diagnostic {
    if is_main {
        return type_mismatch_in_main(location, found);
    }
    if bare_return {
        return type_mismatch_in_unit_tail_with_bare_return(location, found);
    }
    type_mismatch(location, want, found)
}

/// Shared non-`Unit` function-tail type-mismatch choice (`mismatch_in_operator_position`
/// for a binary tail operand, otherwise `type_mismatch_in_tail` with body return
/// facts). Used verbatim by `Checker::expected_tail` and template precheck
/// `tail_mismatch_help`. Non-tail `expected` mismatches and unit operands
/// (`E1105`) stay with their callers.
pub(in crate::sema::check) fn tail_value_mismatch(
    location: Location,
    want: HType,
    found: HType,
    outer_op: Option<BinOp>,
    facts: BodySummary,
) -> Diagnostic {
    if let Some(op) = outer_op {
        return mismatch_in_operator_position(location, want, found, op, Context::Tail(want));
    }
    type_mismatch_in_tail(
        location,
        want,
        found,
        facts.value_returns > 0,
        facts.recursive,
    )
}

/// Shared `expected` value-mismatch rule for concrete `expected != found`
/// mismatches: a `Unit` operand reports `unit_where_value_parenthesised`
/// (`E1105`) first, then a caller-supplied site-specific mismatch (for example
/// `let` binding-use help or `Unit`-expectation `unit_value_mismatch`) when
/// present, and otherwise `type_mismatch` (`E1101`). Callers check
/// `found == expected` before calling and pass `context` matching their
/// position (`Context::Expected`, `Context::ExpectedInit`, etc.).
pub(in crate::sema::check) fn expected_value_mismatch(
    location: Location,
    expected: HType,
    found: HType,
    context: Context,
    expr: &ast::Expr,
    site_mismatch: impl FnOnce() -> Option<Diagnostic>,
) -> Diagnostic {
    if found == HType::Unit {
        return unit_where_value_parenthesised(location, context, expr);
    }
    if let Some(d) = site_mismatch() {
        return d;
    }
    type_mismatch(location, expected, found)
}

/// Shared non-binding variable reference rule for `name` that did not
/// resolve to a visible local binding or a declared function/template:
/// a record name reports `E1121` (`record_as_value`), a variant name reports
/// `E1018` (`variant_as_value`), and anything else reports `E1001`
/// (`undefined_variable` with `ctx`). Used verbatim by
/// `Checker::infer_variable` and template precheck `check_var_reference_bound`
/// after both callers finish their local and callable lookups.
pub(in crate::sema::check) fn non_local_variable_error(
    records: &RecordTable,
    name_loc: &Location,
    name: &str,
    ctx: Context,
) -> Diagnostic {
    if let Some(record) = records.get(name) {
        return record_as_value(name_loc, record);
    }
    if let Some(variant) = records.variant(name) {
        return variant_as_value(name_loc, variant);
    }
    undefined_variable(name_loc, name, ctx)
}

/// Shared concrete unary operand type rule (`bad_unary_operand`):
/// when `found != HType::unary_operand(op)`, reports `bad_unary_operand` at
/// `op_loc` with `ctx`, `is_parenthesised(operand)` and `operand.span` so the
/// repair action replaces the exact operand range. Callers still check the
/// operand expression itself first in `unary_operand_context`.
/// Shared non-`Bool` condition rule (`E1102` via `non_bool_condition`), used
/// verbatim by `Checker::condition` and template precheck
/// `check_concrete_cond_type` after the condition expression's own errors
/// have been checked and a concrete type is known.
pub(in crate::sema::check) fn check_condition_htype(
    location: Location,
    keyword: &str,
    found: HType,
) -> Result<(), Diagnostic> {
    if found != HType::Bool {
        return Err(non_bool_condition(location, keyword, found));
    }
    Ok(())
}

/// Shared loop-control rule (`E1110` via `loop_control_outside_loop`), used
/// verbatim by `Checker::statement` (`break`/`continue`) and template precheck
/// `check_body_stmt` when `in_loop` (`self.loop_depth > 0` in `Checker`,
/// `loop_depth > 0` in precheck) is false.
pub(in crate::sema::check) fn check_loop_control(
    kw_loc: &Location,
    keyword: &str,
    in_loop: bool,
) -> Result<(), Diagnostic> {
    if !in_loop {
        return Err(loop_control_outside_loop(kw_loc, keyword));
    }
    Ok(())
}

/// Shared `discard expr;` unit-operand rule (`E1105` via `discarded_unit_value`),
/// used verbatim by `Checker::discard_expression` and template precheck
/// `check_discard_stmt`. Callers check the expression's own errors (and the
/// `print` `E1111` case) first; `found` is `None` when precheck cannot determine
/// a concrete type for the discarded expression.
pub(in crate::sema::check) fn check_discard_unit_htype(
    location: Location,
    found: Option<HType>,
    expr: &ast::Expr,
) -> Result<(), Diagnostic> {
    if found == Some(HType::Unit) {
        return Err(discarded_unit_value(location, is_parenthesised(expr)));
    }
    Ok(())
}

/// Shared `return expr;` unit-operand error (`E1105`), used verbatim by
/// `Checker::return_value` (with `is_main = self.is_main`) and template precheck
/// `check_return_concrete_value` (where `is_main` is `false`). A unit operand
/// in a unit-returning function or `main` reports `unit_in_unit_return`;
/// otherwise it reports `unit_return_where_value` naming `want`.
pub(in crate::sema::check) fn unit_return_operand_error(
    location: Location,
    want: HType,
    expr: &ast::Expr,
    is_main: bool,
) -> Diagnostic {
    let wrapped = is_parenthesised(expr);
    if is_main || want == HType::Unit {
        return unit_in_unit_return(location, wrapped);
    }
    unit_return_where_value(location, want, wrapped)
}

pub(in crate::sema::check) fn check_unary_operand_htype(
    op_loc: Location,
    op: UnOp,
    operand: &ast::Expr,
    found: HType,
    ctx: Context,
) -> Result<(), Diagnostic> {
    if found != HType::unary_operand(op) {
        return Err(bad_unary_operand(
            op_loc,
            op,
            found,
            ctx,
            is_parenthesised(operand),
            operand.span,
        ));
    }
    Ok(())
}
