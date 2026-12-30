//! Expression parsing for the parser.
//!
//! Expressions, precedence climbing, prefix operators, primaries, calls
//! and parenthesised groups live here; statement and completion code call
//! back into these methods through `pub(super)` visibility.

use super::*;
use crate::source::Span;

impl Parser<'_> {
    /// Records the first operator-operand mismatch seen while the innermost
    /// call argument is parsed, so a completion at end of file can name the
    /// replacement inside the argument.
    /// Whether a call argument is being parsed, the only place an operand
    /// mismatch is recorded for a completion.
    fn in_call_argument(&self) -> bool {
        self.calls
            .last()
            .is_some_and(|frame| frame.argument_index.is_some())
    }

    fn note_operand_mismatch(&mut self, actual: HType, required: HType) {
        if let Some(frame) = self.calls.last_mut()
            && frame.argument_index.is_some()
            && frame.arg_operand_mismatch.is_none()
        {
            frame.arg_operand_mismatch = Some((actual, required));
        }
    }

    pub(super) fn expression(&mut self) -> Result<Expr, Diagnostic> {
        self.expression_height().map(|(expr, _)| expr)
    }

    /// Parses one expression and returns it with the number of levels it
    /// needs below its own entry level.
    ///
    /// A literal or variable needs none (`0`); each prefix operator, each
    /// binary fold, and each wrapping group or argument adds one above its
    /// tall operand. The deepest level the expression reaches is therefore
    /// `depth + 1 + height`, where `depth` is the depth before the call.
    pub(super) fn expression_height(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let location = self.peek().location;
        self.expression_at(location, false)
    }

    /// Parses one expression, charging its entry level and reporting a level
    /// past the bound at `location`.
    ///
    /// A parenthesised group passes the location of its opening parenthesis
    /// and `from_group = true`, so the group that would open the level past
    /// the bound is reported at that parenthesis rather than at the first
    /// token inside it, and is told to simplify the expression rather than
    /// to remove blocks.
    fn expression_at(
        &mut self,
        location: Location,
        from_group: bool,
    ) -> Result<(Expr, u32), Diagnostic> {
        // The token must be able to begin an expression before the level is
        // charged: at the nesting bound an illegal token such as `=` or `;`
        // is a syntax error (E0201) at that token, not E0204, because it
        // would not open a level (REQ-041).
        if !starts_expression(&self.peek().kind, self.edition) {
            return Err(self.unexpected(Expected::plain("an expression")));
        }
        if self.depth >= MAX_NESTING_DEPTH {
            // When the open levels are only blocks plus this expression
            // position, a leaf expression (a literal or a call argument
            // that has nothing to simplify) can only be brought under the
            // bound by removing an enclosing block; splitting `let`
            // bindings moves the leaf without reducing the count. If expression levels of their own
            // (groups,
            // operators) are already open, the refused level is one of
            // those instead, so the expression help is the one that
            // applies; judging by the next token alone told a group's `(`
            // to remove blocks.
            let expression_levels = self.depth - self.block_depth;
            if !from_group
                && (self.block_depth >= MAX_NESTING_DEPTH
                    || (self.block_depth > 0
                        && expression_levels <= 1
                        && !starts_shallow_operand(&self.peek().kind, self.edition)))
            {
                return Err(too_deep_block(location, self.block_depth));
            }
            return Err(too_deep(location));
        }
        self.enter_nesting_at(location)?;
        let result = self.binary(1);
        self.depth -= 1;
        result
    }

    /// Counts one more level of nesting, reported at `location`.
    ///
    /// Every construct that adds a level to the syntax tree charges through
    /// this one function, so the bound is the same for blocks, parenthesised
    /// groups, prefix operators, and binary folds.
    pub(super) fn enter_nesting_at(&mut self, location: Location) -> Result<(), Diagnostic> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(too_deep(location));
        }
        self.depth += 1;
        Ok(())
    }

    /// Precedence climbing over the binary operators. `min_precedence` is 1
    /// for `||` through 5 for the multiplicative operators.
    ///
    /// Returns the expression and the levels it needs below the current
    /// depth. Folding an operator wraps its operands, so the result is one
    /// level taller than the taller operand; a fold whose left operand is
    /// already too tall to fit is reported at the operator token, before its
    /// right operand is parsed. While the right operand is parsed the fold
    /// stays charged as one open level, so the operand's own checks see it,
    /// and then it is removed so a later fold of the same chain counts only
    /// the operand on its own side of the tree.
    fn binary(&mut self, min_precedence: u8) -> Result<(Expr, u32), Diagnostic> {
        let (mut lhs, mut lhs_height) = self.unary()?;
        while let Some((op, precedence)) = binary_operator(&self.peek().kind) {
            if precedence < min_precedence {
                break;
            }
            let op_loc = self.peek().location;
            // The M2 edition rejects a comparison operator that is a direct
            // operand of another comparison operator without grouping
            // (RFC 0007 REQ-004): `a == b == c` and `a < b < c` need
            // parentheses around the inner comparison. A parenthesised
            // operand is an `ExprKind::Paren` and never reaches this check.
            if self.edition == Edition::M2
                && is_comparison_operator(op)
                && let ExprKind::Binary { op: inner_op, .. } = &lhs.kind
                && is_comparison_operator(*inner_op)
            {
                return Err(self.chained_comparison(op_loc));
            }
            // The fold adds one level above the taller operand. The left
            // operand is complete, so its height counts toward the budget
            // here; the right operand is parsed one level deeper, where its
            // own checks see the pending fold as an enclosing level.
            if self.depth + lhs_height + 1 > MAX_NESTING_DEPTH {
                return Err(too_deep(op_loc));
            }
            if self.open_closers.last() == Some(&Closer::Stmt)
                && let Some(last) = self.open_closers.last_mut()
            {
                *last = Closer::TailExpr;
            }
            self.depth += 1;
            self.bump();
            let outer = self.enclosing_requirement();
            let open_len = self.open_closers.len();
            self.enclosing_results.push(EnclosingResult {
                result: HType::binary_result(op),
                outer,
                open_len,
                call_depth: self.calls.len(),
            });
            let rhs_constraint = self.binary_rhs_constraint(op, &lhs);
            // A left operand whose literal type already differs from the
            // operator's operand type is recorded too, so a completion at end
            // of file names the replacement on either side. The query runs
            // only while a call argument is open: outside one nothing records
            // it, so the normal parse path does not build it.
            if self.in_call_argument()
                && let Some(actual) = self.static_type(&lhs)
            {
                match HType::binary_operand_rule(op) {
                    crate::hir::OperandRule::Exact(required) if actual != required => {
                        self.note_operand_mismatch(actual, required);
                    }
                    crate::hir::OperandRule::SameComparable => {
                        if let Some(required) = rhs_constraint
                            && actual != required
                        {
                            self.note_operand_mismatch(actual, required);
                        }
                    }
                    crate::hir::OperandRule::Exact(_) => {}
                }
            }
            self.constraints.push(Constraint {
                required: rhs_constraint,
                origin: ConstraintOrigin::Operand,
            });
            let rhs = self.binary(precedence + 1);
            self.constraints.pop();
            if self.in_call_argument()
                && let (Some(required), Ok((rhs_expr, _))) = (rhs_constraint, &rhs)
                && let Some(actual) = self.static_type(rhs_expr)
                && actual != required
            {
                self.note_operand_mismatch(actual, required);
            }
            self.enclosing_results.pop();
            self.depth -= 1;
            let (rhs, rhs_height) = rhs?;
            let location = lhs.location;
            let span = Span::new(lhs.span.start, rhs.span.end);
            lhs = Expr {
                location,
                kind: ExprKind::Binary {
                    op,
                    op_loc,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span,
            };
            lhs_height = 1 + lhs_height.max(rhs_height);
        }
        Ok((lhs, lhs_height))
    }

    /// Parses a run of prefix operators and its operand.
    ///
    /// The operators are collected in a loop instead of recursing, so parsing
    /// them costs no parser stack per operator. The resulting tree is the same
    /// one a recursive descent would build: each operator adds one level and
    /// charges the nesting budget at its own token, and the charge stays in
    /// place while the operand is parsed, so `!!(...)` cannot spend the same
    /// levels twice.
    ///
    /// Returns the expression and the levels it needs below the current
    /// depth: one per operator above the levels of its operand.
    fn unary(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let mut operators = Vec::new();
        loop {
            let (op, op_loc) = match self.peek().kind {
                TokenKind::Minus => (UnOp::Neg, self.peek().location),
                TokenKind::Bang => (UnOp::Not, self.peek().location),
                _ => break,
            };
            let op_start = self.peek().span.start;
            if let Err(diagnostic) = self.enter_nesting_at(op_loc) {
                self.depth -= operators.len() as u32;
                return Err(diagnostic);
            }
            self.bump();
            operators.push((op, op_loc, op_start));
        }
        let count = operators.len() as u32;
        if let Some((op, _, _)) = operators.first() {
            let result = match op {
                UnOp::Neg => HType::Int,
                UnOp::Not => HType::Bool,
            };
            let outer = self.enclosing_requirement();
            let open_len = self.open_closers.len();
            self.enclosing_results.push(EnclosingResult {
                result,
                outer,
                open_len,
                call_depth: self.calls.len(),
            });
            self.constraints.push(Constraint {
                required: Some(result),
                origin: ConstraintOrigin::Operand,
            });
        }
        let result = self.postfix();
        if !operators.is_empty() {
            self.constraints.pop();
            self.enclosing_results.pop();
        }
        if self.in_call_argument()
            && let Ok((operand_expr, _)) = &result
        {
            // Check each operator layer from the outermost in: a layer's
            // operand is the next operator's result, or the primary when it
            // is the last layer. The first layer whose operand does not fit
            // names the replacement (`!-true` names the `!` layer's `Bool`,
            // so `!false` fixes it).
            for (index, (op, _, _)) in operators.iter().enumerate() {
                // The operand requirement comes from the shared `HType` rule,
                // so the walk carries no private operator table.
                let required = HType::unary_operand(*op);
                let actual = match operators.get(index + 1) {
                    Some((inner_op, _, _)) => Some(HType::unary_operand(*inner_op)),
                    None => self.static_type(operand_expr),
                };
                if let Some(actual) = actual
                    && actual != required
                {
                    self.note_operand_mismatch(actual, required);
                    break;
                }
            }
        }
        self.depth -= count;
        let (mut expr, operand_height) = result?;
        for (op, op_loc, op_start) in operators.into_iter().rev() {
            let span = Span::new(op_start, expr.span.end);
            expr = Expr {
                location: op_loc,
                kind: ExprKind::Unary {
                    op,
                    op_loc,
                    operand: Box::new(expr),
                },
                span,
            };
        }
        Ok((expr, count + operand_height))
    }

    /// Parses a primary expression followed by any `.field` projections of
    /// the M2 edition. Each projection adds one nesting level above its base,
    /// so a chain is bounded by the same limit as any other expression.
    fn postfix(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let (mut expr, base_height) = self.primary()?;
        let mut charged = 0u32;
        while self.edition == Edition::M2
            && (self.peek().kind == TokenKind::Dot || self.peek().kind == TokenKind::Question)
        {
            let op_loc = self.peek().location;
            if let Err(diagnostic) = self.enter_nesting_at(op_loc) {
                self.depth -= charged;
                return Err(diagnostic);
            }
            charged += 1;
            let is_question = self.peek().kind == TokenKind::Question;
            self.bump();
            let start = expr.span.start;
            let location = expr.location;
            if is_question {
                let span = Span::new(start, self.last_end());
                expr = Expr {
                    location,
                    kind: ExprKind::Propagate {
                        operand: Box::new(expr),
                        q_loc: op_loc,
                    },
                    span,
                };
                continue;
            }
            let (name, name_loc) = match self.identifier(Expected::plain("a field name after `.`"))
            {
                Ok(found) => found,
                Err(diagnostic) => {
                    self.depth -= charged;
                    return Err(diagnostic);
                }
            };
            let span = Span::new(start, self.last_end());
            expr = Expr {
                location,
                kind: ExprKind::Field {
                    base: Box::new(expr),
                    name,
                    name_loc,
                },
                span,
            };
        }
        self.depth -= charged;
        Ok((expr, base_height + charged))
    }

    pub(super) fn primary(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let token = self.peek().clone();
        let location = token.location;
        let span = token.span;
        match token.kind {
            TokenKind::IntLit(value) => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Int(value),
                        location,
                        span,
                    },
                    0,
                ))
            }
            TokenKind::True => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Bool(true),
                        location,
                        span,
                    },
                    0,
                ))
            }
            TokenKind::False => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Bool(false),
                        location,
                        span,
                    },
                    0,
                ))
            }
            TokenKind::StrLit(bytes) => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Str(bytes),
                        location,
                        span,
                    },
                    0,
                ))
            }
            TokenKind::Print => self.primary_print(location, span.start),
            TokenKind::Ident(name) if self.edition == Edition::M2 && name == "match" => {
                Ok((self.match_expression(location, span.start)?, 0))
            }
            TokenKind::Ident(name) if self.edition == Edition::M2 && is_m2_reserved_name(&name) => {
                Err(self.reserved_word(Expected::plain("an expression"), &name))
            }
            TokenKind::Ident(name) => self.primary_ident(location, span, name),
            TokenKind::LParen => self.primary_group(location, span.start),
            TokenKind::If if self.edition == Edition::M2 => {
                Ok((self.if_expression(location, span.start)?, 0))
            }
            TokenKind::LBrace if self.edition == Edition::M2 => self.primary_block(location, span),
            _ => Err(self.unexpected(Expected::plain("an expression"))),
        }
    }

    /// Parses a `print` expression starting at the `print` keyword token.
    fn primary_print(
        &mut self,
        location: Location,
        start: usize,
    ) -> Result<(Expr, u32), Diagnostic> {
        self.bump();
        if self.peek().kind == TokenKind::Eof {
            return Err(self.print_keyword_eof());
        }
        self.expect(&TokenKind::LParen, Expected::plain("`(` after `print`"))?;
        let (args, _, height) = self.arguments("print")?;
        Ok((
            Expr {
                kind: ExprKind::Print {
                    kw_loc: location,
                    args,
                },
                location,
                span: Span::new(start, self.last_end()),
            },
            height,
        ))
    }

    /// Parses a name expression: a call when `(` follows, else a variable
    /// reference.
    fn primary_ident(
        &mut self,
        location: Location,
        span: Span,
        name: String,
    ) -> Result<(Expr, u32), Diagnostic> {
        self.bump();
        if self.edition == Edition::M2 && self.peek().kind == TokenKind::DoubleColon {
            return self.case_expression(location, span.start, name);
        }
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            if self.edition == Edition::M2
                && matches!(&self.peek().kind, TokenKind::Ident(_))
                && self.peek_at(1).kind == TokenKind::Colon
            {
                let (fields, close_loc, height) = self.named_arguments(&name)?;
                return Ok((
                    Expr {
                        location,
                        kind: ExprKind::Construct {
                            name,
                            name_loc: location,
                            fields,
                            close_loc,
                        },
                        span: Span::new(span.start, self.last_end()),
                    },
                    height,
                ));
            }
            let (args, close_loc, height) = self.arguments(&name)?;
            Ok((
                Expr {
                    location,
                    kind: ExprKind::Call {
                        name,
                        callee_loc: location,
                        args,
                        close_loc,
                    },
                    span: Span::new(span.start, self.last_end()),
                },
                height,
            ))
        } else {
            Ok((
                Expr {
                    location,
                    kind: ExprKind::Var {
                        name,
                        name_loc: location,
                    },
                    span,
                },
                0,
            ))
        }
    }

    /// Parses a block expression `{ ... tail }` in a value position under the
    /// M2 edition (RFC 0007 REQ-001). The opening brace opens one nesting
    /// level, which the block body accounts for, so the expression itself
    /// adds none above it.
    fn primary_block(
        &mut self,
        location: Location,
        token_span: Span,
    ) -> Result<(Expr, u32), Diagnostic> {
        let block = self.block()?;
        Ok((
            Expr {
                kind: ExprKind::Block(Box::new(block)),
                location,
                span: Span::new(token_span.start, self.last_end()),
            },
            0,
        ))
    }

    /// Parses a parenthesised group: the inner expression runs with a group
    /// closer pushed, and the group's closing `)` is consumed before the
    /// closer is popped.
    fn primary_group(
        &mut self,
        location: Location,
        start: usize,
    ) -> Result<(Expr, u32), Diagnostic> {
        self.bump();
        self.open_closers.push(Closer::GroupParen);
        let parsed = self.expression_at(location, true);
        let closed = match parsed {
            Ok((inner, inner_height)) => {
                if self.peek().kind == TokenKind::Eof
                    && let Some(diagnostic) = self.group_close_eof(&inner)
                {
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
                match self.expect(
                    &TokenKind::RParen,
                    Expected::naming(
                        "`)` to close the parenthesised expression",
                        NamedCloser::Paren,
                    ),
                ) {
                    Ok(_) => Ok((inner, inner_height)),
                    Err(diagnostic) => Err(diagnostic),
                }
            }
            Err(diagnostic) => Err(diagnostic),
        };
        self.open_closers.pop();
        let (inner, inner_height) = closed?;
        Ok((
            Expr {
                location,
                kind: ExprKind::Paren(Box::new(inner)),
                span: Span::new(start, self.last_end()),
            },
            1 + inner_height,
        ))
    }

    /// Parses `Variant::Case` or `Variant::Case(value)` (also
    /// `Option::None` and `Option::Some(value)`) after the qualifier name
    /// has been consumed. The `::` token is next.
    fn case_expression(
        &mut self,
        location: Location,
        start: usize,
        qualifier: String,
    ) -> Result<(Expr, u32), Diagnostic> {
        self.bump(); // `::`
        if self.peek().kind == TokenKind::Eof {
            return Err(self.unexpected(Expected::plain("a case name after `::`")));
        }
        let (case, case_loc) = self.identifier(Expected::plain("a case name after `::`"))?;
        if self.peek().kind == TokenKind::DoubleColon {
            return Err(self.unexpected(Expected::plain(
                "a call or expression after the case name (module-qualified `::` paths belong to a later M2 step)",
            )));
        }
        if self.peek().kind == TokenKind::LParen {
            let open_loc = self.peek().location;
            self.bump();
            self.open_closers.push(Closer::Paren);
            let parsed = if self.peek().kind == TokenKind::RParen {
                Ok(None)
            } else {
                self.expression().map(Some)
            };
            let value = match parsed {
                Ok(value) => value,
                Err(diagnostic) => {
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            };
            self.open_closers.pop();
            let close_loc = self.expect(
                &TokenKind::RParen,
                Expected::plain("`)` after the single case payload value"),
            )?;
            let height = value.as_ref().map_or(0, |_| 1);
            return Ok((
                Expr {
                    kind: ExprKind::Case {
                        qualifier: Some(qualifier),
                        qualifier_loc: location,
                        case,
                        case_loc,
                        value: value.map(Box::new),
                        parenthesised: true,
                        open_loc: Some(open_loc),
                        close_loc: Some(close_loc),
                    },
                    location,
                    span: Span::new(start, self.last_end()),
                },
                height,
            ));
        }
        Ok((
            Expr {
                kind: ExprKind::Case {
                    qualifier: Some(qualifier),
                    qualifier_loc: location,
                    case,
                    case_loc,
                    value: None,
                    parenthesised: false,
                    open_loc: None,
                    close_loc: None,
                },
                location,
                span: Span::new(start, self.last_end()),
            },
            0,
        ))
    }

    /// Parses a `match` expression of the M2 edition:
    /// `match scrutinee { pattern => block, ... }`.
    fn match_expression(&mut self, location: Location, start: usize) -> Result<Expr, Diagnostic> {
        self.bump(); // `match`
        self.open_closers.push(Closer::Block);
        let scrutinee = self.expression();
        self.open_closers.pop();
        let scrutinee = scrutinee?;
        let brace_loc = self.expect(
            &TokenKind::LBrace,
            Expected::plain("`{` to start the `match` arm list"),
        )?;
        self.enter_nesting_at(brace_loc)?;
        self.open_closers.push(Closer::Brace);
        let arms = self.match_arms();
        self.open_closers.pop();
        self.depth -= 1;
        let arms = arms?;
        let close_loc = self.expect(
            &TokenKind::RBrace,
            Expected::naming("`}` to close the `match` arms", NamedCloser::Brace),
        )?;
        Ok(Expr {
            kind: ExprKind::Match {
                scrutinee: Box::new(scrutinee),
                kw_loc: location,
                arms,
                close_loc,
            },
            location,
            span: Span::new(start, self.last_end()),
        })
    }

    /// Parses a nonempty `pattern => block` list separated by `,` with one
    /// optional trailing comma, stopping before `}`.
    fn match_arms(&mut self) -> Result<Vec<MatchArm>, Diagnostic> {
        let mut arms = Vec::new();
        loop {
            if self.peek().kind == TokenKind::RBrace {
                // `list(arm)` is nonempty: an empty `{}` (or a bare trailing
                // comma) is a syntax error at `}`.
                return Err(self.unexpected(Expected::plain("a pattern in the `match` arm list")));
            }
            let pattern = self.pattern()?;
            let arrow_loc = self.expect(
                &TokenKind::FatArrow,
                Expected::plain("`=>` after the match pattern"),
            )?;
            let body = self.block()?;
            arms.push(MatchArm {
                pattern,
                arrow_loc,
                body,
            });
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::RBrace {
                        break;
                    }
                }
                TokenKind::RBrace => break,
                _ => {
                    return Err(
                        self.unexpected(Expected::alternative("`,` or `}` after the match arm"))
                    );
                }
            }
        }
        Ok(arms)
    }

    /// Parses one M2 pattern: `true`, `false`, an integer literal (with an
    /// optional leading `-`), `_`, or a qualified case path
    /// `Variant::Case` / `Variant::Case(binding)`. Bare binding names are
    /// rejected by the grammar (no bare catch-all bindings).
    fn pattern(&mut self) -> Result<Pattern, Diagnostic> {
        let token = self.peek().clone();
        match token.kind {
            TokenKind::True => {
                self.bump();
                Ok(Pattern {
                    kind: PatternKind::Bool(true),
                    location: token.location,
                })
            }
            TokenKind::False => {
                self.bump();
                Ok(Pattern {
                    kind: PatternKind::Bool(false),
                    location: token.location,
                })
            }
            TokenKind::IntLit(value) => {
                self.bump();
                Ok(Pattern {
                    kind: PatternKind::Int(value),
                    location: token.location,
                })
            }
            TokenKind::Minus => {
                self.bump();
                let lit = self.peek().clone();
                if let TokenKind::IntLit(value) = lit.kind {
                    self.bump();
                    Ok(Pattern {
                        kind: PatternKind::Int(value.saturating_neg()),
                        location: token.location,
                    })
                } else {
                    Err(Diagnostic::new(
                        codes::E0201,
                        lit.location,
                        format!(
                            "expected an integer literal after `-` in a pattern, found {}",
                            describe(&lit.kind)
                        ),
                        "negative integer patterns must be a `-` followed directly by an integer literal.",
                        "write an integer literal after `-`, or remove `-`.",
                    ))
                }
            }
            TokenKind::Ident(ref name) if name == "_" => {
                self.bump();
                Ok(Pattern {
                    kind: PatternKind::Wildcard,
                    location: token.location,
                })
            }
            TokenKind::Ident(ref name) if is_m2_reserved_name(name) => {
                Err(self.reserved_word(Expected::plain("a pattern"), name))
            }
            TokenKind::Ident(ref name) if self.peek_at(1).kind == TokenKind::DoubleColon => {
                self.pattern_case(token.location, name)
            }
            _ => Err(Diagnostic::new(
                codes::E0201,
                token.location,
                format!("expected a match pattern, found {}", describe(&token.kind)),
                "a pattern must be `true`, `false`, an integer literal, `_`, or a qualified case path such as `Color::Red` or `Option::Some(n)`; bare variable names are not patterns.",
                "write a case path such as `Type::Case` (with `(name)` for a payload binding), a literal, or `_`.",
            )),
        }
    }

    fn pattern_case(
        &mut self,
        start_loc: Location,
        qualifier: &str,
    ) -> Result<Pattern, Diagnostic> {
        let qualifier = qualifier.to_string();
        let qualifier_loc = start_loc;
        self.bump(); // qualifier
        self.bump(); // `::`
        let (case, case_loc) = self.identifier(Expected::plain("a case name after `::`"))?;
        let (parenthesised, binding, close_loc) = self.pattern_binding()?;
        Ok(Pattern {
            kind: PatternKind::Case {
                qualifier: Some(qualifier),
                qualifier_loc,
                case,
                case_loc,
                binding,
                parenthesised,
                close_loc,
            },
            location: start_loc,
        })
    }

    /// Parses the optional `(binding)` of a case pattern, keeping `()` and
    /// `_` shapes for the checker to reject with E1127.
    fn pattern_binding(&mut self) -> Result<PatternBindingShape, Diagnostic> {
        if self.peek().kind != TokenKind::LParen {
            return Ok((false, None, None));
        }
        self.bump();
        if let TokenKind::Ident(bname) = &self.peek().kind
            && bname != "_"
            && !is_m2_reserved_name(bname)
        {
            let bname_clone = bname.clone();
            let bloc = self.peek().location;
            self.bump();
            let close = self.expect(
                &TokenKind::RParen,
                Expected::plain("`)` after the payload binding name"),
            )?;
            return Ok((true, Some((bname_clone, bloc)), Some(close)));
        }
        if self.peek().kind == TokenKind::RParen {
            let close = self.peek().location;
            self.bump();
            return Ok((true, None, Some(close)));
        }
        if matches!(&self.peek().kind, TokenKind::Ident(n) if n == "_") {
            let bloc = self.peek().location;
            self.bump();
            let close = self.expect(
                &TokenKind::RParen,
                Expected::plain("`)` after the payload binding name"),
            )?;
            return Ok((true, Some(("_".to_string(), bloc)), Some(close)));
        }
        let found = self.peek().clone();
        Err(Diagnostic::new(
            codes::E0201,
            found.location,
            format!(
                "expected a payload binding name in the pattern, found {}",
                describe(&found.kind)
            ),
            "a case pattern binds its single payload to one local variable name, such as `Reply::Count(n)` binding `n`.",
            "write one identifier name for the payload, such as `(value)`.",
        ))
    }
}
