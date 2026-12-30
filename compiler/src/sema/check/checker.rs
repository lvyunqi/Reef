//! The per-function semantic checker.
//!
//! `Checker` walks one function body: scopes, bindings, statements, the
//! expected-type checks and expression inference. The diagnostics it
//! raises come from the sibling modules.

use super::*;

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

    pub(super) fn statement(&mut self, statement: &Stmt) -> Result<hir::Stmt, Diagnostic> {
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
                if self.loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "break"));
                }
                Ok(hir::Stmt::Break)
            }
            Stmt::Continue { kw_loc } => {
                if self.loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "continue"));
                }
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
    fn let_statement(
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
            if self
                .scopes
                .last()
                .is_some_and(|scope| scope.contains_key(name))
            {
                return Err(duplicate_binding(name_loc, name));
            }
            if self.lookup(name).is_some_and(|binding| binding.parameter) {
                return Err(shadowed_parameter(name_loc, name));
            }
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
    fn assign_statement(
        &mut self,
        name: &str,
        name_loc: &Location,
        value: &ast::Expr,
    ) -> Result<hir::Stmt, Diagnostic> {
        let Some(binding) = self.lookup(name) else {
            if let Some(record) = self.records.get(name) {
                return Err(record_as_value(name_loc, record));
            }
            if let Some(variant) = self.records.variant(name) {
                return Err(variant_as_value(name_loc, variant));
            }
            return Err(if self.names.contains_key(name) {
                function_as_assignment_target(name_loc, name)
            } else {
                undefined_assignment_target(name_loc, name)
            });
        };
        if !binding.mutable {
            if binding.parameter && self.edition == Edition::M2 {
                // Under M2 a `let` may not shadow the parameter, so an
                // independent mutable local with a fresh name is named.
                let local = self.fresh_local_name(name);
                return Err(assign_to_parameter_with_local(name_loc, name, &local));
            }
            return Err(assign_to_immutable(name_loc, name, binding.parameter));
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
    fn if_statement(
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
    fn while_statement(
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
    fn return_statement(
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
    fn discard_expression(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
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
        if checked.ty == HType::Unit {
            return Err(discarded_unit_value(
                checked.location,
                is_parenthesised(expr),
            ));
        }
        Ok(checked)
    }

    /// Checks a block whose value is discarded.
    fn discard_block(&mut self, block: &ast::Block) -> Result<hir::Block, Diagnostic> {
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
    fn condition(&mut self, expr: &ast::Expr, keyword: &str) -> Result<hir::Expr, Diagnostic> {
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
                let move_first = if wrapped {
                    "remove the parentheses around the `print` and move the `print(...);` to a statement first"
                } else {
                    "move the `print(...);` to a statement first"
                };
                return Err(diagnostic.append_then_help(&format!(
                    "{move_first} and write a `Bool` condition such as `0 < 1`"
                )));
            }
            return Err(print_where_value_in(*kw_loc, Context::Condition, wrapped));
        }
        let checked =
            self.infer_with_use(expr, Context::Condition, ResultUse::Store, expr.location)?;
        if checked.ty != HType::Bool {
            return Err(non_bool_condition(checked.location, keyword, checked.ty));
        }
        Ok(checked)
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

    /// Checks `expr` by inference in `context` and restores the previous
    /// context afterwards.
    fn infer_in(&mut self, expr: &ast::Expr, context: Context) -> Result<hir::Expr, Diagnostic> {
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
        self.result_use = rmode;
        self.result_outer_loc = outer_loc;

        if let ExprKind::Paren(inner) = &expr.kind {
            self.parenthesised = true;
            let result = self.infer_with_use(inner, context, rmode, outer_loc);
            self.context = saved.0;
            self.parenthesised = saved.1;
            self.result_use = saved.2;
            self.result_outer_loc = saved.3;
            return result.map(|mut checked| {
                checked.location = expr.location;
                checked
            });
        }

        self.parenthesised = false;
        let result = match &expr.kind {
            ExprKind::Print { kw_loc, args } => {
                let parenthesised = self.parenthesised;
                self.print_arguments(args)
                    .and_then(|_| Err(print_where_value_in(*kw_loc, context, parenthesised)))
            }
            _ => self.infer(expr),
        };
        self.context = saved.0;
        self.parenthesised = saved.1;
        self.result_use = saved.2;
        self.result_outer_loc = saved.3;

        match result {
            Ok(checked) => {
                // Blocks, `if` and `match` enforce on their own branch tails
                // (already validated before returning) with their `rmode`.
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
            return Err(discarded_value(expr.location, checked.ty, self.return_type));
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

    /// The diagnostic for an annotated `let` initializer whose value type
    /// differs from the annotation, when the binding's uses fix the type the
    /// initializer must produce: `None` when no use or assignment forces a
    /// type.
    fn let_init_use_mismatch(
        &self,
        name: &str,
        expr: &ast::Expr,
        expected: HType,
        found: HType,
        location: Location,
    ) -> Option<Diagnostic> {
        let scope = VisibleScope::from_bindings(self.scopes.iter().flat_map(|scope| {
            scope
                .iter()
                .map(|(name, binding)| (name.clone(), Some(binding.ty)))
        }));
        let uses = name_use_in(
            self.function_body,
            name,
            expr,
            self.return_type,
            true,
            &scope,
            UseLookup {
                functions: self.names,
                program: self.program,
                records: self.records,
            },
        );
        Self::let_init_value_use(expected, found, location, &uses)
    }

    /// The diagnostic for a value-typed initializer whose type differs from
    /// the annotation, when the binding's uses fix the type the binding must
    /// have: `None` when none forces a type.
    fn let_init_value_use(
        expected: HType,
        found: HType,
        location: Location,
        uses: &NameUses,
    ) -> Option<Diagnostic> {
        let help = Self::let_init_mismatch_help(expected, found, uses)?;
        Some(Diagnostic::new(
            codes::E1101,
            location,
            format!(
                "type mismatch: expected `{}`, found `{}`",
                expected.name(),
                found.name()
            ),
            format!(
                "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
                found.name(),
                expected.name()
            ),
            help,
        ))
    }

    /// The help for a value-typed initializer whose type differs from the
    /// annotation, chosen from the binding's reads and writes: `None` when no
    /// use or assignment forces a type.
    fn let_init_mismatch_help(expected: HType, found: HType, uses: &NameUses) -> Option<String> {
        if !matches!(found, HType::Int | HType::Bool) {
            return None;
        }
        // A read forces the binding's type; an assignment's value can be
        // changed too, so a conflicting assignment is named beside the
        // binding edit instead of making the help fail again.
        let reads_bool = uses.bool_read;
        let reads_int = uses.int_read;
        let writes_bool = uses.bool_write;
        let writes_int = uses.int_write;
        let needs_bool = reads_bool || writes_bool;
        let needs_int = reads_int || writes_int;
        let has_reads = reads_bool || reads_int;
        let reason = |ty: HType| -> String {
            if has_reads {
                format!("the binding is used where {} is required", type_article(ty))
            } else {
                format!(
                    "the binding is assigned where {} is required",
                    type_article(ty)
                )
            }
        };
        match (needs_bool, needs_int) {
            (false, false) => None,
            (true, true) => {
                if reads_bool && reads_int {
                    return Some(
                        "change the binding and its uses to one type: the binding is used where both `Int` and `Bool` are required, so changing only the annotation or the initializer still leaves a use rejected.".to_string(),
                    );
                }
                if !reads_bool && !reads_int {
                    return Some(
                        "change the binding and its assignments to one type: the binding is assigned both `Int` and `Bool` values, so changing only the annotation or the initializer still leaves an assignment rejected.".to_string(),
                    );
                }
                let target = if reads_bool { HType::Bool } else { HType::Int };
                let sample = sample_value(target);
                let article = type_article(target);
                if expected == target {
                    return Some(format!(
                        "change the expression to produce `{}` such as `{}`, and change the assigned value to {} value such as `{}`; {}.",
                        target.name(),
                        sample,
                        article,
                        sample,
                        reason(target)
                    ));
                }
                Some(format!(
                    "change the expected type to `{}` and change the assigned value to {} value such as `{}`; {}.",
                    target.name(),
                    article,
                    sample,
                    reason(target)
                ))
            }
            _ => {
                let target = if needs_bool { HType::Bool } else { HType::Int };
                let sample = sample_value(target);
                if expected == target {
                    return Some(format!(
                        "change the expression to produce `{}` such as `{}`; {}.",
                        target.name(),
                        sample,
                        reason(target)
                    ));
                }
                Some(format!(
                    "change the expected type to `{}`; {}.",
                    target.name(),
                    reason(target)
                ))
            }
        }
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
                    Some(binding.ty)
                } else {
                    self.names.get(name).map(|&index| {
                        function_return_type(&self.program.functions[index], self.records)
                    })
                }
            }
            ExprKind::Call { name, .. } => self
                .names
                .get(name)
                .map(|&index| function_return_type(&self.program.functions[index], self.records)),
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

    /// Checks a call expression: resolves the callee (REQ-024), checks
    /// the argument count, checks each argument against its parameter
    /// type, and completes the enclosing step for an argument error.
    fn check_call(
        &mut self,
        location: Location,
        name: &str,
        callee_loc: &Location,
        args: &[ast::Expr],
        close_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        // REQ-024: a name followed by `(` denotes a function, so a
        // declared function wins over a visible variable of that name.
        let Some(&index) = self.names.get(name) else {
            if let Some(record) = self.records.get(name) {
                if args.is_empty() {
                    return Err(missing_fields(close_loc, record, record.fields));
                }
                return Err(positional_record(&args[0].location, record));
            }
            if let Some(variant) = self.records.variant(name) {
                return Err(variant_as_value(callee_loc, variant));
            }
            return Err(if let Some(binding) = self.lookup(name) {
                variable_called_as_function(callee_loc, name, binding.ty, self.context)
            } else {
                unknown_callee(callee_loc, name, self.context)
            });
        };
        let declared = &self.program.functions[index];
        let params: Vec<HType> = declared
            .params
            .iter()
            .map(|p| ast_type(p.ty, self.records))
            .collect();
        if params.len() != args.len() {
            let callee_return = function_return_type(declared, self.records);
            return Err(wrong_argument_count(WrongArgumentCall {
                location: callee_loc,
                name,
                expected: params.len(),
                found: args.len(),
                context: self.context,
                callee_return,
                parenthesised: self.parenthesised,
                edition: self.edition,
            }));
        }
        let callee_return = function_return_type(declared, self.records);
        let mut checked = Vec::with_capacity(args.len());
        for (arg, param_type) in args.iter().zip(params.iter()) {
            match self.expected(arg, *param_type) {
                Ok(value) => checked.push(value),
                Err(mut diagnostic) => {
                    if diagnostic.code == codes::E1008 && diagnostic.unit_function {
                        diagnostic = diagnostic.append_then_help(&format!(
                            "pass a value of type `{}` such as `{}` to `{name}`",
                            param_type.name(),
                            sample_value(*param_type)
                        ));
                    }
                    return Err(self.with_enclosing_step(diagnostic, callee_return));
                }
            }
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Call {
                function: index,
                args: checked,
            },
            ty: callee_return,
            location,
        })
    }

    /// Checks a binary operator expression: each operand is checked with
    /// the operator requirement as its context (REQ-072), the operand types
    /// are checked at the operator after both operands in source order, and
    /// a failing non-equality operand also names a wrong-type sibling.
    fn check_binary(
        &mut self,
        location: Location,
        op: BinOp,
        op_loc: Location,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
    ) -> Result<hir::Expr, Diagnostic> {
        // Each operand is checked with the operator's requirement as
        // its context (REQ-072); the type error is still reported at
        // the operator after both operands, in source order.
        let result_type = HType::binary_result(op);
        let lhs_wrapped = is_parenthesised(lhs);
        let rhs_wrapped = is_parenthesised(rhs);
        let (lhs, rhs) = match op {
            BinOp::Eq | BinOp::Ne => {
                // Read the right operand's type from the syntax before
                // checking the left one, so the left operand is checked
                // once with its sibling as the peer. Rechecking a failed
                // left operand a second time made a failing equality
                // chain cost exponential time.
                let peer = self.probe_type(rhs);
                let lhs_context =
                    comparison_operand_context(self.context, peer, peer.is_some() && rhs_wrapped);
                let lhs = self.value_in(lhs, lhs_context)?;
                // The right operand sees the left operand's type,
                // including unit: unit can never be an operand of
                // `==` or `!=`, so the help must say to replace the
                // unit side instead of speaking of "the other side's
                // type" as if it could be matched.
                let rhs_context =
                    comparison_operand_context(self.context, Some(lhs.ty), lhs_wrapped);
                let rhs = self.value_in(rhs, rhs_context)?;
                (lhs, rhs)
            }
            _ => {
                // Every non-equality operator names one operand type,
                // read from the shared `HType` rule so this check and
                // the parser cannot disagree.
                let wanted = HType::binary_operand(op);
                let lhs_context = operand_context(self.context, op, wanted, result_type);
                let lhs = match self.value_in(lhs, lhs_context) {
                    Ok(lhs) => lhs,
                    Err(mut diagnostic) => {
                        // The sibling operand can also be the wrong
                        // type; fixing only the reported operand would
                        // still leave the operator rejected.
                        self.name_wrong_sibling(&mut diagnostic, wanted, self.probe_type(rhs));
                        return Err(diagnostic);
                    }
                };
                let rhs_context = operand_context(self.context, op, wanted, result_type);
                let rhs = match self.value_in(rhs, rhs_context) {
                    Ok(rhs) => rhs,
                    Err(mut diagnostic) => {
                        self.name_wrong_sibling(&mut diagnostic, wanted, Some(lhs.ty));
                        return Err(diagnostic);
                    }
                };
                (lhs, rhs)
            }
        };
        // Only the operand types are decided here. Whether the
        // operator's own result satisfies the surrounding position
        // is decided by the caller that holds the full expression,
        // so a mismatch is reported at the start of that expression
        // (for example the `(` of a parenthesised group) rather than
        // at the operator inside it.
        let result = check_binary_operand_types(
            op_loc,
            op,
            lhs.ty,
            rhs.ty,
            lhs_wrapped,
            rhs_wrapped,
            self.context,
        )?;
        Ok(hir::Expr {
            kind: hir::ExprKind::Binary {
                op,
                op_location: op_loc,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty: result,
            location,
        })
    }

    /// Infers the type of an expression in the current context and lowers it
    /// to typed HIR; literal, name, call, print, unary, binary and group
    /// forms are checked by their helpers.
    fn infer(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        let location = expr.location;
        match &expr.kind {
            ExprKind::Int(value) => Ok(hir::Expr {
                kind: hir::ExprKind::Int(*value),
                ty: HType::Int,
                location,
            }),
            ExprKind::Bool(value) => Ok(hir::Expr {
                kind: hir::ExprKind::Bool(*value),
                ty: HType::Bool,
                location,
            }),
            ExprKind::Str(_) => Err(string_outside_print(location, self.context)),
            ExprKind::Var { name, name_loc } => self.infer_variable(location, name, name_loc),
            ExprKind::Call {
                name,
                callee_loc,
                args,
                close_loc,
            } => self.check_call(location, name, callee_loc, args, close_loc),
            ExprKind::Construct {
                name,
                name_loc,
                fields,
                close_loc,
            } => self.check_construct(location, name, name_loc, fields, close_loc),
            ExprKind::Field {
                base,
                name,
                name_loc,
            } => self.check_field(location, base, name, name_loc),
            ExprKind::Case {
                qualifier,
                qualifier_loc,
                case,
                case_loc,
                value,
                parenthesised,
                open_loc,
                ..
            } => self.check_case(CaseSite {
                location,
                qualifier: qualifier.as_deref(),
                qualifier_loc: *qualifier_loc,
                case,
                case_loc: *case_loc,
                value: value.as_deref(),
                parenthesised: *parenthesised,
                open_loc: *open_loc,
            }),
            ExprKind::Match {
                scrutinee,
                kw_loc,
                arms,
                close_loc,
            } => self.check_match(location, scrutinee, kw_loc, arms, close_loc),
            ExprKind::Print { kw_loc, args } => self.infer_print(kw_loc, args),
            ExprKind::Unary {
                op,
                op_loc,
                operand,
            } => self.infer_unary(location, *op, *op_loc, operand),
            ExprKind::Binary {
                op,
                op_loc,
                lhs,
                rhs,
            } => self.check_binary(location, *op, *op_loc, lhs, rhs),
            ExprKind::Paren(inner) => self.infer_parenthesised(location, inner),
            ExprKind::If {
                branches,
                else_block,
            } => self.infer_if(location, branches, else_block.as_deref()),
            ExprKind::Block(body) => self.infer_block(location, body),
            ExprKind::Propagate { operand, q_loc } => {
                self.infer_propagate(location, operand, *q_loc)
            }
        }
    }

    /// Checks a record construction (M2 edition): the named fields must
    /// match the declared fields exactly, in declaration order, each value
    /// is checked against its field type, and every field must be present.
    fn check_construct(
        &mut self,
        location: Location,
        name: &str,
        name_loc: &Location,
        fields: &[ast::FieldInit],
        close_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        if let Some(&index) = self.names.get(name) {
            let declared = &self.program.functions[index];
            let samples: Vec<&str> = declared
                .params
                .iter()
                .map(|param| sample_value(ast_type(param.ty, self.records)))
                .collect();
            let call = format!("{name}({})", samples.join(", "));
            let location = fields.first().map_or(*name_loc, |field| field.name_loc);
            return Err(named_function(&location, name, &call));
        }
        let Some(record) = self.records.get(name) else {
            if let Some(binding) = self.lookup(name) {
                return Err(variable_called_as_function(
                    name_loc,
                    name,
                    binding.ty,
                    self.context,
                ));
            }
            return Err(unknown_callee(name_loc, name, self.context));
        };
        let mut checked = Vec::with_capacity(fields.len());
        for (index, field) in fields.iter().enumerate() {
            let Some(declared) = record
                .fields
                .iter()
                .find(|declared| declared.name == field.name.as_str())
            else {
                return Err(unknown_field(&field.name_loc, record, &field.name, true));
            };
            if fields[..index]
                .iter()
                .any(|earlier| earlier.name == field.name)
            {
                return Err(duplicate_initializer(&field.name_loc, record, &field.name));
            }
            let expected = match record.fields.get(index) {
                Some(expected) => expected,
                None => {
                    return Err(duplicate_initializer(&field.name_loc, record, &field.name));
                }
            };
            if declared.name != expected.name {
                return Err(field_order(
                    &field.name_loc,
                    record,
                    expected.name,
                    &field.name,
                ));
            }
            let value = self.expected(&field.value, declared.ty)?;
            checked.push(value);
        }
        if checked.len() < record.fields.len() {
            return Err(missing_fields(
                close_loc,
                record,
                &record.fields[checked.len()..],
            ));
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Construct {
                record,
                args: checked,
            },
            ty: HType::Record(record),
            location,
        })
    }

    /// Checks a field projection `base.field` (M2 edition): the base must
    /// be a record value, and the field must be one of its declared fields.
    fn check_field(
        &mut self,
        location: Location,
        base: &ast::Expr,
        name: &str,
        name_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        let checked = self.value(base)?;
        let HType::Record(record) = checked.ty else {
            return Err(field_access_non_record(name_loc, name, checked.ty));
        };
        let Some(field) = record.fields.iter().find(|field| field.name == name) else {
            return Err(unknown_field(name_loc, record, name, false));
        };
        Ok(hir::Expr {
            kind: hir::ExprKind::Field {
                base: Box::new(checked),
                offset: field.offset,
            },
            ty: field.ty,
            location,
        })
    }

    /// Infers a variable reference: the visible binding, a function name
    /// used as a value, or an undefined name.
    fn infer_variable(
        &mut self,
        location: Location,
        name: &str,
        name_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        if let Some(binding) = self.lookup(name) {
            self.record_use(binding.id, hir::BindingUseKind::Read, *name_loc);
            return Ok(hir::Expr {
                kind: hir::ExprKind::Var(binding.slot),
                ty: binding.ty,
                location,
            });
        }
        if let Some(&index) = self.names.get(name) {
            let function_type = function_return_type(&self.program.functions[index], self.records);
            return Err(function_used_as_value(
                name_loc,
                name,
                function_type,
                self.context,
            ));
        }
        if let Some(record) = self.records.get(name) {
            return Err(record_as_value(name_loc, record));
        }
        if let Some(variant) = self.records.variant(name) {
            return Err(variant_as_value(name_loc, variant));
        }
        Err(undefined_variable(name_loc, name, self.context))
    }

    /// Infers a `print` reached as an expression: its arguments are checked
    /// first, then the position rejects the value.
    fn infer_print(
        &mut self,
        kw_loc: &Location,
        args: &[ast::Expr],
    ) -> Result<hir::Expr, Diagnostic> {
        // A parenthesised `print` reaches the checker here; keep the
        // same argument-first ordering as the direct position, and
        // keep the tail-aware help of a non-unit function (A3).
        // A `print` argument error is reported at the argument;
        // the `print` itself adds its own position step when it is
        // rejected as a value.
        self.print_arguments(args)?;
        Err(print_where_value_in(
            *kw_loc,
            self.context,
            self.parenthesised,
        ))
    }

    /// Infers a unary operator expression: the operand is checked with the
    /// operator's requirement as its context, and a wrong operand type is
    /// reported at the operator.
    fn infer_unary(
        &mut self,
        location: Location,
        op: UnOp,
        op_loc: Location,
        operand: &ast::Expr,
    ) -> Result<hir::Expr, Diagnostic> {
        let (wanted, result) = (HType::unary_result(op), HType::unary_result(op));
        // The operand is checked with the operator's requirement as
        // its context, so a name-resolution help does not suggest an
        // edit the operator would reject (REQ-072); the type error
        // itself is still reported at the operator, after the operand.
        // When the unary result cannot satisfy the surrounding
        // position (`if -x`), an undefined name inside the operand is
        // told the position's need too.
        // When the operator sits inside an operand whose surrounding
        // position rejects an outer result, the operand carries that
        // outer mismatch through as well.
        let operand_wrapped = is_parenthesised(operand);
        // The operand's byte span is kept before the expression is lowered,
        // so a diagnostic that replaces the operand can name its exact range.
        let operand_span = operand.span;
        let operand_context = unary_operand_context(self.context, op, wanted, result);
        let operand = self.value_in(operand, operand_context)?;
        if operand.ty != wanted {
            return Err(bad_unary_operand(
                op_loc,
                op,
                operand.ty,
                self.context,
                operand_wrapped,
                operand_span,
            ));
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Unary {
                op,
                op_location: op_loc,
                operand: Box::new(operand),
            },
            ty: result,
            location,
        })
    }

    /// Infers a parenthesised group: the inner expression is inferred with
    /// the parenthesised flag set, and the group's own location replaces the
    /// inner one.
    fn infer_parenthesised(
        &mut self,
        location: Location,
        inner: &ast::Expr,
    ) -> Result<hir::Expr, Diagnostic> {
        let was_parenthesised = self.parenthesised;
        self.parenthesised = true;
        let result = self.infer(inner);
        self.parenthesised = was_parenthesised;
        let mut checked = result?;
        checked.location = location;
        Ok(checked)
    }

    /// Checks a block expression of the M2 edition (RFC 0007 REQ-001).
    ///
    /// In a discarded or unit-expected position the block is a statement
    /// block: its tail is discarded, so a non-unit tail is rejected by the
    /// discard rule (E1112) and the block's type is unit. In a value position
    /// the block must produce a value: a block that cannot complete normally
    /// takes no part in the join and the surrounding position keeps its type,
    /// a block with no tail or a unit tail is E1105 at the block's opening
    /// brace or at the unit tail, and a tail of another type is E1101 at the
    /// tail.
    fn infer_block(
        &mut self,
        location: Location,
        body: &ast::Block,
    ) -> Result<hir::Expr, Diagnostic> {
        let rmode = self.result_use;
        let outer_loc = self.result_outer_loc;
        let context_origin = self.context;
        let statement_like = matches!(
            self.context,
            Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
        );
        if statement_like || !block_completes(body) {
            let checked = self.discard_block(body)?;
            let ty = if statement_like {
                HType::Unit
            } else {
                self.fallback_value_type()
            };
            return Ok(hir::Expr {
                kind: hir::ExprKind::Block(Box::new(checked)),
                ty,
                location,
            });
        }
        let wanted = match self.context {
            Context::Expected(ty) | Context::ExpectedInit(ty) | Context::Tail(ty)
                if ty != HType::Unit =>
            {
                Some(ty)
            }
            _ => None,
        };
        self.push_scope();
        let mut statements = Vec::with_capacity(body.statements.len());
        for statement in &body.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match (&body.tail, wanted) {
            (Some(tail), Some(expected)) => {
                let tail_ctx = forwarding_tail_context(context_origin, expected);
                let checked = self.infer_with_use(tail, tail_ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(block_unit_value(checked.location, Some(expected)));
                }
                if checked.ty != expected {
                    self.pop_scope();
                    return Err(type_mismatch(checked.location, expected, checked.ty));
                }
                checked
            }
            (Some(tail), None) => {
                let ctx = untyped_forward_context(rmode);
                let checked = self.infer_with_use(tail, ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(block_unit_value(checked.location, None));
                }
                checked
            }
            (None, wanted_ty) => {
                self.pop_scope();
                return Err(block_unit_value(location, wanted_ty));
            }
        };
        let ty = tail.ty;
        self.pop_scope();
        check_result_exit(self.edition, ty, rmode, outer_loc)?;
        Ok(hir::Expr {
            kind: hir::ExprKind::Block(Box::new(hir::Block {
                statements,
                tail: Some(tail),
            })),
            ty,
            location,
        })
    }

    /// Checks an `if` expression of the M2 edition (RFC 0007 REQ-001).
    ///
    /// In a discarded or unit-expected position the expression is used as a
    /// statement: its branches are discarded, so an `else` is optional and a
    /// non-unit branch tail is rejected by the discard rule. In a value
    /// position an `else` is required (`E1113`), every branch that can
    /// complete normally produces a value of one type (`E1114` when it does
    /// not), and a branch that always returns, breaks or continues takes no
    /// part in the join.
    fn infer_if(
        &mut self,
        location: Location,
        branches: &[(ast::Expr, ast::Block)],
        else_block: Option<&ast::Block>,
    ) -> Result<hir::Expr, Diagnostic> {
        let rmode = self.result_use;
        let outer_loc = self.result_outer_loc;
        let statement_like = matches!(
            self.context,
            Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
        );
        if statement_like {
            let mut checked = Vec::with_capacity(branches.len());
            for (cond, body) in branches {
                let cond = self.condition(cond, "if")?;
                let body = self.discard_block(body)?;
                checked.push((cond, body));
            }
            let else_block = match else_block {
                Some(block) => Some(Box::new(self.discard_block(block)?)),
                None => None,
            };
            return Ok(hir::Expr {
                kind: hir::ExprKind::If {
                    branches: checked,
                    else_block,
                },
                ty: HType::Unit,
                location,
            });
        }
        let wanted = required_type(self.context);
        let change_others = wanted.is_none();
        let mut branch_ty = wanted;
        let mut checked = Vec::with_capacity(branches.len());
        for (cond, body) in branches {
            let cond = self.condition(cond, "if")?;
            let completing = block_completes(body);
            let body = self.if_branch(body, branch_ty, change_others)?;
            if completing && branch_ty.is_none() {
                branch_ty = body.tail.as_ref().map(|tail| tail.ty);
            }
            checked.push((cond, body));
        }
        let Some(else_body) = else_block else {
            return Err(missing_if_value(location, branch_ty));
        };
        let completing = block_completes(else_body);
        let body = self.if_branch(else_body, branch_ty, change_others)?;
        if completing && branch_ty.is_none() {
            branch_ty = body.tail.as_ref().map(|tail| tail.ty);
        }
        let else_checked = Some(Box::new(body));
        let ty = branch_ty.unwrap_or_else(|| self.fallback_value_type());
        check_result_exit(self.edition, ty, rmode, outer_loc)?;
        Ok(hir::Expr {
            kind: hir::ExprKind::If {
                branches: checked,
                else_block: else_checked,
            },
            ty,
            location,
        })
    }

    /// The type a diverging value expression takes when no branch produces a
    /// value: the type the surrounding position requires when it fixes one,
    /// otherwise `Int` (or `Bool` in a condition).
    fn fallback_value_type(&self) -> HType {
        match self.context {
            Context::Return(ty) => ty,
            _ => match required_type(self.context) {
                Some(ty) => ty,
                None if self.context == Context::Condition => HType::Bool,
                None => HType::Int,
            },
        }
    }

    /// Checks one branch body of a value `if`: a branch that cannot complete
    /// normally is checked like a discarded block and takes no part in the
    /// join; every other branch must produce `branch_ty` when it is known.
    fn if_branch(
        &mut self,
        body: &ast::Block,
        branch_ty: Option<HType>,
        change_others: bool,
    ) -> Result<hir::Block, Diagnostic> {
        if !block_completes(body) {
            return self.discard_block(body);
        }
        let rmode = self.result_use;
        let outer_loc = self.result_outer_loc;
        let context_origin = self.context;
        self.push_scope();
        let mut statements = Vec::with_capacity(body.statements.len());
        for statement in &body.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match (&body.tail, branch_ty) {
            (Some(tail), Some(expected)) => {
                let tail_ctx = forwarding_tail_context(context_origin, expected);
                let checked = self.infer_with_use(tail, tail_ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(branch_unit_value(checked.location, Some(expected)));
                }
                if checked.ty != expected {
                    self.pop_scope();
                    return Err(branch_type_mismatch(
                        checked.location,
                        expected,
                        checked.ty,
                        change_others,
                    ));
                }
                Some(checked)
            }
            (Some(tail), None) => {
                let ctx = untyped_forward_context(rmode);
                let checked = self.infer_with_use(tail, ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(branch_unit_value(checked.location, None));
                }
                Some(checked)
            }
            (None, expected) => {
                self.pop_scope();
                return Err(branch_unit_value(body.location, expected));
            }
        };
        self.pop_scope();
        Ok(hir::Block { statements, tail })
    }
}

type ArmPayloadBinding = (String, HType, Location);
type PlannedBinding = Option<ArmPayloadBinding>;
type PlannedPattern = (hir::MatchSelector, PlannedBinding);

#[derive(Clone, Copy)]
struct ArmBodySpec {
    arm_ty: Option<HType>,
    statement_like: bool,
    change_others: bool,
    rmode: ResultUse,
    outer_loc: Location,
}

/// Locations and AST pieces of one case constructor expression.
struct CaseSite<'a> {
    location: Location,
    qualifier: Option<&'a str>,
    qualifier_loc: Location,
    case: &'a str,
    case_loc: Location,
    value: Option<&'a ast::Expr>,
    parenthesised: bool,
    open_loc: Option<Location>,
}

impl Checker<'_> {
    /// Checks a case constructor `Variant::Case` / `Variant::Case(v)` or
    /// `Option::None` / `Option::Some(v)` (M2 edition).
    fn check_case(&mut self, site: CaseSite<'_>) -> Result<hir::Expr, Diagnostic> {
        let Some(qualifier) = site.qualifier else {
            // Unqualified cases are not produced by the parser today; keep a
            // deterministic diagnostic if called programmatically.
            return Err(unknown_callee(&site.case_loc, site.case, self.context));
        };
        if qualifier == "Option" {
            return self.check_option_case(site);
        }
        if self.edition == Edition::M2 && qualifier == "Result" {
            return self.check_result_case(site);
        }
        let variant = if let Some(variant) = self.records.variant(qualifier) {
            variant
        } else {
            return Err(case_path_error(&site.qualifier_loc, qualifier));
        };
        let Some(case) = variant.case(site.case) else {
            return Err(unknown_case(&site.case_loc, variant.name, site.case, true));
        };
        let payload = self.check_case_payload_shape(
            site.value,
            site.parenthesised,
            site.location,
            site.open_loc,
            variant,
            case,
        )?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: case.tag,
                payload: payload.map(Box::new),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    fn check_option_case(&mut self, site: CaseSite<'_>) -> Result<hir::Expr, Diagnostic> {
        // Resolve `Option<T>`: `Some(v)` infers T from v when unannotated (or
        // uses the expected Option<T>'s T when present); `None` requires an
        // expected Option<T>.
        let expected_option: Option<HType> = match required_type(self.context) {
            Some(h @ HType::Variant(v)) if v.builtin => Some(h),
            _ => None,
        };
        if site.case != "None" && site.case != "Some" {
            return Err(unknown_case(&site.case_loc, "Option", site.case, true));
        }
        if site.case == "None" {
            let inner = match expected_option {
                Some(HType::Variant(v)) => v
                    .case("Some")
                    .and_then(|case| case.payload)
                    .unwrap_or(HType::Int),
                _ => return Err(unresolved_option_type(&site.location, "None")),
            };
            let variant = self.records.option_checked(inner, site.location)?;
            let case = variant.case("None").expect("Option has None");
            let payload = self.check_case_payload_shape(
                site.value,
                site.parenthesised,
                site.location,
                site.open_loc,
                variant,
                case,
            )?;
            return Ok(hir::Expr {
                kind: hir::ExprKind::VariantCase {
                    variant,
                    tag: 0,
                    payload: payload.map(Box::new),
                },
                ty: HType::Variant(variant),
                location: site.location,
            });
        }

        // `Some`: check payload against inner type when known from context,
        // otherwise infer from the payload itself (which must be non-unit).
        if site.value.is_none() {
            if expected_option.is_some() {
                let inner = expected_option
                    .and_then(|ty| match ty {
                        HType::Variant(v) => v.case("Some").and_then(|case| case.payload),
                        _ => None,
                    })
                    .unwrap_or(HType::Int);
                let variant = self.records.option_checked(inner, site.location)?;
                let case = variant.case("Some").expect("Option has Some");
                return Err(case_payload_shape(&site.location, variant, case, false));
            }
            return Err(unresolved_option_type(&site.location, "Some"));
        }
        let value_ast = site.value.expect("checked above");
        let inner_ty: Option<HType> = expected_option.and_then(|ty| match ty {
            HType::Variant(v) => v.case("Some").and_then(|case| case.payload),
            _ => None,
        });
        let value_hir = match inner_ty {
            Some(expected_inner) => {
                let checked = self.expected(value_ast, expected_inner)?;
                if checked.ty != expected_inner {
                    return Err(type_mismatch(checked.location, expected_inner, checked.ty));
                }
                checked
            }
            None => {
                let checked = self.value(value_ast)?;
                if checked.ty == HType::Unit {
                    return Err(unit_where_value_for_init(checked.location, value_ast));
                }
                checked
            }
        };
        let variant = self.records.option_checked(value_hir.ty, site.location)?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: 1,
                payload: Some(Box::new(value_hir)),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    /// Checks `Result::Ok(v)` / `Result::Err(e)` (M2 edition). Both type
    /// arguments come from the declared `Result<T, E>` return or tail type of
    /// the surrounding function or branch (`Context::Return` or `Context::Tail`
    /// propagated through value forwarding); otherwise `E1135`.
    fn check_result_case(&mut self, site: CaseSite<'_>) -> Result<hir::Expr, Diagnostic> {
        let Some(case_name) = (match site.case {
            "Ok" => Some("Ok"),
            "Err" => Some("Err"),
            _ => None,
        }) else {
            return Err(unknown_case(&site.case_loc, "Result", site.case, true));
        };
        // `Result::Ok` and `Result::Err` take both type arguments from the
        // declared `Result` return or tail of the enclosing function or
        // branch (`Context::Return` or `Context::Tail`). Positions with an
        // explicit value type (`Context::Expected`) only reach a constructor
        // through forwarding when they represent that return/tail type, so
        // branch/block tails forward `Context::Tail(expected)` when
        // originating from a return or tail and `Context::Expected` otherwise.
        let declared_result: Option<&'static crate::hir::VariantType> = match self.context {
            Context::Return(ty) | Context::Tail(ty) => match ty {
                HType::Variant(v) if v.is_result() => Some(v),
                _ => None,
            },
            _ => None,
        };
        let Some(variant) = declared_result else {
            return Err(result_constructor_unresolved(&site.location, case_name));
        };
        let case = variant
            .case(case_name)
            .expect("Result layout always has Ok and Err");
        let payload = self.check_case_payload_shape(
            site.value,
            site.parenthesised,
            site.location,
            site.open_loc,
            variant,
            case,
        )?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: case.tag,
                payload: payload.map(Box::new),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    /// Checks postfix `?` (M2 edition):
    /// 1. the operand is checked as a `?` operand (never `E1130`);
    /// 2. its type must be `Result<T, E>` (`E1132` at `?`), checked before the
    ///    enclosing function's return type (`E1133`) and the error domain
    ///    identity (`E1134`, naming both error types at `?`).
    fn infer_propagate(
        &mut self,
        location: Location,
        operand: &ast::Expr,
        q_loc: Location,
    ) -> Result<hir::Expr, Diagnostic> {
        // Evaluate operand subexpressions first; its own Result value is
        // consumed by `?`, so `ResultUse::Consume`.
        let operand_checked = self.infer_with_use(
            operand,
            Context::PropagateResult,
            ResultUse::Consume,
            operand.location,
        )?;
        let HType::Variant(operand_variant) = operand_checked.ty else {
            return Err(question_non_result(&q_loc, operand_checked.ty));
        };
        if !operand_variant.is_result() {
            return Err(question_non_result(&q_loc, operand_checked.ty));
        }

        let enclosing_err = if self.is_main || self.edition != Edition::M2 {
            None
        } else {
            match self.return_type {
                HType::Variant(v) if v.is_result() => Some(v),
                _ => None,
            }
        };
        let Some(enclosing_variant) = enclosing_err else {
            return Err(question_in_non_result_fn(&q_loc, self.return_type));
        };

        // Tag 1 (`Err`) payload is the operand's error type; tag 1 of the
        // enclosing `Result` is the function's error type.
        let operand_err = operand_variant
            .case("Err")
            .and_then(|case| case.payload)
            .unwrap_or(HType::Int);
        let return_err = enclosing_variant
            .case("Err")
            .and_then(|case| case.payload)
            .unwrap_or(HType::Int);
        if operand_err != return_err {
            return Err(question_error_domain(
                &q_loc,
                operand_err.name(),
                return_err.name(),
            ));
        }

        let ok_ty = operand_variant
            .case("Ok")
            .and_then(|case| case.payload)
            .unwrap_or(HType::Int);
        Ok(hir::Expr {
            kind: hir::ExprKind::Propagate {
                operand: Box::new(operand_checked),
                error_ty: operand_err,
            },
            ty: ok_ty,
            location,
        })
    }

    /// Checks the one-payload or zero-payload shape of a case constructor
    /// (or a `Some`/`None` when built through a known variant).
    fn check_case_payload_shape(
        &mut self,
        value: Option<&ast::Expr>,
        parenthesised: bool,
        location: Location,
        open_loc: Option<Location>,
        variant: &'static crate::hir::VariantType,
        case: &'static crate::hir::VariantCase,
    ) -> Result<Option<hir::Expr>, Diagnostic> {
        match (case.payload, value) {
            (None, Some(inner)) => {
                // Evaluate/typecheck nothing unnecessary: report surplus `()`
                // or surplus argument at the opening `(` (or expression).
                let at = open_loc.unwrap_or(inner.location);
                Err(case_payload_shape(&at, variant, case, true))
            }
            (None, None) if parenthesised => {
                let at = open_loc.unwrap_or(location);
                Err(case_payload_shape(&at, variant, case, true))
            }
            (None, None) => Ok(None),
            (Some(_), None) => {
                let at = open_loc.unwrap_or(location);
                Err(case_payload_shape(&at, variant, case, false))
            }
            (Some(expected), Some(inner)) => {
                let wanted = expected;
                let checked = self.expected(inner, wanted)?;
                if checked.ty != wanted {
                    return Err(type_mismatch(checked.location, wanted, checked.ty));
                }
                Ok(Some(checked))
            }
        }
    }

    /// Checks a `match` expression (M2 edition, `docs/design/m2/language.md`):
    ///
    /// 1. scrutinee checked once;
    /// 2. patterns validated in written order and coverage checked
    ///    (reporting at `match` / later pattern);
    /// 3. only after coverage succeeds, arm bodies checked in written
    ///    order with typed joins.
    fn plan_match_patterns(
        &self,
        scrutinee_ty: HType,
        arms: &[ast::MatchArm],
        scrutinee_hir: &hir::Expr,
        kw_loc: &Location,
    ) -> Result<Vec<PlannedPattern>, Diagnostic> {
        let mut seen_cases: Vec<u32> = Vec::new();
        let mut seen_ints: Vec<i64> = Vec::new();
        let mut seen_bools: Vec<bool> = Vec::new();
        let mut wildcard_seen = false;
        let mut planned = Vec::with_capacity(arms.len());
        for arm in arms {
            let p = &arm.pattern;
            match scrutinee_ty {
                HType::Variant(variant) => {
                    if let PatternKind::Wildcard = p.kind {
                        return Err(wildcard_on_closed(&p.location, scrutinee_ty));
                    }
                    let selector = plan_variant_pattern(variant, scrutinee_ty, p, &seen_cases)?;
                    if let hir::MatchSelector::Tag(tag) = selector.0 {
                        seen_cases.push(tag);
                    }
                    planned.push(selector);
                }
                HType::Bool => {
                    if matches!(p.kind, PatternKind::Wildcard) {
                        return Err(wildcard_on_closed(&p.location, scrutinee_ty));
                    }
                    let PatternKind::Bool(value) = p.kind else {
                        return Err(pattern_type_mismatch(
                            &p.location,
                            scrutinee_ty,
                            &pattern_description(&p.kind),
                        ));
                    };
                    if seen_bools.contains(&value) {
                        return Err(redundant_arm(
                            &p.location,
                            if value { "`true`" } else { "`false`" },
                        ));
                    }
                    seen_bools.push(value);
                    planned.push((hir::MatchSelector::Bool(value), None));
                }
                HType::Int => match p.kind {
                    PatternKind::Wildcard => {
                        if wildcard_seen {
                            return Err(unreachable_arm(&p.location));
                        }
                        wildcard_seen = true;
                        planned.push((hir::MatchSelector::Wildcard, None));
                    }
                    PatternKind::Int(value) => {
                        if wildcard_seen {
                            return Err(unreachable_arm(&p.location));
                        }
                        if seen_ints.contains(&value) {
                            return Err(redundant_arm(&p.location, &format!("integer `{value}`")));
                        }
                        seen_ints.push(value);
                        planned.push((hir::MatchSelector::Int(value), None));
                    }
                    _ => {
                        return Err(pattern_type_mismatch(
                            &p.location,
                            scrutinee_ty,
                            &pattern_description(&p.kind),
                        ));
                    }
                },
                HType::Unit | HType::Record(_) => {
                    return Err(invalid_match_target(&scrutinee_hir.location, scrutinee_ty));
                }
            }
        }
        let gaps = missing_gaps(scrutinee_ty, &seen_cases, &seen_bools, wildcard_seen);
        if !gaps.names.is_empty() {
            return Err(non_exhaustive_match(kw_loc, scrutinee_ty, &gaps));
        }
        Ok(planned)
    }

    fn check_match(
        &mut self,
        location: Location,
        scrutinee: &ast::Expr,
        kw_loc: &Location,
        arms: &[ast::MatchArm],
        _close_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        let scrutinee_hir = self.infer_with_use(
            scrutinee,
            Context::ConsumeResult,
            ResultUse::Consume,
            scrutinee.location,
        )?;
        let scrutinee_ty = scrutinee_hir.ty;
        if matches!(scrutinee_ty, HType::Unit | HType::Record(_)) {
            return Err(invalid_match_target(&scrutinee_hir.location, scrutinee_ty));
        }
        let planned = self.plan_match_patterns(scrutinee_ty, arms, &scrutinee_hir, kw_loc)?;

        let statement_like = matches!(
            self.context,
            Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
        );
        let rmode = if statement_like {
            ResultUse::Discard
        } else {
            self.result_use
        };
        let outer_loc = self.result_outer_loc;
        let wanted = if statement_like {
            None
        } else {
            required_type(self.context)
        };
        let change_others = !statement_like && wanted.is_none();
        let mut arm_ty = wanted;
        let mut checked_arms = Vec::with_capacity(arms.len());
        for (index, arm) in arms.iter().enumerate() {
            let completing = block_completes(&arm.body);
            let spec = ArmBodySpec {
                arm_ty,
                statement_like,
                change_others,
                rmode,
                outer_loc,
            };
            let hir_arm = self.match_arm_body(arm, planned[index].0, &planned[index].1, spec)?;
            if !statement_like && completing && arm_ty.is_none() {
                arm_ty = hir_arm.body.tail.as_ref().map(|tail| tail.ty);
            }
            checked_arms.push(hir_arm);
        }
        let completes =
            expr_completes(scrutinee) && arms.iter().any(|arm| block_completes(&arm.body));
        let ty = if statement_like {
            HType::Unit
        } else {
            arm_ty.unwrap_or_else(|| self.fallback_value_type())
        };
        if !statement_like {
            check_result_exit(self.edition, ty, rmode, outer_loc)?;
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Match {
                scrutinee: Box::new(scrutinee_hir),
                arms: checked_arms,
                completes,
            },
            ty,
            location,
        })
    }

    fn match_arm_body(
        &mut self,
        arm: &ast::MatchArm,
        selector: hir::MatchSelector,
        binding: &PlannedBinding,
        spec: ArmBodySpec,
    ) -> Result<hir::MatchArm, Diagnostic> {
        let ArmBodySpec {
            arm_ty,
            statement_like,
            change_others,
            rmode,
            outer_loc,
        } = spec;
        let body = &arm.body;
        if statement_like || !block_completes(body) {
            self.push_scope();
            let slot_binding = self.bind_arm_payload(binding);
            let checked = self.discard_block_without_new_scope(body)?;
            self.pop_scope();
            return Ok(hir::MatchArm {
                selector,
                binding: slot_binding,
                body: checked,
            });
        }
        let context_origin = self.context;
        self.push_scope();
        let slot_binding = self.bind_arm_payload(binding);
        let mut statements = Vec::with_capacity(body.statements.len());
        for statement in &body.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match (&body.tail, arm_ty) {
            (Some(tail), Some(expected)) => {
                let tail_ctx = forwarding_tail_context(context_origin, expected);
                let checked = self.infer_with_use(tail, tail_ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(branch_unit_value(checked.location, Some(expected)));
                }
                if checked.ty != expected {
                    self.pop_scope();
                    return Err(match_branch_type_mismatch(
                        &checked.location,
                        expected,
                        checked.ty,
                        change_others,
                    ));
                }
                Some(checked)
            }
            (Some(tail), None) => {
                let ctx = untyped_forward_context(rmode);
                let checked = self.infer_with_use(tail, ctx, rmode, outer_loc)?;
                if checked.ty == HType::Unit {
                    self.pop_scope();
                    return Err(branch_unit_value(checked.location, None));
                }
                Some(checked)
            }
            (None, expected) => {
                self.pop_scope();
                return Err(branch_unit_value(body.location, expected));
            }
        };
        self.pop_scope();
        Ok(hir::MatchArm {
            selector,
            binding: slot_binding,
            body: hir::Block { statements, tail },
        })
    }

    fn discard_block_without_new_scope(
        &mut self,
        block: &ast::Block,
    ) -> Result<hir::Block, Diagnostic> {
        let mut statements = Vec::with_capacity(block.statements.len());
        for statement in &block.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match &block.tail {
            Some(tail) => Some(self.discarded(tail)?),
            None => None,
        };
        Ok(hir::Block { statements, tail })
    }

    /// Introduces the payload binding of a match arm into the current scope,
    /// allocating a fresh slot and BindingId and recording the Declare use.
    fn bind_arm_payload(&mut self, binding: &PlannedBinding) -> Option<(u32, HType)> {
        let (name, ty, loc) = binding.as_ref()?;
        let slot = self.allocate_slot();
        let id = self.allocate_binding();
        self.record_use(id, hir::BindingUseKind::Declare, *loc);
        self.bind(
            name.clone(),
            Binding {
                ty: *ty,
                slot,
                id,
                mutable: false,
                parameter: false,
            },
        );
        Some((slot, *ty))
    }
}

/// Human-readable description of a pattern for E1122 messages.
fn pattern_description(kind: &PatternKind) -> String {
    match kind {
        PatternKind::Bool(true) => "`true`".to_string(),
        PatternKind::Bool(false) => "`false`".to_string(),
        PatternKind::Int(value) => format!("integer `{value}`"),
        PatternKind::Wildcard => "wildcard `_`".to_string(),
        PatternKind::Case {
            qualifier, case, ..
        } => match qualifier {
            Some(q) => format!("case pattern `{q}::{case}`"),
            None => format!("case pattern `{case}`"),
        },
    }
}

/// Sample binding name for a missing payload pattern in the E1124 help.
fn pattern_sample_name(ty: HType) -> &'static str {
    match ty {
        HType::Int => "n",
        HType::Bool => "flag",
        _ => "value",
    }
}

/// Validates one case pattern against variant `variant` and returns its
/// selector and optional binding (pushing coverage in the caller).
fn plan_variant_pattern(
    variant: &'static crate::hir::VariantType,
    scrutinee_ty: HType,
    p: &ast::Pattern,
    seen_cases: &[u32],
) -> Result<PlannedPattern, Diagnostic> {
    let PatternKind::Case {
        qualifier,
        case,
        case_loc,
        binding,
        parenthesised,
        close_loc,
        ..
    } = &p.kind
    else {
        return Err(pattern_type_mismatch(
            &p.location,
            scrutinee_ty,
            &pattern_description(&p.kind),
        ));
    };
    let matches_qualifier = match qualifier.as_deref() {
        Some(name) if variant.builtin_name.is_some() => name == variant.qualifier(),
        Some(name) => name == variant.name,
        None => variant.builtin,
    };
    if !matches_qualifier {
        return Err(pattern_type_mismatch(
            &p.location,
            scrutinee_ty,
            &pattern_description(&p.kind),
        ));
    }
    let Some(case_decl) = variant.case(case) else {
        return Err(unknown_case(case_loc, variant.name, case, true));
    };
    check_pattern_binding_shape(
        p.location,
        close_loc,
        *parenthesised,
        binding,
        variant,
        case_decl,
    )?;
    if seen_cases.contains(&case_decl.tag) {
        return Err(redundant_arm(&p.location, &format!("case `{case}`")));
    }
    let binding_info = binding
        .as_ref()
        .and_then(|(bname, bloc)| case_decl.payload.map(|ty| (bname.clone(), ty, *bloc)));
    Ok((hir::MatchSelector::Tag(case_decl.tag), binding_info))
}

/// Checks payload binding presence, surplus parentheses and `_` names of a
/// case pattern (E1127).
fn check_pattern_binding_shape(
    pattern_loc: Location,
    close_loc: &Option<Location>,
    parenthesised: bool,
    binding: &Option<(String, Location)>,
    variant: &'static crate::hir::VariantType,
    case_decl: &'static crate::hir::VariantCase,
) -> Result<(), Diagnostic> {
    if let Some((bname, bloc)) = binding
        && bname == "_"
    {
        return Err(pattern_payload_shape(
            bloc,
            variant.qualifier(),
            case_decl,
            "underscore",
        ));
    }
    match (case_decl.payload, binding, parenthesised) {
        (None, None, true) => {
            let at = close_loc.unwrap_or(pattern_loc);
            Err(pattern_payload_shape(
                &at,
                variant.qualifier(),
                case_decl,
                "surplus",
            ))
        }
        (None, Some((_, bloc)), _) => Err(pattern_payload_shape(
            bloc,
            variant.name,
            case_decl,
            "surplus",
        )),
        (Some(_), None, _) => {
            let at = close_loc.unwrap_or(pattern_loc);
            Err(pattern_payload_shape(
                &at,
                variant.qualifier(),
                case_decl,
                "missing",
            ))
        }
        _ => Ok(()),
    }
}

/// Returns the missing case / `Bool` names and a sample pattern for the
/// first missing item for an E1124 diagnostic.
fn missing_gaps(
    scrutinee_ty: HType,
    seen_cases: &[u32],
    seen_bools: &[bool],
    wildcard_seen: bool,
) -> MatchGaps {
    let mut names: Vec<String> = Vec::new();
    let mut sample = String::new();
    match scrutinee_ty {
        HType::Variant(variant) => {
            let qualifier = variant.qualifier();
            for case in variant.cases {
                if !seen_cases.contains(&case.tag) {
                    let pattern = match case.payload {
                        Some(inner) => {
                            format!("{qualifier}::{}({})", case.name, pattern_sample_name(inner))
                        }
                        None => format!("{qualifier}::{}", case.name),
                    };
                    if names.is_empty() {
                        sample = pattern;
                    }
                    names.push(case.name.to_string());
                }
            }
        }
        HType::Bool => {
            for (value, label) in [(false, "false"), (true, "true")] {
                if !seen_bools.contains(&value) {
                    if names.is_empty() {
                        sample = label.to_string();
                    }
                    names.push(label.to_string());
                }
            }
        }
        HType::Int if !wildcard_seen => {
            sample = "_".to_string();
            names.push("_".to_string());
        }
        HType::Unit | HType::Int | HType::Record(_) => {}
    }
    MatchGaps { names, sample }
}

/// The default `Result` consumption mode for an ordinary `Context` entry.
fn result_mode_for_context(context: Context) -> ResultUse {
    match context {
        Context::Return(ty) | Context::Tail(ty) => {
            if is_result_type(ty) {
                ResultUse::Forward
            } else {
                ResultUse::Discard
            }
        }
        Context::Discarded => ResultUse::Discard,
        Context::ConsumeResult | Context::PropagateResult => ResultUse::Consume,
        _ => ResultUse::Store,
    }
}

/// Tail context for a branch tail whose expected type came from `context_origin`.
/// A return or function tail (`Context::Return` / `Context::Tail`) forwards its
/// `Result` expectation so `Result::Ok`/`Result::Err` infer from the declared
/// return type; an explicit non-tail expected type uses `Context::Expected`.
fn forwarding_tail_context(context_origin: Context, expected: HType) -> Context {
    match context_origin {
        Context::Return(_) | Context::Tail(_) => Context::Tail(expected),
        _ => Context::Expected(expected),
    }
}

/// Context for a branch tail whose type is inferred from the tail itself.
fn untyped_forward_context(rmode: ResultUse) -> Context {
    match rmode {
        ResultUse::Forward | ResultUse::Consume => Context::ConsumeResult,
        ResultUse::Discard => Context::Discarded,
        ResultUse::Store => Context::Value,
    }
}
