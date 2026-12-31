//! Statement and block parsing for the parser.
//!
//! Blocks, bindings, assignments, control flow and simple statements live
//! here; expression parsing calls back into these methods through
//! `pub(super)` visibility.

use super::*;
use crate::source::Span;

/// One item produced while parsing a block body: a statement, or the
/// block's tail expression.
enum BlockItem {
    Statement(Box<Stmt>),
    Tail(Expr),
}

impl Parser<'_> {
    /// Parses a block. The opening brace is checked before the level is
    /// charged: at the nesting bound a token that is not a brace is an
    /// ordinary syntax error (E0201), because it does not open a level.
    pub(super) fn block(&mut self) -> Result<Block, Diagnostic> {
        let location = if self.peek().kind == TokenKind::LBrace {
            let location = self.peek().location;
            self.bump();
            location
        } else if self.peek().kind == TokenKind::Eof {
            return Err(self.block_start_eof());
        } else {
            return Err(self.unexpected(Expected::plain("`{` to start a block")));
        };
        if self.depth >= MAX_NESTING_DEPTH {
            // The blocks already open fill the bound, so the help counts
            // how many of them must be removed: `block_depth` blocks are
            // open and the refused one would be the next.
            return Err(too_deep_block(location, self.block_depth));
        }
        self.enter_nesting_at(location)?;
        self.block_depth += 1;
        self.function_block_depth += 1;
        self.open_closers.push(Closer::Brace);
        let saved_locals = self.locals.len();
        let block = self.block_inner(location);
        self.locals.truncate(saved_locals);
        self.open_closers.pop();
        self.function_block_depth -= 1;
        self.block_depth -= 1;
        self.depth -= 1;
        block
    }

    /// Parses a block body after its opening brace and nesting level.
    fn block_inner(&mut self, location: Location) -> Result<Block, Diagnostic> {
        let mut statements = Vec::new();
        let mut tail = None;
        loop {
            match &self.peek().kind {
                TokenKind::RBrace => {
                    self.bump();
                    break;
                }
                TokenKind::Eof => return Err(self.block_close_eof()),
                TokenKind::Fn => {
                    let token = self.peek();
                    return Err(Diagnostic::new(
                        codes::E0203,
                        token.location,
                        "function definitions are not allowed inside a block",
                        "a `fn` declaration may appear only at the top level of a program, never inside another function.",
                        "move this function to the top level, outside every block.",
                    ));
                }
                TokenKind::Let => statements.push(self.let_statement()?),
                TokenKind::If if self.edition == Edition::M1 => {
                    statements.push(self.if_statement()?)
                }
                TokenKind::While => statements.push(self.while_statement()?),
                TokenKind::Loop => statements.push(self.loop_statement()?),
                TokenKind::Return => statements.push(self.return_statement()?),
                TokenKind::Break => statements.push(self.break_statement()?),
                TokenKind::Continue => statements.push(self.continue_statement()?),
                TokenKind::Ident(_)
                    if self.at_m2_discard() && self.peek_at(1).kind != TokenKind::Eq =>
                {
                    statements.push(self.discard_statement()?)
                }
                TokenKind::LBrace if self.edition == Edition::M1 => {
                    let nested = self.block()?;
                    statements.push(Stmt::Block(nested));
                }
                TokenKind::Ident(_) if self.peek_at(1).kind == TokenKind::Eq => {
                    statements.push(self.assignment_statement()?);
                }
                _ => match self.block_expression_or_tail()? {
                    BlockItem::Statement(stmt) => statements.push(*stmt),
                    BlockItem::Tail(expr) => {
                        tail = Some(expr);
                        break;
                    }
                },
            }
        }
        Ok(Block {
            location,
            statements,
            tail,
        })
    }

    /// Whether a block-level construct is a statement (a non-tail expression
    /// followed by other code) or the block's tail value.
    fn block_expression_or_tail(&mut self) -> Result<BlockItem, Diagnostic> {
        // A block-level expression that starts as a `print` or a call is a
        // statement candidate; one that starts any other way is the block's
        // tail value. Recording which one is being parsed lets an end-of-file
        // error inside it still name the statement's `;` and the function's
        // tail value where they are owed.
        let statement_like = matches!(self.peek().kind, TokenKind::Print)
            || (matches!(self.peek().kind, TokenKind::Ident(_))
                && self.peek_at(1).kind == TokenKind::LParen);
        self.open_closers.push(if statement_like {
            Closer::Stmt
        } else {
            Closer::TailExpr
        });
        let expr = self.expression();
        self.open_closers.pop();
        let expr = expr?;
        // Under M2 grouping does not change validity (RFC 0007 REQ-011), so
        // a block-like expression keeps its statement rule through any outer
        // parentheses; M1 keeps testing the outermost shape only.
        let block_like = if self.edition == Edition::M2 {
            value_kind(&expr)
        } else {
            &expr.kind
        };
        let block_if = matches!(block_like, ExprKind::If { .. });
        let block_expr = matches!(block_like, ExprKind::Block(_));
        let block_match = matches!(block_like, ExprKind::Match { .. });
        if self.peek().kind == TokenKind::Semicolon {
            // Under M2 a block-like `if` or block expression takes no
            // semicolon (RFC 0007 REQ-001): the semicolon itself is rejected
            // here, at that token.
            if self.edition == Edition::M2 && block_if {
                return Err(self.unexpected(Expected::alternative(
                    "`}` to close the block or another statement after the `if`",
                )));
            }
            if self.edition == Edition::M2 && block_match {
                return Err(self.unexpected(Expected::alternative(
                    "`}` to close the block or another statement after the `match`",
                )));
            }
            if self.edition == Edition::M2 && block_expr {
                return Err(self.unexpected(Expected::alternative(
                    "`}` to close the block or another statement after the block",
                )));
            }
            self.bump();
            // Under M2 parentheses affect grouping only, never validity (RFC
            // 0007 REQ-011): a parenthesised call is a statement like the bare
            // call. M1 keeps rejecting it with E0202.
            let inner = if self.edition == Edition::M2 {
                inner_kind(&expr)
            } else {
                &expr.kind
            };
            let call_statement = matches!(
                inner,
                ExprKind::Call { .. } | ExprKind::Construct { .. } | ExprKind::Print { .. }
            );
            if call_statement {
                return Ok(BlockItem::Statement(Box::new(Stmt::Expr { expr })));
            }
            // Let `Result` constructors and postfix `?` in statement position
            // reach the semantic checker so `E1135` / `E1131` / `E1133` own
            // the report instead of the generic parser `E0202`.
            if self.edition == Edition::M2
                && (matches!(inner, ExprKind::Propagate { .. })
                    || matches!(inner, ExprKind::Case { qualifier, parenthesised, .. }
                        if qualifier.as_deref() == Some("Result") && *parenthesised))
            {
                return Ok(BlockItem::Statement(Box::new(Stmt::Expr { expr })));
            }
            return Err(expression_statement(&expr));
        }
        if self.peek().kind == TokenKind::RBrace {
            self.bump();
            return Ok(BlockItem::Tail(expr));
        }
        if self.peek().kind == TokenKind::Eof {
            return Err(self.value_tail_eof(&expr));
        }
        if self.edition == Edition::M2 && (block_if || block_expr || block_match) {
            // Under M2 a block-like `if` or block expression used as a
            // statement needs no terminator; another statement follows it.
            return Ok(BlockItem::Statement(Box::new(Stmt::Expr { expr })));
        }
        Err(self.unexpected(Expected::alternative(
            "`;` after the statement or `}` to close the block",
        )))
    }

    fn let_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let location = self.expect(&TokenKind::Let, Expected::plain("`let`"))?;
        let mutable = if self.peek().kind == TokenKind::Mut {
            self.bump();
            true
        } else {
            false
        };
        if self.peek().kind == TokenKind::Eof {
            return Err(self.let_name_eof());
        }
        let (name, name_loc) = self.identifier(Expected::plain("a variable name after `let`"))?;
        let ty = if self.peek().kind == TokenKind::Colon {
            self.bump();
            if self.peek().kind == TokenKind::Eof {
                return Err(self.let_type_eof());
            }
            Some(self.type_name()?)
        } else {
            None
        };
        if self.peek().kind != TokenKind::Eq {
            let token = self.peek().clone();
            return Err(if token.kind == TokenKind::Eof {
                self.let_equals_eof()
            } else {
                self.let_equals_expected_at(&token)
            });
        }
        self.bump();
        // While the initializer is parsed, its closing `;` is owed, so an
        // end-of-file error inside it lists `;` before the enclosing `}`
        // (`fn main() { let n = (1` needs `);}`).
        self.open_closers.push(Closer::Semicolon);
        let initializer_requirement = ty.and_then(|annotation| self.hint_type(annotation));
        // The initializer always needs a non-unit value, even without an
        // annotation: an unannotated `let` pushes `required: None` so a
        // `print` or unit call cut off at end of file still names moving the
        // statement and initializing the binding.
        self.constraints.push(Constraint {
            required: initializer_requirement,
            origin: ConstraintOrigin::LetInit,
        });
        let init = self.expression();
        self.constraints.pop();
        self.open_closers.pop();
        let init = init?;
        if self.peek().kind == TokenKind::Eof
            && let Some(diagnostic) = self.let_initializer_eof(&init, ty)
        {
            return Err(diagnostic);
        }
        self.expect_statement_semicolon(
            &init,
            Expected::naming("`;` after the `let` initializer", NamedCloser::Semicolon),
        )?;
        // The initializer is parsed before the new name exists (REQ-023), so
        // register the binding now; the enclosing block restores the
        // previous scope when it ends.
        if let Some(binding_type) = ty
            .and_then(|annotation| self.hint_type(annotation))
            .or_else(|| self.static_type(&init))
        {
            self.locals.push(name.clone(), binding_type);
        }
        Ok(Stmt::Let {
            location,
            name,
            name_loc,
            mutable,
            ty,
            init,
        })
    }

    /// Parses the return type after `->`, reporting an invalid type with a
    /// help that fixes or removes the whole return type.
    pub(super) fn return_type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            TokenKind::Ident(_) if self.edition == Edition::M2 => {
                self.record_type_name(Expected::plain("a type"))
            }
            TokenKind::Eof if !self.function_is_main => Err(self.return_type_eof()),
            _ => {
                let token = self.peek().clone();
                let m1_list = "`Int` or `Bool`";
                let m2_list = "`Int`, `Bool`, a declared type or `Option<T>`";
                let list = if self.edition == Edition::M2 {
                    m2_list
                } else {
                    m1_list
                };
                Err(Diagnostic::new(
                    codes::E0201,
                    token.location,
                    format!("expected a type, {list}, found {}", describe(&token.kind)),
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "write {list} after `->`, or remove the whole `->` return type; `()` is written by omitting it."
                    ),
                ))
            }
        }
    }

    fn assignment_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let (name, name_loc) = self.identifier(Expected::plain("an assignment target"))?;
        self.expect(
            &TokenKind::Eq,
            Expected::plain("`=` after the assignment target"),
        )?;
        // While the value expression is parsed, its closing `;` is owed, so
        // an end-of-file error inside it lists `;` before the enclosing `}`
        // (`x = (1` needs `);}`).
        self.open_closers.push(Closer::Semicolon);
        // The value must fit the visible target binding's type, so an
        // unfinished group in it checks against that type (`x = (true` with `x: Int` names the
        // `Int` replacement instead of closing the group into a type error).
        let target_type = self.locals.get(&name);
        if let Some(required) = target_type {
            self.constraints.push(Constraint {
                required: Some(required),
                origin: ConstraintOrigin::Assignment,
            });
        }
        let value = self.expression();
        if target_type.is_some() {
            self.constraints.pop();
        }
        self.open_closers.pop();
        let value = value?;
        if self.edition == Edition::M2
            && self.peek().kind == TokenKind::Eof
            && super::missing_else_in_value_if(&value)
        {
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `else` branch or `;` after the assignment, found end of file",
                "a value-producing `if` on the right of `=` must have both branches to produce a value.",
                "add an `else` branch that produces a value, then write `;` and close the block with `}` at the end of the file.".to_string(),
            ));
        }
        self.expect_statement_semicolon(
            &value,
            Expected::naming("`;` after the assignment", NamedCloser::Semicolon),
        )?;
        Ok(Stmt::Assign {
            name,
            name_loc,
            value,
        })
    }

    /// Parses the condition of an `if` or `while`. The block that follows
    /// is still owed while the condition is parsed, so an end-of-file error
    /// inside the condition names it.
    fn condition_expression(&mut self) -> Result<Expr, Diagnostic> {
        self.open_closers.push(Closer::Block);
        let cond = self.expression();
        self.open_closers.pop();
        cond
    }

    fn if_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::If, Expected::plain("`if`"))?;
        let mut branches = Vec::new();
        let cond = self.condition_expression()?;
        if self.peek().kind == TokenKind::Eof
            && let Some(diagnostic) = self.eof_condition_help(&cond)
        {
            return Err(diagnostic);
        }
        let body = self.block()?;
        branches.push((cond, body));
        let mut else_block = None;
        loop {
            if self.peek().kind != TokenKind::Else {
                break;
            }
            self.bump();
            if self.peek().kind == TokenKind::If {
                self.bump();
                let cond = self.condition_expression()?;
                if self.peek().kind == TokenKind::Eof
                    && let Some(diagnostic) = self.eof_condition_help(&cond)
                {
                    return Err(diagnostic);
                }
                let body = self.block()?;
                branches.push((cond, body));
            } else {
                else_block = Some(self.block()?);
                break;
            }
        }
        Ok(Stmt::If {
            branches,
            else_block,
        })
    }

    /// Parses an `if` used where a value is expected under the M2 edition
    /// (RFC 0007 REQ-001): `if cond { ... }`, any `else if cond { ... }`
    /// branches and an optional final `else { ... }` block. Whether the
    /// expression is used as a value or discarded is decided by its
    /// position, so the parser keeps the optional `else`.
    pub(super) fn if_expression(
        &mut self,
        location: Location,
        start: usize,
    ) -> Result<Expr, Diagnostic> {
        self.expect(&TokenKind::If, Expected::plain("`if`"))?;
        let mut branches = Vec::new();
        let cond = self.condition_expression()?;
        if self.peek().kind == TokenKind::Eof
            && let Some(diagnostic) = self.eof_condition_help(&cond)
        {
            return Err(diagnostic);
        }
        let body = self.block()?;
        branches.push((cond, body));
        let mut else_block = None;
        loop {
            if self.peek().kind != TokenKind::Else {
                break;
            }
            self.bump();
            if self.peek().kind == TokenKind::If {
                self.bump();
                let cond = self.condition_expression()?;
                if self.peek().kind == TokenKind::Eof
                    && let Some(diagnostic) = self.eof_condition_help(&cond)
                {
                    return Err(diagnostic);
                }
                let body = self.block()?;
                branches.push((cond, body));
            } else {
                else_block = Some(Box::new(self.block()?));
                break;
            }
        }
        Ok(Expr {
            kind: ExprKind::If {
                branches,
                else_block,
            },
            location,
            span: Span::new(start, self.last_end()),
        })
    }

    fn while_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::While, Expected::plain("`while`"))?;
        let cond = self.condition_expression()?;
        if self.peek().kind == TokenKind::Eof
            && let Some(diagnostic) = self.eof_condition_help(&cond)
        {
            return Err(diagnostic);
        }
        let body = self.block()?;
        Ok(Stmt::While { cond, body })
    }

    fn loop_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::Loop, Expected::plain("`loop`"))?;
        let body = self.block()?;
        Ok(Stmt::Loop { body })
    }

    fn return_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Return, Expected::plain("`return`"))?;
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
            return Ok(Stmt::Return {
                kw_loc,
                value: None,
            });
        }
        if self.peek().kind == TokenKind::RBrace {
            // The M1 edition lets a semicolon be omitted directly before the
            // closing brace; the M2 edition requires it on every simple
            // statement (RFC 0007 REQ-003).
            if self.edition == Edition::M1 {
                return Ok(Stmt::Return {
                    kw_loc,
                    value: None,
                });
            }
            return Err(self.missing_statement_semicolon("return"));
        }
        // The value of a `return` supplies the function's result itself, so
        // an end-of-file completion inside it closes the body without adding
        // a separate tail value.
        self.open_closers.push(Closer::ReturnValue);
        if self.peek().kind == TokenKind::Eof {
            let diagnostic = self.return_keyword_eof();
            self.open_closers.pop();
            return Err(diagnostic);
        }
        let return_requirement = match self.function_return_type {
            Some(Type::Int) if self.function_returns_value => Some(HType::Int),
            Some(Type::Bool) if self.function_returns_value => Some(HType::Bool),
            _ => None,
        };
        if let Some(required) = return_requirement {
            self.constraints.push(Constraint {
                required: Some(required),
                origin: ConstraintOrigin::ReturnValue,
            });
        }
        let value = match self.expression() {
            Ok(value) => value,
            Err(diagnostic) => {
                if return_requirement.is_some() {
                    self.constraints.pop();
                }
                self.open_closers.pop();
                return Err(diagnostic);
            }
        };
        if return_requirement.is_some() {
            self.constraints.pop();
        }
        if self.peek().kind == TokenKind::Eof {
            let diagnostic = self.return_semicolon_eof(&value);
            self.open_closers.pop();
            return Err(diagnostic);
        }
        let end = self.end_simple_statement("return");
        self.open_closers.pop();
        end?;
        Ok(Stmt::Return {
            kw_loc,
            value: Some(value),
        })
    }

    /// Parses an explicit `discard expr;` statement of the M2 edition
    /// (RFC 0007 REQ-002): the expression's value is evaluated and dropped on
    /// purpose. The statement is a simple statement, so it ends with `;`
    /// even directly before `}` (REQ-003).
    fn discard_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.peek().location;
        self.bump();
        // While the expression is parsed, the statement's `;` is still owed,
        // so an end-of-file error inside it names the statement form.
        self.open_closers.push(Closer::Semicolon);
        if self.peek().kind == TokenKind::Eof {
            // The statement's own `;` leaves the stack before the completion
            // is built, so the helper names the expression and `;` once and
            // the open blocks still close with `}`. No mechanical append is
            // recorded: appending `; }` to `discard` would still be empty.
            self.open_closers.pop();
            return Err(self.discard_expression_eof());
        }
        if matches!(self.peek().kind, TokenKind::Semicolon | TokenKind::RBrace) {
            let token = self.peek().clone();
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                token.location,
                format!(
                    "expected an expression after `discard`, found {}",
                    describe(&token.kind)
                ),
                "the grammar of Reef does not allow this token here.",
                "write an expression after `discard`, such as `discard f();`, or remove the `discard` statement.",
            ));
        }
        let expr = self.expression();
        self.open_closers.pop();
        let expr = expr?;
        if self.peek().kind == TokenKind::Eof {
            return Err(self.unexpected(Expected::naming(
                "`;` after the `discard` statement",
                NamedCloser::Semicolon,
            )));
        }
        self.end_simple_statement("discard")?;
        Ok(Stmt::Discard { kw_loc, expr })
    }

    /// Whether the current token is the reserved word `discard` under the M2
    /// edition: an identifier whose spelling is `discard`, in a block
    /// statement position. The M1 edition keeps `discard` an ordinary
    /// identifier.
    fn at_m2_discard(&self) -> bool {
        self.edition == Edition::M2
            && matches!(&self.peek().kind, TokenKind::Ident(name) if name == "discard")
    }

    fn break_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Break, Expected::plain("`break`"))?;
        self.end_simple_statement("break")?;
        Ok(Stmt::Break { kw_loc })
    }

    fn continue_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Continue, Expected::plain("`continue`"))?;
        self.end_simple_statement("continue")?;
        Ok(Stmt::Continue { kw_loc })
    }

    /// Accepts the `;` that ends `return`, `break`, or `continue`. The M1
    /// edition also accepts an omitted semicolon directly before `}`; the M2
    /// edition requires the semicolon there too (RFC 0007 REQ-003).
    fn end_simple_statement(&mut self, keyword: &str) -> Result<(), Diagnostic> {
        match self.peek().kind {
            TokenKind::Semicolon => {
                self.bump();
                Ok(())
            }
            TokenKind::RBrace if self.edition == Edition::M1 => Ok(()),
            TokenKind::RBrace => Err(self.missing_statement_semicolon(keyword)),
            _ => Err(self.unexpected(Expected::naming("`;`", NamedCloser::Semicolon))),
        }
    }

    /// The M2 diagnostic for a `return`, `break` or `continue` whose
    /// semicolon is omitted directly before `}`: the closing brace must
    /// follow the `;` the M2 semicolon rule requires.
    fn missing_statement_semicolon(&self, keyword: &str) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `;`, found `}`",
            "the grammar of Reef does not allow this token here.",
            format!(
                "write `;` after the `{keyword}` before the closing `}}`; the M2 edition requires a semicolon on every simple statement."
            ),
        )
    }
}
