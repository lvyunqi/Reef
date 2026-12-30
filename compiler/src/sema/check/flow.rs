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
    /// Walks one block for the counts and returns its flow facts.
    /// `tail_consumed` is true when the block's tail value is consumed (an
    /// expression position, or a `if` expression used as a value); a nested
    /// block statement's tail is discarded with its block.
    fn block(&mut self, block: &ast::Block, tail_consumed: bool) -> Flow {
        for statement in &block.statements {
            self.statement(statement);
        }
        if let Some(tail) = &block.tail {
            if tail_consumed {
                self.consumed(tail);
            } else {
                self.discarded(tail);
            }
        }
        block_flow(block)
    }

    /// Walks one statement for the counts in the function body.
    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Let { init, .. } => self.consumed(init),
            Stmt::Assign { value, .. } => self.consumed(value),
            Stmt::Expr { expr } => self.discarded(expr),
            Stmt::Discard { expr, .. } => self.consumed(expr),
            Stmt::Return { value, .. } => match value {
                Some(value) => {
                    self.value_returns += 1;
                    self.consumed(value);
                }
                None => self.bare_return = true,
            },
            Stmt::Continue { .. } | Stmt::Break { .. } => {}
            Stmt::Block(body) => {
                self.block(body, false);
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    self.consumed(cond);
                    self.block(body, false);
                }
                if let Some(body) = else_block {
                    self.block(body, false);
                }
            }
            Stmt::While { cond, body } => {
                self.consumed(cond);
                self.block(body, false);
            }
            Stmt::Loop { body } => {
                self.block(body, false);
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
            ExprKind::If {
                branches,
                else_block,
            } => {
                // A value `if` expression consumes its branch tails, which
                // join into the value.
                for (cond, body) in branches {
                    self.consumed(cond);
                    self.block(body, true);
                }
                if let Some(body) = else_block {
                    self.block(body, true);
                }
            }
            ExprKind::Block(body) => {
                // A block expression consumes its tail, which is the block's
                // value.
                self.block(body, true);
            }
            ExprKind::Construct { fields, .. } => {
                for field in fields {
                    self.consumed(&field.value);
                }
            }
            ExprKind::Field { base, .. } => self.consumed(base),
            ExprKind::Case { value, .. } => {
                if let Some(value) = value {
                    self.consumed(value);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.consumed(scrutinee);
                for arm in arms {
                    self.block(&arm.body, true);
                }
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
            ExprKind::If {
                branches,
                else_block,
            } => {
                // A statement `if` discards its branch tails as well.
                for (cond, body) in branches {
                    self.consumed(cond);
                    self.block(body, false);
                }
                if let Some(body) = else_block {
                    self.block(body, false);
                }
            }
            ExprKind::Block(body) => {
                // A block expression whose value is discarded discards its
                // tail as well.
                self.block(body, false);
            }
            ExprKind::Construct { fields, .. } => {
                for field in fields {
                    self.consumed(&field.value);
                }
            }
            ExprKind::Field { base, .. } => self.consumed(base),
            ExprKind::Case { value, .. } => {
                if let Some(value) = value {
                    self.consumed(value);
                }
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.consumed(scrutinee);
                for arm in arms {
                    self.block(&arm.body, false);
                }
            }
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
        }
    }
}

/// Flow facts of a block: whether it can reach its end and whether a
/// reachable `break` targets the loop enclosing it.
fn block_flow(block: &ast::Block) -> Flow {
    let mut flow = Flow {
        completes: true,
        has_break: false,
    };
    let mut open = true;
    for statement in &block.statements {
        if !open {
            break;
        }
        let statement_flow = statement_flow(statement);
        flow.has_break |= statement_flow.has_break;
        if !statement_flow.completes {
            flow.completes = false;
            open = false;
        }
    }
    if open && let Some(tail) = &block.tail {
        let tail_flow = expr_flow(tail);
        flow.completes &= tail_flow.completes;
        flow.has_break |= tail_flow.has_break;
    }
    flow
}

/// Flow facts of one statement.
fn statement_flow(statement: &Stmt) -> Flow {
    let leaving = Flow {
        completes: false,
        has_break: false,
    };
    match statement {
        Stmt::Let { init, .. } => expr_flow(init),
        Stmt::Assign { value, .. } => expr_flow(value),
        Stmt::Expr { expr } | Stmt::Discard { expr, .. } => expr_flow(expr),
        Stmt::Return { .. } | Stmt::Continue { .. } => leaving,
        Stmt::Break { .. } => Flow {
            completes: false,
            has_break: true,
        },
        Stmt::Block(body) => block_flow(body),
        Stmt::If {
            branches,
            else_block,
        } => if_flow(branches, else_block.as_ref()),
        Stmt::While { cond, .. } => expr_flow(cond),
        Stmt::Loop { body } => {
            // A `loop` completes normally exactly when its body contains
            // a reachable `break`; that `break` targets this loop, not an
            // outer one, so it does not propagate further.
            let flow = block_flow(body);
            Flow {
                completes: flow.has_break,
                has_break: false,
            }
        }
    }
}

/// Flow facts of an expression: every form completes normally except an
/// `if` expression whose every branch leaves the function or the loop, which
/// is the expression form of the statement rule.
fn expr_flow(expr: &ast::Expr) -> Flow {
    match &expr.kind {
        ExprKind::If {
            branches,
            else_block,
        } => if_flow(branches, else_block.as_deref()),
        ExprKind::Block(body) => block_flow(body),
        ExprKind::Paren(inner) => expr_flow(inner),
        ExprKind::Unary { operand, .. } => expr_flow(operand),
        ExprKind::Binary { op, lhs, rhs, .. } => {
            // The left operand always runs. The right operand runs only when
            // the left one completes, and a short-circuit operator may skip
            // it; an operand that never completes makes the whole expression
            // diverge, while a skipped right operand does not.
            let left = expr_flow(lhs);
            let mut completes = left.completes;
            let mut has_break = left.has_break;
            if left.completes {
                let right = expr_flow(rhs);
                has_break |= right.has_break;
                if !matches!(op, BinOp::And | BinOp::Or) {
                    completes &= right.completes;
                }
            }
            Flow {
                completes,
                has_break,
            }
        }
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            // Arguments are evaluated left to right; an argument that never
            // completes makes the call never complete.
            let mut flow = Flow {
                completes: true,
                has_break: false,
            };
            for arg in args {
                if !flow.completes {
                    break;
                }
                let arg_flow = expr_flow(arg);
                flow.completes = arg_flow.completes;
                flow.has_break |= arg_flow.has_break;
            }
            flow
        }
        ExprKind::Construct { fields, .. } => {
            // Field values are evaluated left to right like call arguments;
            // a field value that never completes makes the construction never
            // complete.
            let mut flow = Flow {
                completes: true,
                has_break: false,
            };
            for field in fields {
                if !flow.completes {
                    break;
                }
                let field_flow = expr_flow(&field.value);
                flow.completes = field_flow.completes;
                flow.has_break |= field_flow.has_break;
            }
            flow
        }
        ExprKind::Field { base, .. } => expr_flow(base),
        ExprKind::Case { value, .. } => value.as_deref().map_or(
            Flow {
                completes: true,
                has_break: false,
            },
            expr_flow,
        ),
        ExprKind::Match {
            scrutinee, arms, ..
        } => match_flow(scrutinee, arms),
        _ => Flow {
            completes: true,
            has_break: false,
        },
    }
}

/// Flow facts of a `match` expression: the scrutinee always runs first; when
/// it never completes the match never completes. Otherwise the match
/// completes when at least one arm completes normally.
fn match_flow(scrutinee: &ast::Expr, arms: &[ast::MatchArm]) -> Flow {
    let scrutinee_flow = expr_flow(scrutinee);
    if !scrutinee_flow.completes {
        return Flow {
            completes: false,
            has_break: scrutinee_flow.has_break,
        };
    }
    let mut completes = false;
    let mut has_break = scrutinee_flow.has_break;
    for arm in arms {
        let flow = block_flow(&arm.body);
        completes |= flow.completes;
        has_break |= flow.has_break;
    }
    Flow {
        completes,
        has_break,
    }
}

/// Whether `expr` can complete normally (syntactic flow fact).
pub(super) fn expr_completes(expr: &ast::Expr) -> bool {
    expr_flow(expr).completes
}

/// Flow facts of an `if` chain: it completes normally when some path does, so
/// a missing `else` completes, as does any branch body or `else` block that
/// can reach its end; a `break` in any branch propagates to the enclosing
/// loop.
fn if_flow(branches: &[(ast::Expr, ast::Block)], else_block: Option<&ast::Block>) -> Flow {
    let mut completes = else_block.is_none();
    let mut has_break = false;
    for (cond, body) in branches {
        let cond_flow = expr_flow(cond);
        has_break |= cond_flow.has_break;
        let flow = block_flow(body);
        completes |= flow.completes;
        has_break |= flow.has_break;
    }
    if let Some(body) = else_block {
        let flow = block_flow(body);
        completes |= flow.completes;
        has_break |= flow.has_break;
    }
    Flow {
        completes,
        has_break,
    }
}

/// Whether `block` can complete normally, for the branch of an `if`
/// expression that takes part in the join value.
pub(super) fn block_completes(block: &ast::Block) -> bool {
    block_flow(block).completes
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

/// Collects every name a block mentions or declares: variable reads, call
/// callees, `let` bindings and assignment targets, including inside nested
/// blocks and expressions. Used to choose a fresh local name for a help that
/// must not collide with any name in the function.
fn collect_names_expr(expr: &ast::Expr, names: &mut HashSet<String>) {
    match &expr.kind {
        ExprKind::Var { name, .. } => {
            names.insert(name.clone());
        }
        ExprKind::Call { name, args, .. } => {
            names.insert(name.clone());
            for arg in args {
                collect_names_expr(arg, names);
            }
        }
        ExprKind::Print { args, .. } => {
            for arg in args {
                collect_names_expr(arg, names);
            }
        }
        ExprKind::Paren(inner) => collect_names_expr(inner, names),
        ExprKind::Unary { operand, .. } => collect_names_expr(operand, names),
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_names_expr(lhs, names);
            collect_names_expr(rhs, names);
        }
        ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, body) in branches {
                collect_names_expr(cond, names);
                collect_names(body, names);
            }
            if let Some(body) = else_block {
                collect_names(body, names);
            }
        }
        ExprKind::Block(body) => collect_names(body, names),
        ExprKind::Construct { fields, .. } => {
            for field in fields {
                collect_names_expr(&field.value, names);
            }
        }
        ExprKind::Field { base, .. } => collect_names_expr(base, names),
        ExprKind::Case { value, .. } => {
            if let Some(value) = value {
                collect_names_expr(value, names);
            }
        }
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_names_expr(scrutinee, names);
            for arm in arms {
                collect_names(&arm.body, names);
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
}

fn collect_names_stmt(statement: &ast::Stmt, names: &mut HashSet<String>) {
    match statement {
        Stmt::Let { name, init, .. } => {
            names.insert(name.clone());
            collect_names_expr(init, names);
        }
        Stmt::Assign { name, value, .. } => {
            names.insert(name.clone());
            collect_names_expr(value, names);
        }
        Stmt::Expr { expr } | Stmt::Discard { expr, .. } => collect_names_expr(expr, names),
        Stmt::Block(body) => collect_names(body, names),
        Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, body) in branches {
                collect_names_expr(cond, names);
                collect_names(body, names);
            }
            if let Some(body) = else_block {
                collect_names(body, names);
            }
        }
        Stmt::While { cond, body } => {
            collect_names_expr(cond, names);
            collect_names(body, names);
        }
        Stmt::Loop { body } => collect_names(body, names),
        Stmt::Return { value, .. } => {
            if let Some(value) = value {
                collect_names_expr(value, names);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
}

pub(super) fn collect_names(block: &ast::Block, names: &mut HashSet<String>) {
    for statement in &block.statements {
        collect_names_stmt(statement, names);
    }
    if let Some(tail) = &block.tail {
        collect_names_expr(tail, names);
    }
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
            Stmt::Expr { expr } | Stmt::Discard { expr, .. } => {
                param_expr(expr, params, shadowed, uses)
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }
    if let Some(tail) = &block.tail {
        param_expr(tail, params, shadowed, uses);
    }
    shadowed.truncate(saved);
}

fn param_expr(
    expr: &ast::Expr,
    params: &[String],
    shadowed: &mut VisibleScope,
    uses: &mut ParamUses,
) {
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
        ExprKind::If {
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
        ExprKind::Block(body) => param_block(body, params, shadowed, uses),
        ExprKind::Construct { fields, .. } => {
            for field in fields {
                param_expr(&field.value, params, shadowed, uses);
            }
        }
        ExprKind::Field { base, .. } => param_expr(base, params, shadowed, uses),
        ExprKind::Case { value, .. } => {
            if let Some(value) = value {
                param_expr(value, params, shadowed, uses);
            }
        }
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            param_expr(scrutinee, params, shadowed, uses);
            for arm in arms {
                let saved = shadowed.len();
                if let PatternKind::Case {
                    binding: Some((bname, _)),
                    ..
                } = &arm.pattern.kind
                    && bname != "_"
                {
                    shadowed.push(bname.clone(), None);
                }
                param_block(&arm.body, params, shadowed, uses);
                shadowed.truncate(saved);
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
