//! Syntactic flow and tree-scan helpers for the semantic checker.
//!
//! Flow analysis records whether a block or statement can complete
//! normally and whether it contains a reachable `break`; the scan helpers
//! collect the names, value returns and own-name calls a diagnostic uses to
//! describe a repair. All of it is purely syntactic: there is no constant
//! folding.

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

/// Returns `true` if the block can reach its closing brace.
pub(super) fn block_completes(block: &ast::Block) -> bool {
    flow_block(block).completes
}

/// Computes the flow facts of a block in one pass over its statements.
///
/// The analysis is bottom-up with no re-entry: each statement is visited once,
/// so deeply nested `loop` and block statements stay linear.
fn flow_block(block: &ast::Block) -> Flow {
    let mut result = Flow {
        completes: true,
        has_break: false,
    };
    for statement in &block.statements {
        let flow = flow(statement);
        result.has_break |= flow.has_break;
        if !flow.completes {
            result.completes = false;
            break;
        }
    }
    result
}

/// Computes the flow facts of one statement.
fn flow(statement: &Stmt) -> Flow {
    match statement {
        Stmt::Let { .. } | Stmt::Assign { .. } | Stmt::Expr { .. } | Stmt::While { .. } => Flow {
            completes: true,
            has_break: false,
        },
        Stmt::Return { .. } | Stmt::Continue { .. } => Flow {
            completes: false,
            has_break: false,
        },
        Stmt::Break { .. } => Flow {
            completes: false,
            has_break: true,
        },
        Stmt::Block(block) => flow_block(block),
        Stmt::If {
            branches,
            else_block,
        } => {
            let mut completes = else_block.is_none();
            let mut has_break = false;
            for (_, block) in branches {
                let flow = flow_block(block);
                completes |= flow.completes;
                has_break |= flow.has_break;
            }
            if let Some(block) = else_block {
                let flow = flow_block(block);
                completes |= flow.completes;
                has_break |= flow.has_break;
            }
            Flow {
                completes,
                has_break,
            }
        }
        Stmt::Loop { body } => {
            // A `loop` completes normally exactly when its body contains a
            // reachable `break`; that `break` targets this loop, not an outer
            // one, so it does not propagate further.
            let flow = flow_block(body);
            Flow {
                completes: flow.has_break,
                has_break: false,
            }
        }
    }
}

/// Collects the variable names used anywhere in a block, including
/// assignment targets, so a signature-change help can name the bindings it
/// removes.
pub(super) fn collect_used_names(block: &ast::Block, used: &mut HashSet<String>) {
    for statement in &block.statements {
        match statement {
            Stmt::Let { init, .. } => collect_expr_names(init, used),
            Stmt::Assign { name, value, .. } => {
                used.insert(name.clone());
                collect_expr_names(value, used);
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    collect_expr_names(cond, used);
                    collect_used_names(body, used);
                }
                if let Some(body) = else_block {
                    collect_used_names(body, used);
                }
            }
            Stmt::While { cond, body } => {
                collect_expr_names(cond, used);
                collect_used_names(body, used);
            }
            Stmt::Loop { body } => collect_used_names(body, used),
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    collect_expr_names(value, used);
                }
            }
            Stmt::Expr { expr } => collect_expr_names(expr, used),
            Stmt::Block(body) => collect_used_names(body, used),
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }
    if let Some(tail) = &block.tail {
        collect_expr_names(tail, used);
    }
}

fn collect_expr_names(expr: &ast::Expr, used: &mut HashSet<String>) {
    match &expr.kind {
        ExprKind::Var { name, .. } => {
            used.insert(name.clone());
        }
        ExprKind::Paren(inner) => collect_expr_names(inner, used),
        ExprKind::Unary { operand, .. } => collect_expr_names(operand, used),
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_expr_names(lhs, used);
            collect_expr_names(rhs, used);
        }
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            for arg in args {
                collect_expr_names(arg, used);
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
}

/// Whether the block contains a `return` statement with a value, which a
/// return-type change must also adapt.
pub(super) fn block_has_value_return(block: &ast::Block) -> bool {
    count_value_returns(block) > 0
}

/// Whether the block uses the result of a call to the function named `name`
/// anywhere: a call whose value is discarded does not depend on the return
/// type (REQ-033), so it does not make a return-type change invalid.
pub(super) fn body_calls_own_name(block: &ast::Block, name: &str) -> bool {
    fn visit(expr: &ast::Expr, name: &str) -> bool {
        match &expr.kind {
            ExprKind::Call {
                name: callee, args, ..
            } => callee == name || args.iter().any(|arg| visit(arg, name)),
            ExprKind::Print { args, .. } => args.iter().any(|arg| visit(arg, name)),
            ExprKind::Paren(inner) => visit(inner, name),
            ExprKind::Unary { operand, .. } => visit(operand, name),
            ExprKind::Binary { lhs, rhs, .. } => visit(lhs, name) || visit(rhs, name),
            _ => false,
        }
    }
    // A discarded statement's own result is not used, but its arguments are
    // consumed values, and so are the operands of an operator or unary
    // expression whose own result is discarded: in `{ f(n - 1) + 1 }` the
    // `+` still needs `f(n - 1)` to produce an `Int`.
    fn visit_discarded(expr: &ast::Expr, name: &str) -> bool {
        match &expr.kind {
            ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
                args.iter().any(|arg| visit(arg, name))
            }
            ExprKind::Paren(inner) => visit_discarded(inner, name),
            ExprKind::Unary { operand, .. } => visit(operand, name),
            ExprKind::Binary { lhs, rhs, .. } => visit(lhs, name) || visit(rhs, name),
            _ => false,
        }
    }
    // A nested block's tail value is itself discarded, so a call there is
    // consumed only when an enclosing expression uses it: `{ f() }` does not
    // need the result, while `{ f() + 1 }` does. Only the function body's own
    // tail is a consumed value directly.
    fn walk_block(body: &ast::Block, name: &str) -> bool {
        walk_statements(body, name)
            || body
                .tail
                .as_ref()
                .is_some_and(|tail| visit_discarded(tail, name))
    }
    fn walk_statements(block: &ast::Block, name: &str) -> bool {
        for statement in &block.statements {
            let hit = match statement {
                Stmt::Let { init, .. } => visit(init, name),
                Stmt::Assign { value, .. } => visit(value, name),
                Stmt::Expr { expr } => visit_discarded(expr, name),
                Stmt::Block(body) => walk_block(body, name),
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    branches
                        .iter()
                        .any(|(cond, body)| visit(cond, name) || walk_block(body, name))
                        || else_block
                            .as_ref()
                            .is_some_and(|body| walk_block(body, name))
                }
                Stmt::While { cond, body } => visit(cond, name) || walk_block(body, name),
                Stmt::Loop { body } => walk_block(body, name),
                Stmt::Return {
                    value: Some(value), ..
                } => visit(value, name),
                _ => false,
            };
            if hit {
                return true;
            }
        }
        false
    }
    walk_statements(block, name) || block.tail.as_ref().is_some_and(|tail| visit(tail, name))
}

/// Counts the `return expr;` statements anywhere in the block.
pub(super) fn count_value_returns(block: &ast::Block) -> usize {
    let mut count = 0;
    for statement in &block.statements {
        match statement {
            Stmt::Return { value, .. } if value.is_some() => count += 1,
            Stmt::If {
                branches,
                else_block,
            } => {
                for (_, body) in branches {
                    count += count_value_returns(body);
                }
                if let Some(body) = else_block {
                    count += count_value_returns(body);
                }
            }
            Stmt::While { body, .. } | Stmt::Loop { body } | Stmt::Block(body) => {
                count += count_value_returns(body);
            }
            _ => {}
        }
    }
    count
}

/// Whether the block contains a bare `return;` statement.
pub(super) fn block_has_bare_return(block: &ast::Block) -> bool {
    fn walk(block: &ast::Block) -> bool {
        for statement in &block.statements {
            let hit = match statement {
                Stmt::Return { value: None, .. } => true,
                Stmt::Block(body) => walk(body),
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    branches.iter().any(|(_, body)| walk(body))
                        || else_block.as_ref().is_some_and(walk)
                }
                Stmt::While { body, .. } | Stmt::Loop { body } => walk(body),
                _ => false,
            };
            if hit {
                return true;
            }
        }
        false
    }
    walk(block)
}
