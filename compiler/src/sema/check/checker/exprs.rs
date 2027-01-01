//! Expression inference helpers for the semantic checker.
//!
//! Split out of `checker.rs` (pure code movement, no behaviour change):
//! calls, binary/unary operators, record construction, field access, name
//! references, `print` expressions, groups, blocks and `if` expressions.

use super::case_match::CaseSite;
use super::*;
impl Checker<'_> {
    /// Checks a call expression: resolves the callee (REQ-024), checks
    /// the argument count, checks each argument against its parameter
    /// type, and completes the enclosing step for an argument error.
    pub(super) fn check_call(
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
            return Err(non_function_callee_error(
                self.records,
                NonFunctionCalleeSite {
                    name,
                    callee_loc,
                    close_loc,
                    arg_count: args.len(),
                    first_arg_loc: args.first().map(|a| a.location),
                },
                self.context,
                self.lookup(name).map(|b| b.known_type()),
            ));
        };
        let declared = &self.program.functions[index];
        let params: Vec<HType> = declared
            .params
            .iter()
            .map(|p| ast_type(p.ty, self.records))
            .collect();
        if let Some(d) = check_plain_call_arity(
            declared,
            args.len(),
            callee_loc,
            self.context,
            self.parenthesised,
            self.edition,
            self.records,
        ) {
            return Err(d);
        }
        let callee_return = function_return_type(declared, self.records);
        let mut checked = Vec::with_capacity(args.len());
        for (arg, param_type) in args.iter().zip(params.iter()) {
            match self.expected(arg, *param_type) {
                Ok(value) => checked.push(value),
                Err(diagnostic) => {
                    return Err(super::super::operand_context::call_argument_error(
                        diagnostic,
                        name,
                        Some(*param_type),
                        self.context,
                        callee_return,
                    ));
                }
            }
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Call {
                function: hir::FunctionId::new(index),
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
    pub(super) fn check_binary(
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
                // Every non-equality operator names one fixed operand type
                // via `OperandRule::Exact`, read from the shared `HType`
                // rule so this check and the parser cannot disagree.
                let wanted = HType::binary_operand_rule(op)
                    .exact_type()
                    .expect("non-equality operator has an Exact operand rule");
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
    pub(super) fn infer(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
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
            ExprKind::Var { name, name_loc } => {
                if let Some(call) = self
                    .deferred_generics
                    .iter()
                    .find(|call| call.sentinel == name.as_str())
                {
                    return self.infer_deferred_generic(location, call);
                }
                self.infer_variable(location, name, name_loc)
            }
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
    pub(super) fn check_construct(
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
        if let Some(template) = self.templates.get(name) {
            let samples: Vec<&str> = template
                .param_samples
                .iter()
                .map(|sample| sample.as_str())
                .collect();
            let call = format!("{name}({})", samples.join(", "));
            let location = fields.first().map_or(*name_loc, |field| field.name_loc);
            return Err(named_function(&location, name, &call));
        }
        let Some(record) = self.records.get(name) else {
            if let Some(binding) = self.lookup(name) {
                return Err(match binding.known_type() {
                    Some(ty) => variable_called_as_function(name_loc, name, ty, self.context),
                    None => variable_called_as_function_symbolic(name_loc, name, self.context),
                });
            }
            return Err(unknown_callee(name_loc, name, self.context));
        };
        let mut checked = Vec::with_capacity(fields.len());
        for (index, field) in fields.iter().enumerate() {
            check_construct_field_shape(record, fields, index)?;
            let declared = record
                .fields
                .iter()
                .find(|declared| declared.name == field.name.as_str())
                .expect("field shape verified above");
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
    pub(super) fn check_field(
        &mut self,
        location: Location,
        base: &ast::Expr,
        name: &str,
        name_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        let checked = self.value(base)?;
        let (_, field) = check_field_projection_shape(name_loc, checked.ty, name)?;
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
    pub(super) fn infer_variable(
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
        if let Some(template) = self.templates.get(name) {
            if template.returns_symbolic {
                return Err(function_used_as_symbolic_return(
                    name_loc,
                    name,
                    self.context,
                    self.parenthesised,
                ));
            }
            if let Some(return_type) = template.return_type {
                return Err(function_used_as_value(
                    name_loc,
                    name,
                    return_type,
                    self.context,
                ));
            }
        }
        Err(stmts::non_local_variable_error(
            self.records,
            name_loc,
            name,
            self.context,
        ))
    }
    /// Infers a `print` reached as an expression: its arguments are checked
    /// first, then the position rejects the value.
    pub(super) fn infer_print(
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
    pub(super) fn infer_unary(
        &mut self,
        location: Location,
        op: UnOp,
        op_loc: Location,
        operand: &ast::Expr,
    ) -> Result<hir::Expr, Diagnostic> {
        let (wanted, result) = (HType::unary_operand(op), HType::unary_result(op));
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
        let operand_context = unary_operand_context(self.context, op, wanted, result);
        let operand_hir = self.value_in(operand, operand_context)?;
        stmts::check_unary_operand_htype(op_loc, op, operand, operand_hir.ty, self.context)?;
        let operand = operand_hir;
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
    /// Resolves a deferred uninferable template call emitted by the AST
    /// rewriter. Runs under the ordinary checker's real position, loop
    /// depth, template symbol table and local scopes, in normal left-to-right
    /// evaluation order. Inner argument errors that are independent of
    /// `T`-inference (`E1008` template used as a value, `E1002` unknown inner
    /// callee, `E1110` loop control outside a loop, `E1119`, `E1132`, `E1133`,
    /// ...) are reported verbatim at their own locations before `E1138`;
    /// context-dependent `Option::None` / `Result` / unit / `print` position
    /// errors stay governed by the outer template's `E1138` inference rule.
    fn infer_deferred_generic(
        &mut self,
        location: Location,
        call: &super::super::generic::DeferredGenericCall,
    ) -> Result<hir::Expr, Diagnostic> {
        if let Some(arity) = &call.arity_error {
            return Err(arity.clone());
        }
        for arg in &call.args {
            match self.infer_with_use(arg, Context::Value, ResultUse::Store, arg.location) {
                Ok(_) => {}
                Err(d) if Self::deferred_arg_error_defers_to_e1138(d.code) => {}
                Err(d) => return Err(d),
            }
        }
        if let Some(fallback) = &call.fallback {
            return Err(fallback.clone());
        }
        let e1138 = super::super::generic::cannot_infer_for_deferred(
            &location,
            &call.template_name,
            &call.param_name,
        );
        Err(e1138)
    }

    fn deferred_arg_error_defers_to_e1138(code: &str) -> bool {
        matches!(
            code,
            codes::E1021 | codes::E1105 | codes::E1111 | codes::E1130 | codes::E1131 | codes::E1135
        )
    }

    /// Infers a parenthesised group: the inner expression is inferred with
    /// the parenthesised flag set, and the group's own location replaces the
    /// inner one.
    pub(super) fn infer_parenthesised(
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
    pub(super) fn infer_block(
        &mut self,
        location: Location,
        body: &ast::Block,
    ) -> Result<hir::Expr, Diagnostic> {
        let rmode = self.result_use;
        let outer_loc = self.result_outer_loc;
        let context_origin = self.context;
        let statement_like = is_statement_like_context(self.context);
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
        let wanted = block_value_wanted(self.context);
        self.push_scope();
        let mut statements = Vec::with_capacity(body.statements.len());
        for statement in &body.statements {
            statements.push(self.statement(statement)?);
        }
        let plan = branch_tail_plan(context_origin, wanted, rmode);
        let tail = match &body.tail {
            Some(tail) => {
                let inferred = self.infer_with_use(tail, plan.ctx, rmode, outer_loc);
                let checked = if plan.strip_repairs {
                    inferred.map_err(Diagnostic::without_repairs)?
                } else {
                    inferred?
                };
                let check = block_tail_mismatch(checked.location, plan.expected, checked.ty);
                if let Err(d) = check {
                    self.pop_scope();
                    return Err(d);
                }
                checked
            }
            None => {
                self.pop_scope();
                return Err(block_unit_value(location, plan.expected));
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
    pub(super) fn infer_if(
        &mut self,
        location: Location,
        branches: &[(ast::Expr, ast::Block)],
        else_block: Option<&ast::Block>,
    ) -> Result<hir::Expr, Diagnostic> {
        let rmode = self.result_use;
        let outer_loc = self.result_outer_loc;
        let statement_like = is_statement_like_context(self.context);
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
    pub(super) fn fallback_value_type(&self) -> HType {
        super::super::operand_context::fallback_value_type(self.context)
    }
    /// Checks one branch body of a value `if`: a branch that cannot complete
    /// normally is checked like a discarded block and takes no part in the
    /// join; every other branch must produce `branch_ty` when it is known.
    pub(super) fn if_branch(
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
        let plan = branch_tail_plan(context_origin, branch_ty, rmode);
        let tail = match &body.tail {
            Some(tail) => {
                let inferred = self.infer_with_use(tail, plan.ctx, rmode, outer_loc);
                let checked = if plan.strip_repairs {
                    inferred.map_err(Diagnostic::without_repairs)?
                } else {
                    inferred?
                };
                let check = branch_tail_check(
                    checked.location,
                    plan.expected,
                    checked.ty,
                    change_others,
                    false,
                );
                if let Err(d) = check {
                    self.pop_scope();
                    return Err(d);
                }
                Some(checked)
            }
            None => {
                self.pop_scope();
                return Err(branch_unit_value(body.location, plan.expected));
            }
        };
        self.pop_scope();
        Ok(hir::Block { statements, tail })
    }
}

/// Shared record-construction field shape rule for one field slot
/// (`E1117` unknown field, `E1118` duplicate initializer or surplus slot,
/// `E1116` declaration-order mismatch), checked before the field's value.
/// Used verbatim by `Checker::check_construct` and template precheck
/// (`generic/expr.rs::check_construct_bound`) so field shape diagnostics and
/// precedence cannot diverge. Constructor-name resolution and missing-field
/// checks (`missing_fields` at the closing parenthesis) run outside this
/// per-slot helper in each caller's established order.
pub(in crate::sema::check) fn check_construct_field_shape(
    record: &'static crate::hir::RecordType,
    fields: &[ast::FieldInit],
    index: usize,
) -> Result<(), Diagnostic> {
    let field = &fields[index];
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
    Ok(())
}

/// Shared field-projection shape rule (`E1117` unknown field or `E1119` base
/// is not a record), used verbatim by `Checker::check_field` and template
/// precheck (`generic/concrete.rs::check_field_bound`). The base expression
/// itself is checked by each caller first (in `Context::Value`), and `T`-
/// dependent field bases keep their `E1137` Copy-bound rule in precheck.
pub(in crate::sema::check) fn check_field_projection_shape(
    name_loc: &Location,
    base_ty: HType,
    name: &str,
) -> Result<
    (
        &'static crate::hir::RecordType,
        &'static crate::hir::RecordField,
    ),
    Diagnostic,
> {
    let HType::Record(record) = base_ty else {
        return Err(field_access_non_record(name_loc, name, base_ty));
    };
    let field = record
        .fields
        .iter()
        .find(|field| field.name == name)
        .ok_or_else(|| unknown_field(name_loc, record, name, false))?;
    Ok((record, field))
}

/// Shared value-branch tail type rule for a completing branch whose tail
/// produced type `found` while `expected` is the current join type (`None`
/// for the first untyped branch or a symbolic position that does not impose
/// a concrete `HType`). A `Unit` tail reports `branch_unit_value` (`E1105`),
/// a mismatch against `Some(exp)` reports `branch_type_mismatch` (`E1114`)
/// or `match_branch_type_mismatch` (`E1129`) with `change_others` preserved.
/// Diverging branch bodies and missing tails (`(None, ...)`) stay with each
/// caller, as does advancing the running join type. Used verbatim by
/// `Checker::if_branch`, `Checker::match_arm_body` and template precheck
/// (`JoinState::accept`).
pub(in crate::sema::check) fn branch_tail_check(
    location: Location,
    expected: Option<HType>,
    found: HType,
    change_others: bool,
    is_match: bool,
) -> Result<(), Diagnostic> {
    use super::super::sum_diagnostic::match_branch_type_mismatch;

    if found == HType::Unit {
        return Err(branch_unit_value(location, expected));
    }
    if let Some(exp) = expected
        && exp != found
    {
        if is_match {
            return Err(match_branch_type_mismatch(
                &location,
                exp,
                found,
                change_others,
            ));
        }
        return Err(branch_type_mismatch(location, exp, found, change_others));
    }
    Ok(())
}

/// Expected `HType` for a value block tail from its enclosing `context`:
/// `Return`, `Expected`, `ExpectedInit` or `Tail` with a non-`Unit` type
/// supplies `Some(ty)`; unit positions, `Value`/`Operand` and `SymbolicParam`
/// leave the block tail untyped (`None`). Shared verbatim by
/// `Checker::infer_block` and template precheck `walk_block`.
pub(in crate::sema::check) fn block_value_wanted(context: Context) -> Option<HType> {
    match context {
        Context::Return(ty)
        | Context::Expected(ty)
        | Context::ExpectedInit(ty)
        | Context::Tail(ty)
            if ty != HType::Unit =>
        {
            Some(ty)
        }
        _ => None,
    }
}

/// Concrete value-block tail type check for a completing block whose tail
/// produced `found` with expected type `expected` (`None` for untyped
/// positions). A `Unit` tail reports `block_unit_value` (`E1105`), and a
/// non-`Unit` mismatch against `Some(exp)` reports `type_mismatch` (`E1101`).
/// Missing tails (`None`), untyped repair stripping and `Result` exit checks
/// stay with each caller. Shared verbatim by `Checker::infer_block` and
/// template precheck `walk_block` (`generic/branch.rs`).
pub(in crate::sema::check) fn block_tail_mismatch(
    location: Location,
    expected: Option<HType>,
    found: HType,
) -> Result<(), Diagnostic> {
    if found == HType::Unit {
        return Err(block_unit_value(location, expected));
    }
    if let Some(exp) = expected
        && exp != found
    {
        return Err(type_mismatch(location, exp, found));
    }
    Ok(())
}

/// Shared `print` argument value-type check for a checked expression whose
/// value is not a direct string literal, used verbatim by `Checker::print_arguments`
/// and template precheck (`check_concrete_print_arg_htype` in
/// `generic/concrete.rs`): a `Unit` value reports `E1105`
/// (`unit_where_value_parenthesised` in `Context::Value` at `location`), a
/// non-`Result` record or variant value reports `E1108` (`print_argument_type`),
/// and `Int`/`Bool` (plus `Result` types, which callers already reject via
/// `result_discarded`/`check_print_result_arg` before calling here) pass.
pub(in crate::sema::check) fn check_print_value_type(
    location: Location,
    ty: HType,
    arg: &ast::Expr,
) -> Result<(), Diagnostic> {
    if ty == HType::Unit {
        return Err(unit_where_value_parenthesised(
            location,
            Context::Value,
            arg,
        ));
    }
    if !is_result_type(ty) && !matches!(ty, HType::Int | HType::Bool) {
        return Err(print_argument_type(location, ty));
    }
    Ok(())
}

/// Call-site facts for a non-function callee error (`E1115`/`E1120`/`E1018`/
/// `E1007`/`E1002`).
pub(in crate::sema::check) struct NonFunctionCalleeSite<'a> {
    pub(in crate::sema::check) name: &'a str,
    pub(in crate::sema::check) callee_loc: &'a Location,
    pub(in crate::sema::check) close_loc: &'a Location,
    pub(in crate::sema::check) arg_count: usize,
    pub(in crate::sema::check) first_arg_loc: Option<Location>,
}

/// Shared non-function callee error rule (`Checker::check_call` when `name`
/// is not a declared function, and template precheck
/// `check_plain_call_concrete`): a record name reports `E1115`
/// (`missing_fields` at `close_loc`) when called with no arguments and
/// `E1120` (`positional_record` at the first argument) otherwise; a variant
/// name reports `E1018` (`variant_as_value`); a visible local binding
/// (`local` is `Some(...)`) reports `E1007` via `variable_called_as_function`
/// when `local_type` is `Some(ty)` and via
/// `variable_called_as_function_symbolic` otherwise; anything else reports
/// `E1002` via `unknown_callee`. Callers still resolve declared functions and
/// generic templates before calling this helper.
pub(in crate::sema::check) fn non_function_callee_error(
    records: &RecordTable,
    site: NonFunctionCalleeSite<'_>,
    ctx: Context,
    local: Option<Option<HType>>,
) -> Diagnostic {
    if let Some(record) = records.get(site.name) {
        if site.arg_count == 0 {
            return missing_fields(site.close_loc, record, record.fields);
        }
        let loc = site.first_arg_loc.unwrap_or(*site.callee_loc);
        return positional_record(&loc, record);
    }
    if let Some(variant) = records.variant(site.name) {
        return variant_as_value(site.callee_loc, variant);
    }
    if let Some(local_type) = local {
        return match local_type {
            Some(ty) => variable_called_as_function(site.callee_loc, site.name, ty, ctx),
            None => variable_called_as_function_symbolic(site.callee_loc, site.name, ctx),
        };
    }
    unknown_callee(site.callee_loc, site.name, ctx)
}

/// Shared non-template function arity rule (`E1103` via
/// `wrong_argument_count`), used verbatim by `Checker::check_call` and
/// template precheck `check_call_bound` for non-generic callees. Callers
/// pass `edition` explicitly so M1 and M2 behaviour never change, and skip
/// generic templates (whose return types may be symbolic and go through
/// symbolic-return arity help in template precheck).
pub(in crate::sema::check) fn check_plain_call_arity(
    declared: &ast::Function,
    arg_count: usize,
    callee_loc: &Location,
    ctx: Context,
    parenthesised: bool,
    edition: Edition,
    records: &RecordTable,
) -> Option<Diagnostic> {
    if declared.params.len() == arg_count {
        return None;
    }
    Some(wrong_argument_count(WrongArgumentCall {
        location: callee_loc,
        name: &declared.name,
        expected: declared.params.len(),
        found: arg_count,
        context: ctx,
        callee_return: function_return_type(declared, records),
        parenthesised,
        edition,
    }))
}
