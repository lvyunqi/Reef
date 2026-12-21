//! Recursive-descent parser: tokens to the abstract syntax tree.
//!
//! The grammar is specified in `docs/spec/grammar.md`. Parsing stops at the
//! first syntax error and reports it as a [`Diagnostic`]. The parser does not
//! resolve names or types; it only checks the shape of the program.

use crate::ast::{BinOp, Block, Expr, ExprKind, Function, Param, Program, Stmt, Type, UnOp};
use crate::diag::{Diagnostic, Location, codes};
use crate::lexer::{Token, TokenKind, describe};

/// Parses a token stream that ends with [`TokenKind::Eof`].
pub fn parse(tokens: &[Token]) -> Result<Program, Diagnostic> {
    let mut parser = Parser {
        tokens,
        position: 0,
    };
    parser.program()
}

struct Parser<'a> {
    tokens: &'a [Token],
    position: usize,
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        &self.tokens[self.position.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.position + offset).min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> &Token {
        let index = self.position.min(self.tokens.len() - 1);
        if self.position < self.tokens.len() - 1 {
            self.position += 1;
        }
        &self.tokens[index]
    }

    /// Reports `expected <what>` at the current token.
    fn unexpected(&self, what: &str) -> Diagnostic {
        let token = self.peek();
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!("expected {what}, found {}", describe(&token.kind)),
            "the grammar of Reef does not allow this token here.",
            format!("write {what} at this position, or remove the unexpected token."),
        )
    }

    /// Consumes a token of `kind`, or reports `expected <what>` at the current
    /// token.
    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Location, Diagnostic> {
        if &self.peek().kind == kind {
            let location = self.peek().location;
            self.bump();
            Ok(location)
        } else {
            Err(self.unexpected(what))
        }
    }

    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut functions = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            if self.peek().kind != TokenKind::Fn {
                return Err(self.unexpected("a function definition starting with `fn`"));
            }
            functions.push(self.function()?);
        }
        Ok(Program { functions })
    }

    fn function(&mut self) -> Result<Function, Diagnostic> {
        self.expect(&TokenKind::Fn, "`fn`")?;
        // `print` is a keyword, but declaring `fn print` is a semantic error
        // (E1003 at the name), not a syntax error, so accept it here.
        let (name, name_loc) = match self.identifier("a function name") {
            Ok(named) => named,
            Err(_) if self.peek().kind == TokenKind::Print => {
                let location = self.peek().location;
                self.bump();
                ("print".to_string(), location)
            }
            Err(diagnostic) => return Err(diagnostic),
        };
        self.expect(&TokenKind::LParen, "`(` after the function name")?;
        let mut params = Vec::new();
        if self.peek().kind != TokenKind::RParen {
            loop {
                let (param_name, param_loc) = self.identifier("a parameter name")?;
                self.expect(&TokenKind::Colon, "`:` after the parameter name")?;
                let ty = self.type_name()?;
                params.push(Param {
                    name: param_name,
                    name_loc: param_loc,
                    ty,
                });
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)` after the parameter list")?;
        let return_type = if self.peek().kind == TokenKind::Arrow {
            self.bump();
            Some(self.type_name()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(Function {
            name,
            name_loc,
            params,
            return_type,
            body,
        })
    }

    fn type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            _ => Err(self.unexpected("a type, `Int` or `Bool`")),
        }
    }

    fn identifier(&mut self, what: &str) -> Result<(String, Location), Diagnostic> {
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                let location = self.peek().location;
                self.bump();
                Ok((name, location))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    fn block(&mut self) -> Result<Block, Diagnostic> {
        let location = self.expect(&TokenKind::LBrace, "`{` to start a block")?;
        let mut statements = Vec::new();
        let mut tail = None;
        loop {
            match &self.peek().kind {
                TokenKind::RBrace => {
                    self.bump();
                    break;
                }
                TokenKind::Eof => return Err(self.unexpected("`}` to close the block")),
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
                    let expr = self.expression()?;
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                        match &expr.kind {
                            ExprKind::Call { .. } | ExprKind::Print { .. } => {
                                statements.push(Stmt::Expr { expr });
                            }
                            _ => {
                                return Err(Diagnostic::new(
                                    codes::E0202,
                                    expr.location,
                                    "only a call may be used as an expression statement",
                                    "in Reef an expression statement must be a call to a function or to `print`, because other expressions have no effect.",
                                    "assign the value to a variable, use it as the block's tail expression, or remove the statement.",
                                ));
                            }
                        }
                    } else if self.peek().kind == TokenKind::RBrace {
                        tail = Some(expr);
                        self.bump();
                        break;
                    } else {
                        return Err(
                            self.unexpected("`;` after the statement or `}` to close the block")
                        );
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
        let location = self.expect(&TokenKind::Let, "`let`")?;
        let mutable = if self.peek().kind == TokenKind::Mut {
            self.bump();
            true
        } else {
            false
        };
        let (name, name_loc) = self.identifier("a variable name after `let`")?;
        let ty = if self.peek().kind == TokenKind::Colon {
            self.bump();
            Some(self.type_name()?)
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "`=` after the variable name")?;
        let init = self.expression()?;
        self.expect(&TokenKind::Semicolon, "`;` after the `let` initializer")?;
        Ok(Stmt::Let {
            location,
            name,
            name_loc,
            mutable,
            ty,
            init,
        })
    }

    fn assignment_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let (name, name_loc) = self.identifier("an assignment target")?;
        self.expect(&TokenKind::Eq, "`=` after the assignment target")?;
        let value = self.expression()?;
        self.expect(&TokenKind::Semicolon, "`;` after the assignment")?;
        Ok(Stmt::Assign {
            name,
            name_loc,
            value,
        })
    }

    fn if_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::If, "`if`")?;
        let mut branches = Vec::new();
        let cond = self.expression()?;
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
                let cond = self.expression()?;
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
        self.expect(&TokenKind::While, "`while`")?;
        let cond = self.expression()?;
        let body = self.block()?;
        Ok(Stmt::While { cond, body })
    }

    fn loop_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::Loop, "`loop`")?;
        let body = self.block()?;
        Ok(Stmt::Loop { body })
    }

    fn return_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Return, "`return`")?;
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
        let value = self.expression()?;
        self.end_simple_statement()?;
        Ok(Stmt::Return {
            kw_loc,
            value: Some(value),
        })
    }

    fn break_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Break, "`break`")?;
        self.end_simple_statement()?;
        Ok(Stmt::Break { kw_loc })
    }

    fn continue_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Continue, "`continue`")?;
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
            _ => Err(self.unexpected("`;`")),
        }
    }

    fn expression(&mut self) -> Result<Expr, Diagnostic> {
        self.binary(1)
    }

    /// Precedence climbing over the binary operators. `min_precedence` is 1
    /// for `||` through 5 for the multiplicative operators.
    fn binary(&mut self, min_precedence: u8) -> Result<Expr, Diagnostic> {
        let mut lhs = self.unary()?;
        loop {
            let Some((op, precedence)) = binary_operator(&self.peek().kind) else {
                break;
            };
            if precedence < min_precedence {
                break;
            }
            let op_loc = self.peek().location;
            self.bump();
            let rhs = self.binary(precedence + 1)?;
            let location = lhs.location;
            lhs = Expr {
                location,
                kind: ExprKind::Binary {
                    op,
                    op_loc,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
        }
        Ok(lhs)
    }

    /// Parses a run of prefix operators and its operand.
    ///
    /// The operators are collected in a loop instead of recursing, so a long
    /// chain such as `!!!!...` consumes no parser stack per operator. The
    /// resulting tree is the same one a recursive descent would build.
    fn unary(&mut self) -> Result<Expr, Diagnostic> {
        let mut operators = Vec::new();
        loop {
            let (op, op_loc) = match self.peek().kind {
                TokenKind::Minus => (UnOp::Neg, self.peek().location),
                TokenKind::Bang => (UnOp::Not, self.peek().location),
                _ => break,
            };
            self.bump();
            operators.push((op, op_loc));
        }
        let mut expr = self.primary()?;
        for (op, op_loc) in operators.into_iter().rev() {
            expr = Expr {
                location: op_loc,
                kind: ExprKind::Unary {
                    op,
                    op_loc,
                    operand: Box::new(expr),
                },
            };
        }
        Ok(expr)
    }

    fn primary(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek().clone();
        let location = token.location;
        match token.kind {
            TokenKind::IntLit(value) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Int(value),
                    location,
                })
            }
            TokenKind::True => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Bool(true),
                    location,
                })
            }
            TokenKind::False => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Bool(false),
                    location,
                })
            }
            TokenKind::StrLit(bytes) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::Str(bytes),
                    location,
                })
            }
            TokenKind::Print => {
                self.bump();
                self.expect(&TokenKind::LParen, "`(` after `print`")?;
                let args = self.arguments()?;
                Ok(Expr {
                    kind: ExprKind::Print {
                        kw_loc: location,
                        args,
                    },
                    location,
                })
            }
            TokenKind::Ident(name) => {
                self.bump();
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let args = self.arguments()?;
                    Ok(Expr {
                        location,
                        kind: ExprKind::Call {
                            name,
                            callee_loc: location,
                            args,
                        },
                    })
                } else {
                    Ok(Expr {
                        location,
                        kind: ExprKind::Var {
                            name,
                            name_loc: location,
                        },
                    })
                }
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.expression()?;
                self.expect(
                    &TokenKind::RParen,
                    "`)` to close the parenthesised expression",
                )?;
                Ok(Expr {
                    location,
                    kind: ExprKind::Paren(Box::new(inner)),
                })
            }
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// Parses the argument list of a call after its opening `(` and consumes
    /// the closing `)`.
    fn arguments(&mut self) -> Result<Vec<Expr>, Diagnostic> {
        let mut args = Vec::new();
        if self.peek().kind == TokenKind::RParen {
            self.bump();
            return Ok(args);
        }
        loop {
            args.push(self.expression()?);
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                }
                TokenKind::RParen => {
                    self.bump();
                    break;
                }
                _ => return Err(self.unexpected("`,` or `)` after an argument")),
            }
        }
        Ok(args)
    }
}

/// Returns the binary operator for a token and its precedence level, where a
/// higher number binds tighter.
fn binary_operator(kind: &TokenKind) -> Option<(BinOp, u8)> {
    let (op, precedence) = match kind {
        TokenKind::OrOr => (BinOp::Or, 1),
        TokenKind::AndAnd => (BinOp::And, 2),
        TokenKind::EqEq => (BinOp::Eq, 3),
        TokenKind::NotEq => (BinOp::Ne, 3),
        TokenKind::Lt => (BinOp::Lt, 3),
        TokenKind::Le => (BinOp::Le, 3),
        TokenKind::Gt => (BinOp::Gt, 3),
        TokenKind::Ge => (BinOp::Ge, 3),
        TokenKind::Plus => (BinOp::Add, 4),
        TokenKind::Minus => (BinOp::Sub, 4),
        TokenKind::Star => (BinOp::Mul, 5),
        TokenKind::Slash => (BinOp::Div, 5),
        TokenKind::Percent => (BinOp::Rem, 5),
        _ => return None,
    };
    Some((op, precedence))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_ok(source: &str) -> Program {
        let tokens = lex(source).expect("source should lex");
        parse(&tokens).expect("source should parse")
    }

    fn parse_err(source: &str) -> Diagnostic {
        let tokens = lex(source).expect("source should lex");
        parse(&tokens).expect_err("source should fail to parse")
    }

    /// Renders an expression as a fully parenthesised string so tests can
    /// assert on precedence and associativity without matching tree shapes.
    fn show(expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::Int(v) => v.to_string(),
            ExprKind::Bool(v) => v.to_string(),
            ExprKind::Str(bytes) => format!("{:?}", String::from_utf8_lossy(bytes)),
            ExprKind::Var { name, .. } => name.clone(),
            ExprKind::Call { name, args, .. } => {
                let shown: Vec<String> = args.iter().map(show).collect();
                format!("{name}({})", shown.join(","))
            }
            ExprKind::Print { args, .. } => {
                let shown: Vec<String> = args.iter().map(show).collect();
                format!("print({})", shown.join(","))
            }
            ExprKind::Unary { op, operand, .. } => {
                let symbol = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                };
                format!("({symbol}{})", show(operand))
            }
            ExprKind::Binary { op, lhs, rhs, .. } => {
                format!("({} {} {})", show(lhs), op.symbol(), show(rhs))
            }
            ExprKind::Paren(inner) => show(inner),
        }
    }

    fn tail(source: &str) -> String {
        let program = parse_ok(source);
        let body = &program.functions[0].body;
        show(body.tail.as_ref().expect("function should have a tail"))
    }

    // A long prefix-operator chain is parsed without consuming parser stack per
    // operator: the operators are collected in a loop and wrapped afterwards.
    #[test]
    fn long_unary_chain_is_parsed_iteratively() {
        let depth = 5_000;
        let source = format!("fn main() {{ let x = {}true; }}", "!".repeat(depth));
        let program = parse_ok(&source);
        let body = &program.functions[0].body;
        let mut expr = match &body.statements[0] {
            Stmt::Let { init, .. } => Some(init),
            other => panic!("unexpected statement: {other:?}"),
        };
        // Every operator keeps its own location, so the operators of a chain
        // occupy consecutive columns starting at the first `!`.
        let mut columns = Vec::new();
        while let Some(current) = expr {
            match &current.kind {
                ExprKind::Unary { op, operand, .. } => {
                    assert_eq!(*op, UnOp::Not);
                    columns.push(current.location.column);
                    expr = Some(operand);
                }
                ExprKind::Bool(value) => {
                    assert!(*value);
                    expr = None;
                }
                other => panic!("unexpected expression: {other:?}"),
            }
        }
        assert_eq!(columns.len(), depth);
        // The source reads `fn main() { let x = ...`, so the first `!` is
        // at column 21.
        assert_eq!(columns.first().copied(), Some(21));
        let last = 21 + u32::try_from(depth).expect("depth fits in a column") - 1;
        assert_eq!(columns.last().copied(), Some(last));
    }

    // Mixed prefix operators keep their source order: the last one is the
    // innermost, and each expression is located at its own operator.
    #[test]
    fn mixed_unary_chain_keeps_order_and_locations() {
        let program = parse_ok("fn main() { let x = !-!true; }");
        let body = &program.functions[0].body;
        let init = match &body.statements[0] {
            Stmt::Let { init, .. } => init,
            other => panic!("unexpected statement: {other:?}"),
        };
        assert_eq!(init.location, Location::new(1, 21));
        let ExprKind::Unary {
            op: UnOp::Not,
            operand,
            ..
        } = &init.kind
        else {
            panic!("outermost operator should be `!`");
        };
        assert_eq!(operand.location, Location::new(1, 22));
        let ExprKind::Unary {
            op: UnOp::Neg,
            operand,
            ..
        } = &operand.kind
        else {
            panic!("second operator should be `-`");
        };
        assert_eq!(operand.location, Location::new(1, 23));
        let ExprKind::Unary {
            op: UnOp::Not,
            operand,
            ..
        } = &operand.kind
        else {
            panic!("innermost operator should be `!`");
        };
        assert!(matches!(operand.kind, ExprKind::Bool(true)));
    }

    #[test]
    fn nested_function_is_rejected() {
        let d = parse_err("fn main() {\n    fn inner() {}\n}\n");
        assert_eq!(d.code, codes::E0203);
        assert_eq!(d.location, Location::new(2, 5));
        // Deep inside a nested block, too.
        let d = parse_err("fn main() {\n    if true {\n        fn inner() {}\n    }\n}\n");
        assert_eq!(d.code, codes::E0203);
        assert_eq!(d.location, Location::new(3, 9));
    }

    #[test]
    fn semicolon_rules() {
        // `return`, `break`, and `continue` may omit `;` directly before `}`.
        assert!(parse(&lex("fn f() -> Int { return 1 }").unwrap()).is_ok());
        assert!(parse(&lex("fn f() -> Int { return 1; }").unwrap()).is_ok());
        assert!(parse(&lex("fn f() { loop { break } }").unwrap()).is_ok());
        assert!(parse(&lex("fn f() { loop { continue } }").unwrap()).is_ok());
        assert!(parse(&lex("fn f() { return }").unwrap()).is_ok());
        // `let` must keep its semicolon even before `}`.
        let d = parse_err("fn main() { let x = 1 }");
        assert_eq!(d.code, codes::E0201);
        // E0201 is reported at the unexpected token, which here is the `}`.
        assert_eq!(d.location, Location::new(1, 23));
        // `return` without `;` followed by another statement is an error.
        let d = parse_err("fn f() -> Int { return 1 let x = 2; }");
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.location, Location::new(1, 26));
        // Missing `;` after `break` in the middle of a block.
        let d = parse_err("fn f() { loop { break x = 1; } }");
        assert_eq!(d.code, codes::E0201);
        // Reported at the `x`, the token where the `;` was expected.
        assert_eq!(d.location, Location::new(1, 23));
    }

    #[test]
    fn assignment_is_a_statement() {
        let program = parse_ok("fn main() { let mut x = 1; x = 2; }");
        let statements = &program.functions[0].body.statements;
        assert!(matches!(statements[0], Stmt::Let { mutable: true, .. }));
        assert!(matches!(&statements[1], Stmt::Assign { name, .. } if name == "x"));
        // Assignment is not an expression: `=` inside an expression is a
        // syntax error at the `=`.
        let d = parse_err("fn main() { let x = (y = 2); }");
        assert_eq!(d.code, codes::E0201);
        // Reported at the offending `=`, the token the grammar does not allow.
        assert_eq!(d.location, Location::new(1, 24));
        let d = parse_err("fn main() { let x = 1 = 2; }");
        assert_eq!(d.code, codes::E0201);
        // Also at the `=`, not at the `1` before it.
        assert_eq!(d.location, Location::new(1, 23));
        // `==` is not an assignment.
        assert!(parse(&lex("fn main() { let x = 1 == 2; }").unwrap()).is_ok());
    }

    #[test]
    fn expression_statements() {
        assert!(parse(&lex("fn main() { f(); print(1); }").unwrap()).is_ok());
        let d = parse_err("fn main() { 1 + 2; }");
        assert_eq!(d.code, codes::E0202);
        // E0202 is reported at the first token of the expression.
        assert_eq!(d.location, Location::new(1, 13));
        let d = parse_err("fn main() { x; }");
        assert_eq!(d.code, codes::E0202);
        let d = parse_err("fn main() { (f()); }");
        assert_eq!(d.code, codes::E0202);
        assert_eq!(d.location, Location::new(1, 13));
        // A call without a semicolon is a tail expression, not a statement.
        let program = parse_ok("fn main() { f() }");
        assert!(program.functions[0].body.statements.is_empty());
        assert!(program.functions[0].body.tail.is_some());
    }

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(tail("fn f() -> Int { 1 + 2 * 3 }"), "(1 + (2 * 3))");
        assert_eq!(tail("fn f() -> Int { 1 * 2 + 3 }"), "((1 * 2) + 3)");
        assert_eq!(tail("fn f() -> Int { 1 - 2 - 3 }"), "((1 - 2) - 3)");
        assert_eq!(tail("fn f() -> Int { 8 / 4 / 2 }"), "((8 / 4) / 2)");
        assert_eq!(tail("fn f() -> Int { 1 + 2 % 3 }"), "(1 + (2 % 3))");
        assert_eq!(
            tail("fn f() -> Bool { 1 + 2 < 3 * 4 && true || false }"),
            // `show` parenthesises every binary expression, including the top.
            "((((1 + 2) < (3 * 4)) && true) || false)"
        );
        assert_eq!(
            tail("fn f() -> Bool { true || false && false }"),
            "(true || (false && false))"
        );
        assert_eq!(
            tail("fn f() -> Bool { 1 == 2 == false }"),
            "((1 == 2) == false)"
        );
        assert_eq!(tail("fn f() -> Int { -1 + 2 }"), "((-1) + 2)");
        assert_eq!(tail("fn f() -> Int { - - 1 }"), "(-(-1))");
        assert_eq!(
            tail("fn f() -> Bool { !true == false }"),
            "((!true) == false)"
        );
        assert_eq!(tail("fn f() -> Int { (1 + 2) * 3 }"), "((1 + 2) * 3)");
        assert_eq!(tail("fn f() -> Int { -1 * -2 }"), "((-1) * (-2))");
    }

    #[test]
    fn call_syntax() {
        let program =
            parse_ok("fn f(a: Int, b: Bool) -> Int { a }\nfn main() { f(1, true); f(); }");
        let main = &program.functions[1];
        assert_eq!(main.name, "main");
        let Stmt::Expr { expr } = &main.body.statements[0] else {
            panic!("expected a call statement");
        };
        let ExprKind::Call { name, args, .. } = &expr.kind else {
            panic!("expected a call");
        };
        assert_eq!(name, "f");
        assert_eq!(args.len(), 2);
        assert_eq!(show(&args[0]), "1");
        assert_eq!(show(&args[1]), "true");
        // Trailing comma and missing comma are rejected.
        let d = parse_err("fn main() { f(1,); }");
        assert_eq!(d.code, codes::E0201);
        let d = parse_err("fn main() { f(1 2); }");
        assert_eq!(d.code, codes::E0201);
        // Reported at the stray `2`, where `,` or `)` was expected.
        assert_eq!(d.location, Location::new(1, 17));
        // `print` needs parentheses too.
        let d = parse_err("fn main() { print; }");
        assert_eq!(d.code, codes::E0201);
        // A missing closing parenthesis is reported at the offending token.
        let d = parse_err("fn main() { f(1; }");
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.location, Location::new(1, 16));
        // Calls may nest.
        assert_eq!(tail("fn f() -> Int { g(h(1), 2) }"), "g(h(1),2)");
    }

    #[test]
    fn literals() {
        assert_eq!(tail("fn f() -> Int { 42 }"), "42");
        assert_eq!(tail("fn f() -> Bool { true }"), "true");
        assert_eq!(tail("fn f() -> Bool { false }"), "false");
        let program = parse_ok("fn main() { print(\"hi\", 1, true); }");
        let Stmt::Expr { expr } = &program.functions[0].body.statements[0] else {
            panic!("expected a print statement");
        };
        let ExprKind::Print { args, .. } = &expr.kind else {
            panic!("expected print");
        };
        assert_eq!(args.len(), 3);
        assert_eq!(show(&args[0]), "\"hi\"");
        // A string is not a value: it parses, and the type checker rejects it.
        assert!(parse(&lex("fn main() { let s = \"hi\"; }").unwrap()).is_ok());
        // `if` is a statement, never an expression.
        let d = parse_err("fn main() { let x = if true { 1 } else { 2 }; }");
        assert_eq!(d.code, codes::E0201);
        // Reported at the `if`, where an expression was expected.
        assert_eq!(d.location, Location::new(1, 21));
    }

    #[test]
    fn tail_expressions() {
        let program = parse_ok("fn f() -> Int { let x = 1; x + 1 }");
        let body = &program.functions[0].body;
        assert_eq!(body.statements.len(), 1);
        assert_eq!(show(body.tail.as_ref().unwrap()), "(x + 1)");
        // A block may be empty, and a block may end in a statement only.
        let program = parse_ok("fn f() { }");
        assert!(program.functions[0].body.tail.is_none());
        let program = parse_ok("fn f() { let x = 1; }");
        assert!(program.functions[0].body.tail.is_none());
        // `print` may be the tail; a call may be the tail.
        let program = parse_ok("fn f() { print(1) }");
        assert!(matches!(
            program.functions[0].body.tail.as_ref().unwrap().kind,
            ExprKind::Print { .. }
        ));
        // An expression followed by a statement is a syntax error.
        let d = parse_err("fn f() -> Int { x + 1 let y = 2; y }");
        assert_eq!(d.code, codes::E0201);
        // A bare block used as a statement is kept as a nested block.
        let program = parse_ok("fn main() { { let x = 1; } }");
        assert!(matches!(
            &program.functions[0].body.statements[0],
            Stmt::Block(_)
        ));
    }

    #[test]
    fn function_and_parameter_syntax() {
        let program = parse_ok(
            "fn a() {}\nfn b(x: Int, y: Bool) -> Bool { y }\nfn c() -> Int { 1 }\nfn main() { a(); b(1, true); }",
        );
        assert_eq!(program.functions.len(), 4);
        assert_eq!(program.functions[1].params.len(), 2);
        assert_eq!(program.functions[1].return_type, Some(Type::Bool));
        assert_eq!(program.functions[2].return_type, Some(Type::Int));
        assert_eq!(program.functions[0].return_type, None);
        let d = parse_err("fn f(a Int) {}");
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.location, Location::new(1, 8));
        let d = parse_err("fn f() -> { }");
        assert_eq!(d.code, codes::E0201);
        let d = parse_err("fn f() -> Int");
        assert_eq!(d.code, codes::E0201);
        let d = parse_err("let x = 1;");
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.location, Location::new(1, 1));
        // `else if` chains keep their order and the final `else`.
        let program = parse_ok("fn main() { if a { } else if b { } else if c { } else { } }");
        let Stmt::If {
            branches,
            else_block,
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected an if statement");
        };
        assert_eq!(branches.len(), 3);
        assert!(else_block.is_some());
        let program = parse_ok("fn main() { if a { } else if b { } }");
        let Stmt::If {
            branches,
            else_block,
        } = &program.functions[0].body.statements[0]
        else {
            panic!("expected an if statement");
        };
        assert_eq!(branches.len(), 2);
        assert!(else_block.is_none());
    }
}
