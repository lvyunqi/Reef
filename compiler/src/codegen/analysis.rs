//! Static pre-lowering queries over checked HIR: call-graph edges, string
//! literals, runtime trap messages, assigned slots, and `print` buffer/staging
//! bounds. Keeping pure HIR walkers separate from instruction emission keeps
//! `codegen.rs` focused on lowering.

use crate::ast::{BinOp, UnOp};
use crate::diag::Location;
use crate::hir::{self, HType};

use super::{PRINT_BUFFER_SIZE, PRINT_INT_WIDTH};

/// Widest form of a `Bool` value.
const PRINT_BOOL_WIDTH: usize = 5;

/// Collects the ids of the functions called anywhere in `function`.
pub(super) fn called_functions(function: &hir::Function) -> Vec<hir::FunctionId> {
    let mut called = Vec::new();
    collect_block(&function.body, &mut called);
    called.sort_unstable();
    called.dedup();
    called
}

fn collect_block(block: &hir::Block, called: &mut Vec<hir::FunctionId>) {
    for statement in &block.statements {
        collect_statement(statement, called);
    }
    if let Some(tail) = &block.tail {
        collect_expr(tail, called);
    }
}

fn collect_statement(statement: &hir::Stmt, called: &mut Vec<hir::FunctionId>) {
    match statement {
        hir::Stmt::Let { init, .. } => collect_expr(init, called),
        hir::Stmt::Assign { value, .. } => collect_expr(value, called),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                collect_expr(cond, called);
                collect_block(block, called);
            }
            if let Some(block) = else_block {
                collect_block(block, called);
            }
        }
        hir::Stmt::While { cond, body } => {
            collect_expr(cond, called);
            collect_block(body, called);
        }
        hir::Stmt::Loop { body } => collect_block(body, called),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                collect_expr(value, called);
            }
        }
        hir::Stmt::Discard(expr) => collect_expr(expr, called),
        hir::Stmt::Expr(expr) => collect_expr(expr, called),
        hir::Stmt::Block(block) => collect_block(block, called),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn collect_expr(expr: &hir::Expr, called: &mut Vec<hir::FunctionId>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { function, args } => {
            called.push(*function);
            for arg in args {
                collect_expr(arg, called);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            collect_expr(lhs, called);
            collect_expr(rhs, called);
        }
        hir::ExprKind::Unary { operand, .. } => collect_expr(operand, called),
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    collect_expr(expr, called);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                collect_expr(cond, called);
                collect_block(block, called);
            }
            if let Some(block) = else_block {
                collect_block(block, called);
            }
        }
        hir::ExprKind::Block(block) => collect_block(block, called),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                collect_expr(arg, called);
            }
        }
        hir::ExprKind::Field { base, .. } => collect_expr(base, called),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                collect_expr(payload, called);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_expr(scrutinee, called);
            for arm in arms {
                collect_block(&arm.body, called);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => collect_expr(operand, called),
    }
}

/// Collects the distinct string literal byte strings used in a program.
pub(super) fn string_literals(program: &hir::Program) -> Vec<Vec<u8>> {
    let mut literals = Vec::new();
    for function in &program.functions {
        literals_in_block(&function.body, &mut literals);
    }
    literals.sort();
    literals.dedup();
    literals
}

fn literals_in_block(block: &hir::Block, literals: &mut Vec<Vec<u8>>) {
    for statement in &block.statements {
        literals_in_statement(statement, literals);
    }
    if let Some(tail) = &block.tail {
        literals_in_expr(tail, literals);
    }
}

fn literals_in_statement(statement: &hir::Stmt, literals: &mut Vec<Vec<u8>>) {
    match statement {
        hir::Stmt::Let { init, .. } => literals_in_expr(init, literals),
        hir::Stmt::Assign { value, .. } => literals_in_expr(value, literals),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                literals_in_expr(cond, literals);
                literals_in_block(block, literals);
            }
            if let Some(block) = else_block {
                literals_in_block(block, literals);
            }
        }
        hir::Stmt::While { cond, body } => {
            literals_in_expr(cond, literals);
            literals_in_block(body, literals);
        }
        hir::Stmt::Loop { body } => literals_in_block(body, literals),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                literals_in_expr(value, literals);
            }
        }
        hir::Stmt::Discard(expr) => literals_in_expr(expr, literals),
        hir::Stmt::Expr(expr) => literals_in_expr(expr, literals),
        hir::Stmt::Block(block) => literals_in_block(block, literals),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn literals_in_expr(expr: &hir::Expr, literals: &mut Vec<Vec<u8>>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                literals_in_expr(arg, literals);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            literals_in_expr(lhs, literals);
            literals_in_expr(rhs, literals);
        }
        hir::ExprKind::Unary { operand, .. } => literals_in_expr(operand, literals),
        hir::ExprKind::Print { args } => {
            for arg in args {
                match arg {
                    hir::PrintArg::Str(bytes) => literals.push(bytes.clone()),
                    hir::PrintArg::Expr(expr) => literals_in_expr(expr, literals),
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                literals_in_expr(cond, literals);
                literals_in_block(block, literals);
            }
            if let Some(block) = else_block {
                literals_in_block(block, literals);
            }
        }
        hir::ExprKind::Block(block) => literals_in_block(block, literals),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                literals_in_expr(arg, literals);
            }
        }
        hir::ExprKind::Field { base, .. } => literals_in_expr(base, literals),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                literals_in_expr(payload, literals);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            literals_in_expr(scrutinee, literals);
            for arm in arms {
                literals_in_block(&arm.body, literals);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => literals_in_expr(operand, literals),
    }
}

/// Returns the index of `bytes` in the sorted literal table, in O(log n).
pub(super) fn literal_index(literals: &[Vec<u8>], bytes: &[u8]) -> Option<usize> {
    literals
        .binary_search_by(|item| item.as_slice().cmp(bytes))
        .ok()
}

/// Returns the literal indices used in `function`.
pub(super) fn function_literals(function: &hir::Function, literals: &[Vec<u8>]) -> Vec<usize> {
    let mut all = Vec::new();
    literals_in_block(&function.body, &mut all);
    let mut used: Vec<usize> = all
        .iter()
        .filter_map(|bytes| literal_index(literals, bytes))
        .collect();
    used.sort_unstable();
    used.dedup();
    used
}

/// Formats the trap message for `cause` at `location`.
pub(super) fn trap_message(file: &str, cause: &str, location: &Location) -> String {
    format!(
        "error: runtime trap: {cause} at {}:{}:{}\n",
        crate::diag::escape_text(file),
        location.line,
        location.column
    )
}

/// Collects the distinct trap messages a program can emit, sorted.
pub(super) fn trap_messages(program: &hir::Program, file: &str) -> Vec<String> {
    let mut messages = Vec::new();
    for function in &program.functions {
        traps_in_block(&function.body, file, &mut messages);
    }
    messages.sort();
    messages.dedup();
    messages
}

fn traps_in_block(block: &hir::Block, file: &str, messages: &mut Vec<String>) {
    for statement in &block.statements {
        traps_in_statement(statement, file, messages);
    }
    if let Some(tail) = &block.tail {
        traps_in_expr(tail, file, messages);
    }
}

fn traps_in_statement(statement: &hir::Stmt, file: &str, messages: &mut Vec<String>) {
    match statement {
        hir::Stmt::Let { init, .. } => traps_in_expr(init, file, messages),
        hir::Stmt::Assign { value, .. } => traps_in_expr(value, file, messages),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                traps_in_expr(cond, file, messages);
                traps_in_block(block, file, messages);
            }
            if let Some(block) = else_block {
                traps_in_block(block, file, messages);
            }
        }
        hir::Stmt::While { cond, body } => {
            traps_in_expr(cond, file, messages);
            traps_in_block(body, file, messages);
        }
        hir::Stmt::Loop { body } => traps_in_block(body, file, messages),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                traps_in_expr(value, file, messages);
            }
        }
        hir::Stmt::Discard(expr) => traps_in_expr(expr, file, messages),
        hir::Stmt::Expr(expr) => traps_in_expr(expr, file, messages),
        hir::Stmt::Block(block) => traps_in_block(block, file, messages),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn traps_in_expr(expr: &hir::Expr, file: &str, messages: &mut Vec<String>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                traps_in_expr(arg, file, messages);
            }
        }
        hir::ExprKind::Binary {
            op,
            op_location,
            lhs,
            rhs,
        } => {
            traps_in_expr(lhs, file, messages);
            traps_in_expr(rhs, file, messages);
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    messages.push(trap_message(file, "integer overflow", op_location))
                }
                BinOp::Div | BinOp::Rem => {
                    messages.push(trap_message(file, "division by zero", op_location));
                    messages.push(trap_message(file, "integer overflow", op_location));
                }
                _ => {}
            }
        }
        hir::ExprKind::Unary {
            op,
            op_location,
            operand,
        } => {
            traps_in_expr(operand, file, messages);
            if matches!(op, UnOp::Neg) {
                messages.push(trap_message(file, "integer overflow", op_location));
            }
        }
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    traps_in_expr(expr, file, messages);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                traps_in_expr(cond, file, messages);
                traps_in_block(block, file, messages);
            }
            if let Some(block) = else_block {
                traps_in_block(block, file, messages);
            }
        }
        hir::ExprKind::Block(block) => traps_in_block(block, file, messages),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                traps_in_expr(arg, file, messages);
            }
        }
        hir::ExprKind::Field { base, .. } => traps_in_expr(base, file, messages),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                traps_in_expr(payload, file, messages);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            traps_in_expr(scrutinee, file, messages);
            for arm in arms {
                traps_in_block(&arm.body, file, messages);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => traps_in_expr(operand, file, messages),
    }
}

/// Returns the trap-message indices used in `function`, sorted.
pub(super) fn function_traps(
    function: &hir::Function,
    file: &str,
    messages: &[String],
) -> Vec<usize> {
    let mut used = Vec::new();
    traps_in_block(&function.body, file, &mut used);
    let mut indices: Vec<usize> = used
        .iter()
        .filter_map(|message| messages.binary_search(message).ok())
        .collect();
    indices.sort_unstable();
    indices.dedup();
    indices
}

/// Returns, for every slot in `function`, whether an assignment targets it.
///
/// A parameter or a `let` binding is written once unless it is a `mut`
/// binding that an assignment redefines. Only those reassigned slots need a
/// Cranelift variable; every other slot keeps its SSA value directly.
pub(super) fn assigned_slots(function: &hir::Function) -> Vec<bool> {
    let mut assigned = vec![false; function.slot_count as usize];
    mark_assigned_block(&function.body, &mut assigned);
    assigned
}

fn mark_assigned_block(block: &hir::Block, assigned: &mut [bool]) {
    for statement in &block.statements {
        mark_assigned_statement(statement, assigned);
    }
    if let Some(tail) = &block.tail {
        mark_assigned_expr(tail, assigned);
    }
}

/// Marks the slots assigned inside an expression, such as the branches of an
/// `if` expression used as a value.
fn mark_assigned_expr(expr: &hir::Expr, assigned: &mut [bool]) {
    match &expr.kind {
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                mark_assigned_expr(cond, assigned);
                mark_assigned_block(block, assigned);
            }
            if let Some(block) = else_block {
                mark_assigned_block(block, assigned);
            }
        }
        hir::ExprKind::Block(block) => mark_assigned_block(block, assigned),
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                mark_assigned_expr(arg, assigned);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            mark_assigned_expr(lhs, assigned);
            mark_assigned_expr(rhs, assigned);
        }
        hir::ExprKind::Unary { operand, .. } => mark_assigned_expr(operand, assigned),
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(arg) = arg {
                    mark_assigned_expr(arg, assigned);
                }
            }
        }
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                mark_assigned_expr(arg, assigned);
            }
        }
        hir::ExprKind::Field { base, .. } => mark_assigned_expr(base, assigned),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                mark_assigned_expr(payload, assigned);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            mark_assigned_expr(scrutinee, assigned);
            for arm in arms {
                mark_assigned_block(&arm.body, assigned);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => mark_assigned_expr(operand, assigned),
    }
}

fn mark_assigned_statement(statement: &hir::Stmt, assigned: &mut [bool]) {
    match statement {
        hir::Stmt::Assign { slot, value } => {
            assigned[*slot as usize] = true;
            mark_assigned_expr(value, assigned);
        }
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                mark_assigned_expr(cond, assigned);
                mark_assigned_block(block, assigned);
            }
            if let Some(block) = else_block {
                mark_assigned_block(block, assigned);
            }
        }
        hir::Stmt::While { cond, body } => {
            mark_assigned_expr(cond, assigned);
            mark_assigned_block(body, assigned);
        }
        hir::Stmt::Loop { body } => mark_assigned_block(body, assigned),
        hir::Stmt::Block(block) => mark_assigned_block(block, assigned),
        hir::Stmt::Let { init, .. } => mark_assigned_expr(init, assigned),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                mark_assigned_expr(value, assigned);
            }
        }
        hir::Stmt::Discard(expr) => mark_assigned_expr(expr, assigned),
        hir::Stmt::Expr(expr) => mark_assigned_expr(expr, assigned),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

/// Returns the largest number of bytes any `print` line in `function` can
/// occupy, including its trailing line feed, saturating at `PRINT_BUFFER_SIZE`.
///
/// Every value is bounded: a string literal has a fixed length, an `Int` has at
/// most 21 characters with its sign, and a `Bool` has at most 5. The result
/// sizes the function's shared print buffer, so a function that prints short
/// lines reserves far less stack than one that prints wide lines.
pub(super) fn widest_print_line(function: &hir::Function) -> usize {
    widest_line_uncapped(function).min(PRINT_BUFFER_SIZE)
}

/// Returns the largest number of bytes any `print` line in `function` can
/// occupy, without capping it at `PRINT_BUFFER_SIZE`.
///
/// A line whose bound fits the buffer never needs a room check while it is
/// formatted, so the code generator emits a straight-line sequence for it.
fn widest_line_uncapped(function: &hir::Function) -> usize {
    let mut widest = 0;
    // A tail that lowering skips cannot execute, so it must not size the
    // buffer either; the same rule applies to the staging slot.
    let with_tail = !statements_leave_terminated(&function.body);
    widest_print_block_ending(&function.body, with_tail, &mut widest);
    widest
}

/// Counts the `print` lines of a nested block, whose tail is always emitted.
fn widest_print_block(block: &hir::Block, widest: &mut usize) {
    widest_print_block_ending(block, true, widest);
}

/// Counts the `print` lines of `block`, including its tail only when
/// `with_tail` is set.
fn widest_print_block_ending(block: &hir::Block, with_tail: bool, widest: &mut usize) {
    for statement in &block.statements {
        widest_print_statement(statement, widest);
    }
    if with_tail && let Some(tail) = &block.tail {
        widest_print_expr(tail, widest);
    }
}

fn widest_print_statement(statement: &hir::Stmt, widest: &mut usize) {
    match statement {
        hir::Stmt::Let { init, .. } => widest_print_expr(init, widest),
        hir::Stmt::Assign { value, .. } => widest_print_expr(value, widest),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                widest_print_expr(cond, widest);
                widest_print_block(block, widest);
            }
            if let Some(block) = else_block {
                widest_print_block(block, widest);
            }
        }
        hir::Stmt::While { cond, body } => {
            widest_print_expr(cond, widest);
            widest_print_block(body, widest);
        }
        hir::Stmt::Loop { body } => widest_print_block(body, widest),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                widest_print_expr(value, widest);
            }
        }
        hir::Stmt::Discard(expr) => widest_print_expr(expr, widest),
        hir::Stmt::Expr(expr) => widest_print_expr(expr, widest),
        hir::Stmt::Block(block) => widest_print_block(block, widest),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn widest_print_expr(expr: &hir::Expr, widest: &mut usize) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                widest_print_expr(arg, widest);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            widest_print_expr(lhs, widest);
            widest_print_expr(rhs, widest);
        }
        hir::ExprKind::Unary { operand, .. } => widest_print_expr(operand, widest),
        hir::ExprKind::Print { args } => {
            *widest = (*widest).max(print_line_width(args));
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    widest_print_expr(expr, widest);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                widest_print_expr(cond, widest);
                widest_print_block(block, widest);
            }
            if let Some(block) = else_block {
                widest_print_block(block, widest);
            }
        }
        hir::ExprKind::Block(block) => widest_print_block(block, widest),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                widest_print_expr(arg, widest);
            }
        }
        hir::ExprKind::Field { base, .. } => widest_print_expr(base, widest),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                widest_print_expr(payload, widest);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            widest_print_expr(scrutinee, widest);
            for arm in arms {
                widest_print_block(&arm.body, widest);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => widest_print_expr(operand, widest),
    }
}

/// Returns an upper bound on the bytes one `print` line occupies, including its
/// trailing line feed.
pub(super) fn print_line_width(args: &[hir::PrintArg]) -> usize {
    let mut width: usize = 1;
    for arg in args {
        let added = match arg {
            hir::PrintArg::Str(bytes) => bytes.len(),
            hir::PrintArg::Expr(expr) => match expr.ty {
                HType::Int => PRINT_INT_WIDTH,
                HType::Bool => PRINT_BOOL_WIDTH,
                HType::Unit => 0,
                HType::Record(_) | HType::Variant(_) => 0,
            },
        };
        width = width.saturating_add(added);
    }
    width
}

/// Computes, for one function, the widest `print` expression-argument count
/// at each *simultaneously active* nesting depth (`depths[0]` is the outermost
/// depth, `depths[1]` the widest `print` directly nested inside an outer
/// `print`'s argument evaluation, and so on).
///
/// Sequential `print` sites have the same active depth, so they keep sharing
/// one slot per depth. Only a `print` whose evaluation happens *inside* another
/// `print`'s argument evaluation (through a value block, value `if`, operand or
/// call argument) needs a separate slot per depth so it cannot overwrite an
/// outer `print`'s already-staged arguments.
pub(super) fn print_staging_by_depth(function: &hir::Function) -> Vec<usize> {
    let mut depths: Vec<usize> = Vec::new();
    // `compile_body` skips the body's tail once the last statement has already
    // terminated the function, so an unreachable tail `print` never runs.
    let with_tail = !statements_leave_terminated(&function.body);
    staging_block_depths(&function.body, 0, with_tail, &mut depths);
    depths
}

fn note_staging_at(depth: usize, count: usize, depths: &mut Vec<usize>) {
    if depths.len() <= depth {
        depths.resize(depth + 1, 0);
    }
    depths[depth] = depths[depth].max(count);
}

fn staging_block_depths(
    block: &hir::Block,
    depth: usize,
    with_tail: bool,
    depths: &mut Vec<usize>,
) {
    for statement in &block.statements {
        staging_statement_depths(statement, depth, depths);
    }
    if with_tail && let Some(tail) = &block.tail {
        staging_expr_depths(tail, depth, depths);
    }
}

fn staging_statement_depths(statement: &hir::Stmt, depth: usize, depths: &mut Vec<usize>) {
    match statement {
        hir::Stmt::Let { init, .. } => staging_expr_depths(init, depth, depths),
        hir::Stmt::Assign { value, .. } => staging_expr_depths(value, depth, depths),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                staging_expr_depths(cond, depth, depths);
                staging_block_depths(block, depth, true, depths);
            }
            if let Some(block) = else_block {
                staging_block_depths(block, depth, true, depths);
            }
        }
        hir::Stmt::While { cond, body } => {
            staging_expr_depths(cond, depth, depths);
            staging_block_depths(body, depth, true, depths);
        }
        hir::Stmt::Loop { body } => staging_block_depths(body, depth, true, depths),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                staging_expr_depths(value, depth, depths);
            }
        }
        hir::Stmt::Discard(expr) | hir::Stmt::Expr(expr) => {
            staging_expr_depths(expr, depth, depths);
        }
        hir::Stmt::Block(block) => staging_block_depths(block, depth, true, depths),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

/// Walks `expr` at active `print` depth `depth`. Every argument of a `print`
/// is evaluated while that `print` is live, so argument subexpressions are
/// walked at `depth + 1`.
fn staging_expr_depths(expr: &hir::Expr, depth: usize, depths: &mut Vec<usize>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                staging_expr_depths(arg, depth, depths);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            staging_expr_depths(lhs, depth, depths);
            staging_expr_depths(rhs, depth, depths);
        }
        hir::ExprKind::Unary { operand, .. } => staging_expr_depths(operand, depth, depths),
        hir::ExprKind::Print { args } => {
            let count = args
                .iter()
                .filter(|arg| matches!(arg, hir::PrintArg::Expr(_)))
                .count();
            note_staging_at(depth, count, depths);
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    staging_expr_depths(expr, depth + 1, depths);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                staging_expr_depths(cond, depth, depths);
                staging_block_depths(block, depth, true, depths);
            }
            if let Some(block) = else_block {
                staging_block_depths(block, depth, true, depths);
            }
        }
        hir::ExprKind::Block(block) => staging_block_depths(block, depth, true, depths),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                staging_expr_depths(arg, depth, depths);
            }
        }
        hir::ExprKind::Field { base, .. } => staging_expr_depths(base, depth, depths),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                staging_expr_depths(payload, depth, depths);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            staging_expr_depths(scrutinee, depth, depths);
            for arm in arms {
                staging_block_depths(&arm.body, depth, true, depths);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => staging_expr_depths(operand, depth, depths),
    }
}

/// Returns whether emitting `block`'s statements leaves the emitter
/// terminated, mirroring its own `terminated` tracking.
///
/// Every statement starts with `ensure_open`, so only the last statement can
/// leave the current path terminated: a `return`, a `break` or `continue`
/// jump, or a nested block that itself leaves it terminated. `if`, `while`,
/// and `loop` always continue in a join block, and a nested block's tail is
/// emitted in a fresh block, so neither of those terminates the path.
pub(super) fn statements_leave_terminated(block: &hir::Block) -> bool {
    match block.statements.last() {
        Some(hir::Stmt::Return { .. } | hir::Stmt::Break | hir::Stmt::Continue) => true,
        Some(hir::Stmt::Block(inner)) => inner.tail.is_none() && statements_leave_terminated(inner),
        _ => false,
    }
}
