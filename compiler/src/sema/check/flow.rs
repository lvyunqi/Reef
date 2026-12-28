//! Syntactic flow and tree-scan helpers for the semantic checker.
//!
//! Flow analysis records whether a block or statement can complete
//! normally and whether it contains a reachable `break`; the scan helpers
//! collect the names, value returns and own-name calls a diagnostic uses to
//! describe a repair. All of it is purely syntactic: there is no constant
//! folding.

use super::scope::VisibleScope;
use super::*;

/// What one statement or block tells the flow analysis.
#[derive(Clone, Copy)]
struct Flow {
    /// Whether the construct can reach its end (closing brace or next
    /// statement).
    completes: bool,
    /// Whether it contains a reachable `break` that targets the loop
    /// enclosing the construct.
    has_break: bool,
}

/// The facts one pass over a function body gathers for the diagnostics that
/// inspect it: normal completion, value and bare returns, and whether the
/// body consumes its own call result.
#[derive(Clone, Copy)]
pub(super) struct BodySummary {
    /// Whether the body can reach its closing brace.
    pub(super) completes: bool,
    /// Whether the body has a tail expression.
    pub(super) has_tail: bool,
    /// Number of `return expr;` statements anywhere in the body.
    pub(super) value_returns: usize,
    /// Whether the body contains a bare `return;` anywhere.
    pub(super) bare_return: bool,
    /// Whether the body consumes a call to the function itself.
    pub(super) recursive: bool,
}

/// Gathers every body fact in one walk.
pub(super) fn body_summary(block: &ast::Block, name: &str) -> BodySummary {
    let mut walk = SummaryWalk {
        name,
        value_returns: 0,
        bare_return: false,
        recursive: false,
    };
    let flow = walk.block(block, true);
    BodySummary {
        completes: flow.completes,
        has_tail: block.tail.is_some(),
        value_returns: walk.value_returns,
        bare_return: walk.bare_return,
        recursive: walk.recursive,
    }
}

/// One walk over a function body, accumulating return, bare-return and
/// recursion facts while computing the flow facts a block reports.
struct SummaryWalk<'a> {
    name: &'a str,
    value_returns: usize,
    bare_return: bool,
    recursive: bool,
}

impl SummaryWalk<'_> {
    /// Walks one block. `tail_consumed` is true for the function body's own
    /// tail, whose value is the function's result; a nested block's tail is
    /// discarded with its block.
    fn block(&mut self, block: &ast::Block, tail_consumed: bool) -> Flow {
        let mut flow = Flow {
            completes: true,
            has_break: false,
        };
        let mut open = true;
        for statement in &block.statements {
            let statement_flow = self.statement(statement);
            if open {
                flow.has_break |= statement_flow.has_break;
                if !statement_flow.completes {
                    flow.completes = false;
                    open = false;
                }
            }
        }
        if let Some(tail) = &block.tail {
            if tail_consumed {
                self.consumed(tail);
            } else {
                self.discarded(tail);
            }
        }
        flow
    }

    /// Walks one statement and returns its flow facts.
    fn statement(&mut self, statement: &Stmt) -> Flow {
        match statement {
            Stmt::Let { init, .. } => {
                self.consumed(init);
                Flow {
                    completes: true,
                    has_break: false,
                }
            }
            Stmt::Assign { value, .. } => {
                self.consumed(value);
                Flow {
                    completes: true,
                    has_break: false,
                }
            }
            Stmt::Expr { expr } => {
                self.discarded(expr);
                Flow {
                    completes: true,
                    has_break: false,
                }
            }
            Stmt::Return { value, .. } => {
                match value {
                    Some(value) => {
                        self.value_returns += 1;
                        self.consumed(value);
                    }
                    None => self.bare_return = true,
                }
                Flow {
                    completes: false,
                    has_break: false,
                }
            }
            Stmt::Continue { .. } => Flow {
                completes: false,
                has_break: false,
            },
            Stmt::Break { .. } => Flow {
                completes: false,
                has_break: true,
            },
            Stmt::Block(body) => self.block(body, false),
            Stmt::If {
                branches,
                else_block,
            } => {
                let mut completes = else_block.is_none();
                let mut has_break = false;
                for (cond, body) in branches {
                    self.consumed(cond);
                    let flow = self.block(body, false);
                    completes |= flow.completes;
                    has_break |= flow.has_break;
                }
                if let Some(body) = else_block {
                    let flow = self.block(body, false);
                    completes |= flow.completes;
                    has_break |= flow.has_break;
                }
                Flow {
                    completes,
                    has_break,
                }
            }
            Stmt::While { cond, body } => {
                self.consumed(cond);
                self.block(body, false);
                Flow {
                    completes: true,
                    has_break: false,
                }
            }
            Stmt::Loop { body } => {
                // A `loop` completes normally exactly when its body contains
                // a reachable `break`; that `break` targets this loop, not an
                // outer one, so it does not propagate further.
                let flow = self.block(body, false);
                Flow {
                    completes: flow.has_break,
                    has_break: false,
                }
            }
        }
    }

    /// Walks an expression whose result is consumed.
    fn consumed(&mut self, expr: &ast::Expr) {
        match &expr.kind {
            ExprKind::Call { name, args, .. } => {
                if name == self.name {
                    self.recursive = true;
                }
                for arg in args {
                    self.consumed(arg);
                }
            }
            ExprKind::Print { args, .. } => {
                for arg in args {
                    self.consumed(arg);
                }
            }
            ExprKind::Paren(inner) => self.consumed(inner),
            ExprKind::Unary { operand, .. } => self.consumed(operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.consumed(lhs);
                self.consumed(rhs);
            }
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
        }
    }

    /// Walks an expression whose result is discarded: its own result is not
    /// used, but its arguments and operands are consumed.
    fn discarded(&mut self, expr: &ast::Expr) {
        match &expr.kind {
            ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
                for arg in args {
                    self.consumed(arg);
                }
            }
            ExprKind::Paren(inner) => self.discarded(inner),
            ExprKind::Unary { operand, .. } => self.consumed(operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.consumed(lhs);
                self.consumed(rhs);
            }
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
        }
    }
}

/// How a function body uses each of its parameters while the parameter is
/// still visible: a `let` of the same name hides it from the statements
/// after that `let` (its own initializer still reads the parameter), and a
/// nested block's shadow ends with that block.
#[derive(Default)]
pub(super) struct ParamUses {
    /// Parameters read where the parameter is still visible.
    pub(super) read: HashSet<String>,
    /// Parameters assigned where the parameter is still visible.
    pub(super) written: HashSet<String>,
}

/// Collects the parameters a function body reads or writes while they are
/// visible, so a signature-change help can name a replacement binding for
/// each parameter the body still uses and make only the written ones
/// mutable. A `let` that shadows a parameter hides it after its own
/// initializer; references to the shadow are not uses of the parameter.
pub(super) fn collect_param_uses(block: &ast::Block, params: &[String]) -> ParamUses {
    let mut uses = ParamUses::default();
    // Bindings that currently hide a parameter. A `let` of the parameter's
    // name pushes a binding with no type, hiding it until the block ends.
    let mut shadowed = VisibleScope::default();
    param_block(block, params, &mut shadowed, &mut uses);
    uses
}

fn param_block(
    block: &ast::Block,
    params: &[String],
    shadowed: &mut VisibleScope,
    uses: &mut ParamUses,
) {
    let saved = shadowed.len();
    for statement in &block.statements {
        match statement {
            Stmt::Let { name, init, .. } => {
                // The initializer runs before the new binding exists, so it
                // still reads an outer parameter of the same name (REQ-023).
                param_expr(init, params, shadowed, uses);
                if params.iter().any(|param| param == name) {
                    shadowed.push(name.clone(), None);
                }
            }
            Stmt::Assign { name, value, .. } => {
                param_expr(value, params, shadowed, uses);
                if params.iter().any(|param| param == name) && !shadowed.is_bound(name) {
                    uses.written.insert(name.clone());
                }
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    param_expr(cond, params, shadowed, uses);
                    param_block(body, params, shadowed, uses);
                }
                if let Some(body) = else_block {
                    param_block(body, params, shadowed, uses);
                }
            }
            Stmt::While { cond, body } => {
                param_expr(cond, params, shadowed, uses);
                param_block(body, params, shadowed, uses);
            }
            Stmt::Loop { body } | Stmt::Block(body) => param_block(body, params, shadowed, uses),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    param_expr(value, params, shadowed, uses);
                }
            }
            Stmt::Expr { expr } => param_expr(expr, params, shadowed, uses),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }
    if let Some(tail) = &block.tail {
        param_expr(tail, params, shadowed, uses);
    }
    shadowed.truncate(saved);
}

fn param_expr(expr: &ast::Expr, params: &[String], shadowed: &VisibleScope, uses: &mut ParamUses) {
    match &expr.kind {
        ExprKind::Var { name, .. } => {
            if params.iter().any(|param| param == name) && !shadowed.is_bound(name) {
                uses.read.insert(name.clone());
            }
        }
        ExprKind::Paren(inner) => param_expr(inner, params, shadowed, uses),
        ExprKind::Unary { operand, .. } => param_expr(operand, params, shadowed, uses),
        ExprKind::Binary { lhs, rhs, .. } => {
            param_expr(lhs, params, shadowed, uses);
            param_expr(rhs, params, shadowed, uses);
        }
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            for arg in args {
                param_expr(arg, params, shadowed, uses);
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;

    fn summary_of(source: &str, name: &str) -> BodySummary {
        let tokens = lex(source).expect("source lexes");
        let program = parse(&tokens).expect("source parses");
        body_summary(&program.functions[0].body, name)
    }

    #[test]
    fn body_summary_matches_the_individual_scans() {
        let tail_only = summary_of("fn f() -> Int { 1 }", "f");
        assert!(tail_only.completes && tail_only.has_tail);
        assert_eq!(tail_only.value_returns, 0);
        assert!(!tail_only.bare_return && !tail_only.recursive);

        let returns = summary_of(
            "fn f(x: Int) -> Int { if x < 1 { return 0; } return f(x - 1); }",
            "f",
        );
        assert!(!returns.completes && !returns.has_tail);
        assert_eq!(returns.value_returns, 2);
        assert!(returns.recursive && !returns.bare_return);

        let bare = summary_of("fn f() { return; }", "f");
        assert!(bare.bare_return && !bare.completes && !bare.recursive);
        assert_eq!(bare.value_returns, 0);

        // A discarded call result does not count as a recursive use, while
        // a consumed one does, including through an operator inside a return.
        let discarded = summary_of("fn f() { f(); }", "f");
        assert!(!discarded.recursive && discarded.completes);
        let consumed = summary_of("fn f() -> Int { return f() + 1; }", "f");
        assert!(consumed.recursive);
        let looped = summary_of("fn f() -> Int { loop { break; } 1 }", "f");
        assert!(looped.completes && looped.has_tail);
        let never = summary_of("fn f() -> Int { loop { } }", "f");
        assert!(!never.completes);
    }
}
