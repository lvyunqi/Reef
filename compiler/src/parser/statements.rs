//! Statement and block parsing for the parser.
//!
//! Blocks, bindings, assignments, control flow and simple statements live
//! here; expression parsing calls back into these methods through
//! `pub(super)` visibility.

use super::*;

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
            // A value-returning function needs a tail value in the block;
            // a main that declared parameters or a return type still needs
            // the removal.
            if self.function_main_has_parameters || self.function_main_has_return_type {
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                        self.main_signature_removal()
                    ),
                ));
            }
            if self.function_returns_value {
                let (declared, sample) = self.declared_tail_names();
                if self.function_block_depth == 0 {
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `{` to start a block, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        format!(
                            "write `{{ {sample} }}` to start the block and give the function a tail value of type `{declared}`."
                        ),
                    ));
                }
                // A block nested in a value-returning body (the body of an
                // `if`, `while`, `loop` or `else`) still owes its own
                // `{ }`, every inner block's closer, the function's tail
                // value and the function body's `}`.
                let inner = self.function_block_depth as usize - 1;
                let inner_text = if inner == 0 {
                    String::new()
                } else if inner == 1 {
                    ", close the inner block with `}`".to_string()
                } else {
                    format!(", close {inner} inner blocks with {}", close_braces(inner))
                };
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "write `{{ }}` for the block{inner_text}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                    ),
                ));
            }
            return Err(
                self.unexpected_with(Expected::plain("`{` to start a block"), &[Closer::Brace])
            );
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
                TokenKind::Eof => {
                    // A `main` that already declared parameters or a return
                    // type cannot be completed into a legal program by
                    // closing its body: the checker reports E1006. Name the
                    // removal instead.
                    if self.function_main_has_parameters || self.function_main_has_return_type {
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected `}` to close the block, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            format!(
                                "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                                self.main_signature_removal()
                            ),
                        ));
                    }
                    // A value-returning function body with no tail value at
                    // all would force E1107 if closed as is: name the tail
                    // value and the closer. A nested block also needs its
                    // own closer before the function's tail.
                    if self.function_returns_value {
                        let (declared, sample) = self.declared_tail_names();
                        let inner = self.function_block_depth.saturating_sub(1) as usize;
                        if inner > 0 {
                            return Err(Diagnostic::new(
                                codes::E0201,
                                self.peek().location,
                                "expected `}` to close the block, found end of file",
                                "the grammar of Reef does not allow this token here.",
                                format!(
                                    "close the inner block{} with {}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`.",
                                    if inner == 1 { "" } else { "s" },
                                    close_braces(inner)
                                ),
                            ));
                        }
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected `}` to close the block, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            format!(
                                "write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`, or write `return {sample};` and close the block with `}}`."
                            ),
                        ));
                    }
                    return Err(self.unexpected(Expected::naming(
                        "`}` to close the block",
                        NamedCloser::Brace,
                    )));
                }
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
                TokenKind::If => statements.push(self.if_statement()?),
                TokenKind::While => statements.push(self.while_statement()?),
                TokenKind::Loop => statements.push(self.loop_statement()?),
                TokenKind::Return => statements.push(self.return_statement()?),
                TokenKind::Break => statements.push(self.break_statement()?),
                TokenKind::Continue => statements.push(self.continue_statement()?),
                TokenKind::LBrace => {
                    let nested = self.block()?;
                    statements.push(Stmt::Block(nested));
                }
                TokenKind::Ident(_) if self.peek_at(1).kind == TokenKind::Eq => {
                    statements.push(self.assignment_statement()?);
                }
                _ => {
                    // A block-level expression that starts as a `print` or a
                    // call is a statement candidate; one that starts any
                    // other way is the block's tail value. Recording which
                    // one is being parsed lets an end-of-file error inside
                    // it still name the statement's `;` and the function's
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
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                        match &expr.kind {
                            ExprKind::Call { .. } | ExprKind::Print { .. } => {
                                statements.push(Stmt::Expr { expr });
                            }
                            _ => return Err(expression_statement(&expr)),
                        }
                    } else if self.peek().kind == TokenKind::RBrace {
                        tail = Some(expr);
                        self.bump();
                        break;
                    } else if self.peek().kind == TokenKind::Eof {
                        // The block is a function body ending at EOF. A value
                        // tail is legal only in a function that declares a
                        // return type; otherwise appending `}` leaves a
                        // value in a unit function (E1101) and appending `;`
                        // to a call is only valid for a call. The help is a complete edit that
                        // passes the
                        // checker and never repeats a closer.
                        let what = "`;` after the statement or `}` to close the block";
                        let help = self.eof_value_tail_help(&expr);
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            format!("expected {what}, found end of file"),
                            "the grammar of Reef does not allow this token here.",
                            help,
                        ));
                    } else {
                        return Err(self.unexpected(Expected::alternative(
                            "`;` after the statement or `}` to close the block",
                        )));
                    }
                }
            }
        }
        Ok(Block {
            location,
            statements,
            tail,
        })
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
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a variable name after `let`, found end of file",
                "the grammar of Reef does not allow this token here.",
                self.eof_help(
                    Expected::plain(""),
                    "write a variable name, `=`, an initializer and `;` for this `let`",
                    &[],
                ),
            ));
        }
        let (name, name_loc) = self.identifier(Expected::plain("a variable name after `let`"))?;
        let ty = if self.peek().kind == TokenKind::Colon {
            self.bump();
            if self.peek().kind == TokenKind::Eof {
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected a type, `Int` or `Bool`, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help(
                        Expected::plain(""),
                        "write a type, `=`, an initializer and `;` for this `let`",
                        &[],
                    ),
                ));
            }
            Some(self.type_name()?)
        } else {
            None
        };
        if self.peek().kind != TokenKind::Eq {
            return Err(self.let_equals_expected());
        }
        self.bump();
        // While the initializer is parsed, its closing `;` is owed, so an
        // end-of-file error inside it lists `;` before the enclosing `}`
        // (`fn main() { let n = (1` needs `);}`).
        self.open_closers.push(Closer::Semicolon);
        let initializer_requirement = ty.map(|annotation| match annotation {
            Type::Int => HType::Int,
            Type::Bool => HType::Bool,
        });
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
        if self.peek().kind == TokenKind::Eof {
            if let Some(annotation) = ty {
                let mismatch = matches!(
                    (self.static_type(&init), annotation),
                    (Some(HType::Int), Type::Bool) | (Some(HType::Bool), Type::Int)
                );
                if mismatch {
                    let declared = match annotation {
                        Type::Int => "Int",
                        Type::Bool => "Bool",
                    };
                    let sample = match annotation {
                        Type::Int => "0",
                        Type::Bool => "false",
                    };
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `;` after the `let` initializer, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        self.eof_help(Expected::plain(""),
                            &format!(
                                "replace the initializer with a value of type `{declared}` (such as `{sample}`) and write `;` after the `let` initializer"
                            ),
                            &[],
                        ),
                    ));
                }
            }
            // A unit initializer (a `print` or a call that returns nothing)
            // cannot initialize a binding: move it to a statement and give
            // the binding a value.
            if matches!(self.static_type(&init), Some(HType::Unit)) {
                let (declared, sample) = match ty {
                    Some(Type::Int) => ("Int", "0"),
                    Some(Type::Bool) => ("Bool", "false"),
                    _ => ("Int", "0"),
                };
                let suffix = match value_kind(&init) {
                    ExprKind::Print { .. } => format!(
                        "write `;` after the `print` statement, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    ),
                    ExprKind::Call { .. } => format!(
                        "write `;` after the call, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    ),
                    _ => format!(
                        "replace the initializer with a value of type `{declared}` (such as `{sample}`)"
                    ),
                };
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `;` after the `let` initializer, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help(Expected::plain(""), &suffix, &[]),
                ));
            }
        }
        self.expect(
            &TokenKind::Semicolon,
            Expected::naming("`;` after the `let` initializer", NamedCloser::Semicolon),
        )?;
        // The initializer is parsed before the new name exists (REQ-023), so
        // register the binding now; the enclosing block restores the
        // previous scope when it ends.
        if let Some(binding_type) = ty
            .map(|annotation| match annotation {
                Type::Int => HType::Int,
                Type::Bool => HType::Bool,
            })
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

    /// E0201 for a `let` whose name (and optional type) is followed by
    /// something other than `=`: M1 requires an initializer, so adding only
    /// `=` would leave an empty initializer. At the end of the
    /// file the help also names the `;` and every still-open block closer
    /// (REQ-072).
    fn let_equals_expected(&mut self) -> Diagnostic {
        let token = self.peek().clone();
        let help = if token.kind == TokenKind::Eof {
            // At the end of the file the missing `=` is not the only thing the
            // reader has to add: the initializer and its `;` are still owed,
            // and every block opened before this `let` still needs its `}`.
            // Leaving those out sends the reader back for another E0201
            // (REQ-072).
            // The `;` is asked for in the sentence itself, so the owed list
            // carries only the blocks still open around this `let`.
            self.eof_help(
                Expected::plain(""),
                "write `=` and an initializer, then `;` for this `let`",
                &[],
            )
        } else {
            "write `=` and an initializer here; a `let` binding must have a value, or remove the declaration."
                .to_string()
        };
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!(
                "expected `=` after the variable name, found {}",
                describe(&token.kind)
            ),
            "the grammar of Reef does not allow this token here.",
            help,
        )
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
            TokenKind::Eof if !self.function_is_main => Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a type, `Int` or `Bool`, found end of file",
                "the grammar of Reef does not allow this token here.",
                "write `Int { 0 }` or `Bool { true }` after `->` at the end of the file to name the declared return type with a matching body, or remove the whole `->` return type and write `{ }` for the body."
                    .to_string(),
            )),
            _ => {
                let token = self.peek().clone();
                Err(Diagnostic::new(
                    codes::E0201,
                    token.location,
                    format!(
                        "expected a type, `Int` or `Bool`, found {}",
                        describe(&token.kind)
                    ),
                    "the grammar of Reef does not allow this token here.",
                    "write `Int` or `Bool` after `->`, or remove the whole `->` return type; `()` is written by omitting it.",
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
        self.expect(
            &TokenKind::Semicolon,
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
            // Semicolon omitted directly before the closing brace.
            return Ok(Stmt::Return {
                kw_loc,
                value: None,
            });
        }
        // The value of a `return` supplies the function's result itself, so
        // an end-of-file completion inside it closes the body without adding
        // a separate tail value.
        self.open_closers.push(Closer::ReturnValue);
        if self.peek().kind == TokenKind::Eof {
            let location = self.peek().location;
            let ordinary = if self.function_returns_value {
                // A bare `return;` in a function that declares a return type
                // leaves E1107; the help must name a value of the declared
                // type instead.
                "write a value followed by `;` after `return`, because this function declares a return type"
            } else {
                "write `;` after `return` for a bare return, or a value followed by `;` only in a function that declares a return type"
            };
            let help = self.eof_help(Expected::plain(""), ordinary, &[]);
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                location,
                "expected an expression, found end of file",
                "the grammar of Reef does not allow this token here.",
                help,
            ));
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
            let tail = self.after_return_value_eof(&value);
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `;`, found end of file",
                "the grammar of Reef does not allow this token here.",
                tail,
            ));
        }
        let end = self.end_simple_statement();
        self.open_closers.pop();
        end?;
        Ok(Stmt::Return {
            kw_loc,
            value: Some(value),
        })
    }

    fn break_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Break, Expected::plain("`break`"))?;
        self.end_simple_statement()?;
        Ok(Stmt::Break { kw_loc })
    }

    fn continue_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Continue, Expected::plain("`continue`"))?;
        self.end_simple_statement()?;
        Ok(Stmt::Continue { kw_loc })
    }

    /// Accepts the `;` that ends `return`, `break`, or `continue`, or the
    /// omitted semicolon directly before `}`.
    fn end_simple_statement(&mut self) -> Result<(), Diagnostic> {
        match self.peek().kind {
            TokenKind::Semicolon => {
                self.bump();
                Ok(())
            }
            TokenKind::RBrace => Ok(()),
            _ => Err(self.unexpected(Expected::naming("`;`", NamedCloser::Semicolon))),
        }
    }
}
