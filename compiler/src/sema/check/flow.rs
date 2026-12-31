//! Syntactic flow and tree-scan helpers for the semantic checker.
//!
//! Flow analysis records whether a block or statement can complete
//! normally and whether it contains a reachable `break`; the scan helpers
//! collect the names, value returns and own-name calls a diagnostic uses to
//! describe a repair. All of it is purely syntactic: there is no constant
//! folding.

use super::scope::VisibleScope;
use super::*;

/// What one statement, block or expression tells the flow analysis: which
/// of the three ways control can leave the construct into the *enclosing*
/// construct. A function `return` reaches none of these (it exits the
/// function), whereas evaluating an operand expression can itself execute a
/// `break` or `continue` targeting the enclosing loop (for example
/// `return if stop { break; } else { 7 };`).
#[derive(Clone, Copy)]
struct Flow {
    /// Whether control can fall through to the next statement or past the
    /// block's closing brace (for a loop: exit the loop via a reachable
    /// `break`).
    next: bool,
    /// Whether a reachable `break` inside the construct targets the
    /// enclosing loop (an inner `loop` absorbs its own `break`s).
    breaks_loop: bool,
    /// Whether a reachable `continue` inside the construct targets the
    /// enclosing loop (an inner `loop` absorbs its own `continue`s).
    continues_loop: bool,
}

impl Flow {
    fn normal() -> Self {
        Self {
            next: true,
            breaks_loop: false,
            continues_loop: false,
        }
    }

    /// Sequential composition: `self` runs first, and `after` only runs on
    /// paths where `self` falls through (`next`).
    fn then(self, after: Self) -> Self {
        Self {
            next: self.next && after.next,
            breaks_loop: self.breaks_loop || (self.next && after.breaks_loop),
            continues_loop: self.continues_loop || (self.next && after.continues_loop),
        }
    }
}

/// The facts one pass over a function body gathers for the diagnostics that
/// inspect it: normal completion, value and bare returns, and whether the
/// body consumes its own call result.
#[derive(Clone, Copy)]
pub(super) struct BodySummary {
    /// Whether the body can reach its closing brace.
    pub(super) completes: bool,
    /// Whether the function body's statements fall through to its tail
    /// expression, even when evaluating that tail itself never completes
    /// normally (for example an `if` whose branches all `return`).
    pub(super) reaches_tail: bool,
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
    let mut statement_flow_acc = Flow::normal();
    for statement in &block.statements {
        statement_flow_acc = statement_flow_acc.then(statement_flow(statement));
        if !statement_flow_acc.next {
            break;
        }
    }
    BodySummary {
        completes: flow.next,
        reaches_tail: statement_flow_acc.next,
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
        block_flow_with(block, tail_consumed)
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
            ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
                self.consumed(operand)
            }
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
            ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
                self.consumed(operand)
            }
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

/// Flow facts of a block: `tail_is_value` distinguishes a value-producing
/// block (whose tail expression evaluates normally and may contain loop
/// control flow) from a statement block whose tail is discarded — both
/// evaluate the tail expression when control reaches it, so exits inside
/// the tail propagate identically.
fn block_flow_with(block: &ast::Block, _tail_is_value: bool) -> Flow {
    let mut flow = Flow::normal();
    for statement in &block.statements {
        flow = flow.then(statement_flow(statement));
        if !flow.next {
            break;
        }
    }
    if flow.next
        && let Some(tail) = &block.tail
    {
        flow = flow.then(expr_flow(tail));
    }
    flow
}

/// Flow facts of one statement. `return expr;` first evaluates `expr`, so
/// exits inside `expr` (`break`/`continue` inside an `if` or block operand)
/// happen *before* the function returns and must propagate to the enclosing
/// loop. Only the paths on which `expr` itself finishes normally return from
/// the function (those contribute no `next` to the enclosing statement).
fn statement_flow(statement: &Stmt) -> Flow {
    match statement {
        Stmt::Let { init, .. } => expr_flow(init),
        Stmt::Assign { value, .. } => expr_flow(value),
        Stmt::Expr { expr } | Stmt::Discard { expr, .. } => expr_flow(expr),
        Stmt::Return { value, .. } => {
            let operand = value.as_ref().map_or_else(Flow::normal, expr_flow);
            Flow {
                next: false,
                breaks_loop: operand.breaks_loop,
                continues_loop: operand.continues_loop,
            }
        }
        Stmt::Continue { .. } => Flow {
            next: false,
            breaks_loop: false,
            continues_loop: true,
        },
        Stmt::Break { .. } => Flow {
            next: false,
            breaks_loop: true,
            continues_loop: false,
        },
        Stmt::Block(body) => block_flow_with(body, false),
        Stmt::If {
            branches,
            else_block,
        } => if_flow(branches, else_block.as_ref()),
        Stmt::While { cond, .. } => expr_flow(cond),
        Stmt::Loop { body } => {
            // `loop` only leaves via a reachable `break` targeting this
            // loop. Every `break` and `continue` inside `body` targets this
            // innermost loop (not an outer one), so neither propagates
            // further out.
            let flow = block_flow_with(body, false);
            Flow {
                next: flow.breaks_loop,
                breaks_loop: false,
                continues_loop: false,
            }
        }
    }
}

/// Flow facts of an expression, tracking both normal completion and any
/// loop-control transfer (`break`/`continue`) reachable during evaluation.
fn expr_flow(expr: &ast::Expr) -> Flow {
    match &expr.kind {
        ExprKind::If {
            branches,
            else_block,
        } => if_flow(branches, else_block.as_deref()),
        ExprKind::Block(body) => block_flow_with(body, true),
        ExprKind::Paren(inner) => expr_flow(inner),
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => expr_flow(operand),
        ExprKind::Binary { op, lhs, rhs, .. } => {
            // The left operand always runs. The right operand runs only when
            // the left one completes normally (`next`), and a short-circuit
            // operator may skip it. A break/continue inside the right operand
            // therefore only fires when the right operand is evaluated, and
            // never makes the expression fall through on that path.
            let left = expr_flow(lhs);
            if !left.next {
                return left;
            }
            let right = expr_flow(rhs);
            if matches!(op, BinOp::And | BinOp::Or) {
                // A skipped right operand leaves the expression completing
                // normally via the short-circuit path; an evaluated right
                // operand must complete normally for the binary to complete.
                Flow {
                    next: true,
                    breaks_loop: left.breaks_loop || right.breaks_loop,
                    continues_loop: left.continues_loop || right.continues_loop,
                }
            } else {
                Flow {
                    next: left.next && right.next,
                    breaks_loop: left.breaks_loop || right.breaks_loop,
                    continues_loop: left.continues_loop || right.continues_loop,
                }
            }
        }
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            let mut flow = Flow::normal();
            for arg in args {
                flow = flow.then(expr_flow(arg));
                if !flow.next {
                    break;
                }
            }
            flow
        }
        ExprKind::Construct { fields, .. } => {
            let mut flow = Flow::normal();
            for field in fields {
                flow = flow.then(expr_flow(&field.value));
                if !flow.next {
                    break;
                }
            }
            flow
        }
        ExprKind::Field { base, .. } => expr_flow(base),
        ExprKind::Case { value, .. } => value.as_deref().map_or_else(Flow::normal, expr_flow),
        ExprKind::Match {
            scrutinee, arms, ..
        } => match_flow(scrutinee, arms),
        _ => Flow::normal(),
    }
}

/// Flow facts of a `match` expression: the scrutinee always runs first; only
/// arms reachable after a normally completing scrutinee can run.
fn match_flow(scrutinee: &ast::Expr, arms: &[ast::MatchArm]) -> Flow {
    let scrutinee_flow = expr_flow(scrutinee);
    if !scrutinee_flow.next {
        return scrutinee_flow;
    }
    let mut completes = false;
    let mut breaks_loop = scrutinee_flow.breaks_loop;
    let mut continues_loop = scrutinee_flow.continues_loop;
    for arm in arms {
        let flow = block_flow_with(&arm.body, true);
        completes |= flow.next;
        breaks_loop |= flow.breaks_loop;
        continues_loop |= flow.continues_loop;
    }
    Flow {
        next: completes,
        breaks_loop,
        continues_loop,
    }
}

/// Whether `expr` can complete normally (syntactic flow fact).
pub(super) fn expr_completes(expr: &ast::Expr) -> bool {
    expr_flow(expr).next
}

/// Flow facts of an `if` chain in evaluation order: a branch body and the
/// rest of the chain are reached only when every preceding condition completes
/// normally. When a condition never completes normally (for example
/// `{ return 7; }`), neither its body nor later branches or `else` can run.
/// `break` and `continue` propagate only from paths that can execute.
fn if_flow(branches: &[(ast::Expr, ast::Block)], else_block: Option<&ast::Block>) -> Flow {
    let mut next = false;
    let mut breaks_loop = false;
    let mut continues_loop = false;
    let mut chain_reachable = true;
    for (cond, body) in branches {
        if !chain_reachable {
            break;
        }
        let cond_flow = expr_flow(cond);
        breaks_loop |= cond_flow.breaks_loop;
        continues_loop |= cond_flow.continues_loop;
        if !cond_flow.next {
            chain_reachable = false;
            break;
        }
        let flow = block_flow_with(body, true);
        next |= flow.next;
        breaks_loop |= flow.breaks_loop;
        continues_loop |= flow.continues_loop;
    }
    if chain_reachable {
        if let Some(body) = else_block {
            let flow = block_flow_with(body, true);
            next |= flow.next;
            breaks_loop |= flow.breaks_loop;
            continues_loop |= flow.continues_loop;
        } else {
            next = true;
        }
    }
    Flow {
        next,
        breaks_loop,
        continues_loop,
    }
}

/// Whether `block` can complete normally, for the branch of an `if`
/// expression that takes part in the join value.
pub(super) fn block_completes(block: &ast::Block) -> bool {
    block_flow_with(block, true).next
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
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
            collect_names_expr(operand, names)
        }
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
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
            param_expr(operand, params, shadowed, uses)
        }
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
