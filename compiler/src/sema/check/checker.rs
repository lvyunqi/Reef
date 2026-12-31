//! The per-function semantic checker.
//!
//! `Checker` walks one function body: scopes, bindings, statements, the
//! expected-type checks and expression inference. The diagnostics it
//! raises come from the sibling modules.

use super::*;

#[path = "case_match.rs"]
mod case_match;
#[path = "checker/exprs.rs"]
mod exprs;
#[path = "checker/let_init.rs"]
mod let_init;
#[path = "checker/plain_bridge.rs"]
pub(in crate::sema::check) mod plain_bridge;
#[path = "checker/stmts.rs"]
mod stmts;
pub(super) use case_match::case_qualifier_matches;
pub(in crate::sema) use case_match::plan_match_coverage;
pub(super) use case_match::{
    forwarding_tail_context, result_mode_for_context, untyped_forward_context,
};

// Test-only counters for the name-resolution walk: how many scope entries a
// body actually examines while resolving names, counted inside the lookup
// loop so a name found in the innermost scope costs one entry whatever the
// stack depth. A test reads them to confirm each reference is resolved once
// and that the cost does not grow quadratically with the number of bindings.
#[cfg(test)]
std::thread_local! {
    pub(crate) static SCOPE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_scope_visits() {
    SCOPE_VISITS.with(|visits| visits.set(0));
}

#[cfg(test)]
pub(crate) fn scope_visits() -> usize {
    SCOPE_VISITS.with(|visits| visits.get())
}

/// Counts the scope entries one name lookup visits.
#[cfg(test)]
fn note_scope_visits(scopes: usize) {
    SCOPE_VISITS.with(|visits| visits.set(visits.get() + scopes));
}

/// Production builds keep no count.
#[cfg(not(test))]
fn note_scope_visits(_scopes: usize) {}

impl Checker<'_> {
    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    /// The facts about the checked body, gathered in one walk and cached for
    /// the rest of this function's checking.
    pub(super) fn body_facts(&self) -> BodySummary {
        *self
            .body
            .get_or_init(|| body_summary(self.function_body, self.function_name))
    }

    fn allocate_slot(&mut self) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }

    /// Assigns the identity of the next binding declared in this function.
    /// Every declaration takes a new id, so a shadowing binding never
    /// reuses the id of the one it hides.
    fn allocate_binding(&mut self) -> hir::BindingId {
        let id = hir::BindingId(self.next_binding);
        self.next_binding += 1;
        id
    }

    /// Records one resolved use of `binding` at `location`.
    fn record_use(
        &mut self,
        binding: hir::BindingId,
        kind: hir::BindingUseKind,
        location: Location,
    ) {
        self.uses.push(hir::BindingUse {
            binding,
            kind,
            location,
        });
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for scope in self.scopes.iter().rev() {
            note_scope_visits(1);
            if let Some(binding) = scope.get(name) {
                return Some(*binding);
            }
        }
        None
    }

    /// A local name for a help that must not collide with any name the
    /// function uses or declares: `{name}_mut`, or the first numbered form
    /// that is free.
    fn fresh_local_name(&self, name: &str) -> String {
        let mut names = HashSet::new();
        collect_names(self.function_body, &mut names);
        names.extend(self.names.keys().cloned());
        for scope in &self.scopes {
            names.extend(scope.keys().cloned());
        }
        let base = format!("{name}_mut");
        if !names.contains(&base) {
            return base;
        }
        for number in 2u32.. {
            let candidate = format!("{base}{number}");
            if !names.contains(&candidate) {
                return candidate;
            }
        }
        unreachable!("a fresh local name always exists")
    }

    fn bind(&mut self, name: String, binding: Binding) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    /// Checks an expression in a position where a value is required, with no
    /// expectation about which type it has.
    fn value(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        self.value_in(expr, Context::Value)
    }

    /// Checks a value expression in `context` and restores the previous
    /// context afterwards.
    fn value_in(&mut self, expr: &ast::Expr, context: Context) -> Result<hir::Expr, Diagnostic> {
        let rmode = result_mode_for_context(context);
        self.infer_with_use(expr, context, rmode, expr.location)
    }
    /// Core expression entry: evaluates `expr` under `context` and `rmode`,
    /// and applies the `Result` must-use rule (`E1130`/`E1131`) once at the
    /// outermost result-producing position. Transparent forwarders
    /// (parentheses, value blocks, continuing `if`/`match` tails) propagate
    /// `rmode` and `outer_loc` down to their result-producing child without
    /// re-checking an intermediate wrapper.
    fn infer_with_use(
        &mut self,
        expr: &ast::Expr,
        context: Context,
        rmode: ResultUse,
        outer_loc: Location,
    ) -> Result<hir::Expr, Diagnostic> {
        let saved = (
            self.context,
            self.parenthesised,
            self.result_use,
            self.result_outer_loc,
        );
        self.context = context;
        self.parenthesised = false;
        self.result_use = rmode;
        self.result_outer_loc = outer_loc;

        let result = match &expr.kind {
            ExprKind::Print { kw_loc, args } => self
                .print_arguments(args)
                .and_then(|_| Err(print_where_value_in(*kw_loc, context, false))),
            _ => self.infer(expr),
        };
        self.context = saved.0;
        self.parenthesised = saved.1;
        self.result_use = saved.2;
        self.result_outer_loc = saved.3;

        match result {
            Ok(checked) => {
                // Value blocks, `if` and `match` check their own branch tails
                // with the same `rmode` and `outer_loc` before returning.
                if matches!(
                    expr.kind,
                    ExprKind::Block(_) | ExprKind::If { .. } | ExprKind::Match { .. }
                ) {
                    Ok(checked)
                } else {
                    check_result_exit(self.edition, checked.ty, rmode, outer_loc)?;
                    Ok(checked)
                }
            }
            Err(diagnostic) => Err(diagnostic),
        }
    }

    /// Checks an expression whose value is discarded: an expression statement,
    /// or the tail of a block whose value is dropped. `print` is valid here
    /// ([io.md](../../docs/spec/io.md) REQ-060), and any other expression is
    /// checked for its own errors; the M2 edition rejects a non-unit result
    /// (RFC 0007 REQ-002). A parenthesised group is transparent to this
    /// context, so a `print` written in a group keeps the same validity and a
    /// grouped value is reported at the outermost group.
    pub(super) fn discarded(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            let args = self.print_arguments(args)?;
            return Ok(hir::Expr {
                kind: hir::ExprKind::Print { args },
                ty: HType::Unit,
                location: *kw_loc,
            });
        }
        if let ExprKind::Paren(inner) = &expr.kind {
            // Discard the inner expression but report an implicit non-unit
            // discard at the outermost opening parenthesis.
            match self.discarded(inner) {
                Ok(mut checked) => {
                    checked.location = expr.location;
                    return Ok(checked);
                }
                Err(mut diagnostic) => {
                    if diagnostic.code == codes::E1112 || diagnostic.code == codes::E1131 {
                        diagnostic.location = expr.location;
                    }
                    return Err(diagnostic);
                }
            }
        }
        let checked =
            self.infer_with_use(expr, Context::Discarded, ResultUse::Discard, expr.location)?;
        if self.edition == Edition::M2 && checked.ty != HType::Unit {
            let return_hint = if self.symbolic_return_type {
                None
            } else {
                Some(self.return_type)
            };
            return Err(discarded_value_with_return_hint(
                expr.location,
                checked.ty,
                return_hint,
            ));
        }
        Ok(checked)
    }

    /// Checks an expression against an expected type. The expression's own
    /// subexpressions are checked first, then its result against `expected`.
    fn expected(&mut self, expr: &ast::Expr, expected: HType) -> Result<hir::Expr, Diagnostic> {
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            // Diagnostics ordering: an expression's own subexpressions are
            // checked before its result against the expected type.
            let args = self.print_arguments(args)?;
            if expected != HType::Unit {
                // A `print` passed as an argument of a parenthesised call is
                // not itself wrapped, so its help must not name the outer
                // parentheses.
                let wrapped = is_parenthesised(expr);
                return Err(print_where_value_in(
                    *kw_loc,
                    Context::Expected(expected),
                    wrapped,
                ));
            }
            return Ok(hir::Expr {
                kind: hir::ExprKind::Print { args },
                ty: HType::Unit,
                location: *kw_loc,
            });
        }
        // A parenthesised group is transparent to a unit tail: a group around
        // `print` is valid where a bare `print` is (REQ-014, REQ-060). Other
        // parenthesised expressions keep the ordinary type checking path.
        if expected == HType::Unit
            && is_parenthesised_print(expr)
            && let ExprKind::Paren(inner) = &expr.kind
        {
            let mut checked = self.expected(inner, expected)?;
            checked.location = expr.location;
            return Ok(checked);
        }
        let checked = self.infer_with_use(
            expr,
            Context::Expected(expected),
            ResultUse::Store,
            expr.location,
        )?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::Expected(expected),
                expr,
            ));
        }
        if self.is_main && expected == HType::Unit {
            return Err(type_mismatch_in_main(checked.location, found));
        }
        if expected == HType::Unit && self.body_facts().bare_return {
            return Err(type_mismatch_in_unit_tail_with_bare_return(
                checked.location,
                found,
            ));
        }
        Err(type_mismatch(checked.location, expected, found))
    }

    /// Checks an annotated `let` initializer against its annotation with
    /// the initializer context, so a help that moves a call or `print` to
    /// a statement also names the value that keeps the binding.
    fn expected_let_init(
        &mut self,
        name: &str,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<hir::Expr, Diagnostic> {
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            self.print_arguments(args)?;
            let wrapped = is_parenthesised(expr);
            return Err(print_where_value_in(
                *kw_loc,
                Context::ExpectedInit(expected),
                wrapped,
            ));
        }
        let checked = self.infer_with_use(
            expr,
            Context::ExpectedInit(expected),
            ResultUse::Store,
            expr.location,
        )?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::ExpectedInit(expected),
                expr,
            ));
        }
        if let Some(diagnostic) =
            self.let_init_use_mismatch(name, expr, expected, found, checked.location)
        {
            return Err(diagnostic);
        }
        Err(type_mismatch(checked.location, expected, found))
    }

    /// Checks the tail expression of a function body that can complete
    /// normally against the declared return type. On a mismatch the help
    /// must keep the function's required value.
    pub(super) fn expected_tail(
        &mut self,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<hir::Expr, Diagnostic> {
        // A unit-returning function (including `main`) keeps the ordinary
        // unit-tail rules: `print` may be the tail and a parenthesised group
        // is transparent. Only a non-unit return type needs the tail-aware
        // help that keeps the required value.
        if expected == HType::Unit {
            return self.expected(expr, expected);
        }
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            self.print_arguments(args)?;
            return Err(print_where_value_in(
                *kw_loc,
                Context::Tail(expected),
                false,
            ));
        }
        let rmode = if is_result_type(expected) {
            ResultUse::Forward
        } else {
            ResultUse::Discard
        };
        let checked = self.infer_with_use(expr, Context::Tail(expected), rmode, expr.location)?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::Tail(expected),
                expr,
            ));
        }
        if self.is_main && expected == HType::Unit {
            return Err(type_mismatch_in_main(checked.location, found));
        }
        if let Some(op) = outer_binary_operator(expr) {
            return Err(mismatch_in_operator_position(
                checked.location,
                expected,
                found,
                op,
                Context::Tail(expected),
            ));
        }
        let facts = self.body_facts();
        Err(type_mismatch_in_tail(
            checked.location,
            expected,
            found,
            facts.value_returns > 0,
            facts.recursive,
        ))
    }

    /// Checks the operand of `return expr;` against the declared return type.
    ///
    /// A `print` expression is `E1111` at the `print` keyword, and a unit
    /// expression is `E1105` at the start of the expression, in every
    /// function including one that returns unit: a return operand is never a
    /// unit-block tail (REQ-031).
    fn return_value(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        let rmode = if is_result_type(self.return_type) {
            ResultUse::Forward
        } else {
            ResultUse::Discard
        };
        let checked = self.infer_with_use(
            expr,
            Context::Return(self.return_type),
            rmode,
            expr.location,
        )?;
        if checked.ty == HType::Unit {
            // No expression of type unit can be a return operand: in a
            // function that returns unit, "call a function that returns a
            // value" would produce E1101, so the help names the statement
            // form and the bare `return;` instead (REQ-072).
            let wrapped = is_parenthesised(expr);
            if self.is_main || self.return_type == HType::Unit {
                return Err(unit_in_unit_return(checked.location, wrapped));
            }
            return Err(unit_return_where_value(
                checked.location,
                self.return_type,
                wrapped,
            ));
        }
        if checked.ty == self.return_type {
            return Ok(checked);
        }
        if self.is_main {
            return Err(type_mismatch_in_main_return(checked.location, checked.ty));
        }
        if self.return_type == HType::Unit {
            return Err(type_mismatch_in_unit_return(checked.location, checked.ty));
        }
        if let Some(op) = outer_binary_operator(expr) {
            return Err(mismatch_in_operator_position(
                checked.location,
                self.return_type,
                checked.ty,
                op,
                Context::Return(self.return_type),
            ));
        }
        Err(type_mismatch_in_return(
            checked.location,
            self.return_type,
            checked.ty,
            self.body_facts(),
        ))
    }

    fn print_arguments(&mut self, args: &[ast::Expr]) -> Result<Vec<hir::PrintArg>, Diagnostic> {
        let mut checked = Vec::with_capacity(args.len());
        for arg in args {
            if let ExprKind::Print {
                kw_loc,
                args: inner,
            } = &arg.kind
            {
                // Diagnostics ordering: a nested `print` is rejected for its
                // result type only after its own arguments are checked, so a
                // direct nested `print` and a parenthesised one report the
                // same first error.
                self.print_arguments(inner)?;
                return Err(print_where_value(*kw_loc));
            }
            if let ExprKind::Str(bytes) = &arg.kind {
                checked.push(hir::PrintArg::Str(bytes.clone()));
                continue;
            }
            // Under M2 grouping does not change validity (RFC 0007 REQ-011),
            // so a string literal wrapped in parentheses is still a direct
            // print argument; M1 keeps rejecting it with E1109.
            if self.edition == Edition::M2 {
                let mut inner = arg;
                while let ExprKind::Paren(next) = &inner.kind {
                    inner = next;
                }
                if let ExprKind::Str(bytes) = &inner.kind {
                    checked.push(hir::PrintArg::Str(bytes.clone()));
                    continue;
                }
            }
            if self.edition == Edition::M2
                && let Some(found) = self.probe_type(arg)
                && is_result_type(found)
            {
                return Err(result_discarded(&arg.location, found.name()));
            }
            let value = self.value_in(arg, Context::Value)?;
            if self.edition == Edition::M2 && is_result_type(value.ty) {
                return Err(result_discarded(&arg.location, value.ty.name()));
            }
            match value.ty {
                HType::Int | HType::Bool => checked.push(hir::PrintArg::Expr(value)),
                HType::Unit => {
                    return Err(unit_where_value_parenthesised(
                        value.location,
                        Context::Value,
                        arg,
                    ));
                }
                HType::Record(_) | HType::Variant(_) => {
                    return Err(print_argument_type(value.location, value.ty));
                }
            }
        }
        Ok(checked)
    }

    /// The type an expression will have when it checks, read from the
    /// syntax and the visible bindings without reporting anything. Used
    /// only to enrich the help of an earlier operand's error with the
    /// sibling's type.
    fn probe_type(&self, expr: &ast::Expr) -> Option<HType> {
        match &expr.kind {
            ExprKind::Paren(inner) => self.probe_type(inner),
            ExprKind::Print { .. } => Some(HType::Unit),
            ExprKind::Int(_) => Some(HType::Int),
            ExprKind::Bool(_) => Some(HType::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => {
                if let Some(binding) = self.lookup(name) {
                    binding.known_type()
                } else {
                    self.names
                        .get(name)
                        .and_then(|&index| self.probe_callable_return(index))
                }
            }
            ExprKind::Call { name, .. } => self
                .names
                .get(name)
                .and_then(|&index| self.probe_callable_return(index)),
            ExprKind::Unary { op, .. } => Some(HType::unary_result(*op)),
            ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
            ExprKind::If { .. } | ExprKind::Block(_) => None,
            ExprKind::Construct { name, .. } => self.records.get(name).map(HType::Record),
            ExprKind::Field { base, name, .. } => {
                let HType::Record(record) = self.probe_type(base)? else {
                    return None;
                };
                record
                    .fields
                    .iter()
                    .find(|field| field.name == name.as_str())
                    .map(|field| field.ty)
            }
            ExprKind::Case {
                qualifier, value, ..
            } => {
                let variant = match qualifier.as_deref() {
                    Some("Option") => {
                        let inner = match value {
                            Some(inner_expr) => self.probe_type(inner_expr)?,
                            None => match required_type(self.context)? {
                                HType::Variant(v) if v.builtin => v.case("Some")?.payload?,
                                _ => return None,
                            },
                        };
                        self.records.option(inner)
                    }
                    Some(name) => self.records.variant(name)?,
                    None => return None,
                };
                Some(HType::Variant(variant))
            }
            ExprKind::Propagate { operand, .. } => match self.probe_type(operand)? {
                HType::Variant(v) if v.is_result() => v.case("Ok").and_then(|c| c.payload),
                _ => None,
            },
            ExprKind::Match { .. } => None,
        }
    }

    /// Return type a callable name produces for `probe_type` without
    /// reporting anything: `None` when the return type mentions the
    /// template's `type_param` (never an `Int` placeholder). Ordinary
    /// functions and non-bridge checkers keep `function_return_type`.
    fn probe_callable_return(&self, index: usize) -> Option<HType> {
        let function = &self.program.functions[index];
        match self.type_param {
            Some(_) => function
                .return_type
                .and_then(|ty| type_hint(ty, self.records, self.type_param)),
            None => Some(function_return_type(function, self.records)),
        }
    }

    /// Appends the replacement for a sibling operand whose type the
    /// enclosing non-equality operator rejects. A help that fixes only the
    /// reported operand would leave that operator rejected, so the sibling
    /// is named too; a help that already names the other operand or both
    /// operands, or a sibling that is unit, is left unchanged.
    fn name_wrong_sibling(
        &self,
        diagnostic: &mut Diagnostic,
        wanted: HType,
        sibling: Option<HType>,
    ) {
        let Some(sibling) = sibling else {
            return;
        };
        if sibling == wanted || sibling == HType::Unit {
            return;
        }
        if diagnostic.sibling_operand {
            return;
        }
        let replacement = match wanted {
            HType::Int => "an `Int` expression",
            HType::Bool => "a `Bool` expression such as `0 < 1`",
            HType::Unit | HType::Record(_) | HType::Variant(_) => return,
        };
        diagnostic.push_help(&format!(
            "replace the other operand of the enclosing operator with {replacement}"
        ));
        diagnostic.sibling_operand = true;
    }

    /// Appends the enclosing position's edit to a diagnostic raised inside
    /// an expression whose own result has type `result`: once the inner
    /// error is fixed, the enclosing operator or comparison may still need
    /// its other operand repaired.
    fn with_enclosing_step(&self, mut diagnostic: Diagnostic, result: HType) -> Diagnostic {
        let inner_argument = matches!(
            diagnostic.code,
            codes::E1001
                | codes::E1002
                | codes::E1007
                | codes::E1008
                | codes::E1103
                | codes::E1104
                | codes::E1105
                | codes::E1109
                | codes::E1111
        );
        // A sibling clause from the enclosing comparison already names the
        // other operand or both operands, so remember that fact for later
        // help steps instead of reading the sentence.
        let mut names_sibling = false;
        let clause = match enclosing_operand_step(self.context, result) {
            Some(clause) => {
                names_sibling = clause.names_sibling;
                Some(clause.text)
            }
            None => enclosing_position_step(self.context, result),
        };
        let unit_position = matches!(
            self.context,
            Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
        );
        let clause = match clause {
            Some(clause) => Some(clause),
            None if inner_argument
                && matches!(result, HType::Unit)
                && !unit_position
                && !matches!(self.context, Context::Return(HType::Unit)) =>
            {
                enclosing_position_step(self.context, HType::Bool)
            }
            None => None,
        };
        if let Some(clause) = clause {
            diagnostic = diagnostic.append_help(&clause);
        }
        if names_sibling {
            diagnostic.sibling_operand = true;
        }
        diagnostic
    }
}
