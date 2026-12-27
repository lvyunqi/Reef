//! `main` signature diagnostics.
//!
//! The shape walk, the sample selection and the `E1006` diagnostic for a
//! `main` that declares parameters or a return type, kept apart from the
//! rest of the checker because the help walks every other function body
//! to name the calls that the signature edit also changes.

use super::flow::collect_used_names;
use super::*;

#[cfg(test)]
pub(crate) static USE_WALKS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
#[cfg(test)]
pub(crate) static USE_SKIPS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Where the body uses a call to `main`, so a signature change can name the
/// edit for each shape: a call with arguments, a call whose result is used in
/// an expression or initializer, or a parameter that the body writes.
#[derive(Default)]
struct MainCallShape {
    with_arg: bool,
    /// Whether a call to `main` from another function passes arguments, so
    /// a removed parameter needs each call site's arguments removed too.
    other_with_arg: bool,
    /// Whether another function consumes a `main` result as a value in a
    /// `let` initializer or expression, so the signature change must name
    /// that replacement as well.
    other_let_types: Vec<Option<HType>>,
    other_expr_types: Vec<Option<HType>>,
    /// Required types of `let` initializers that consume a `main` result;
    /// `None` stands for an unannotated binding.
    let_types: Vec<Option<HType>>,
    /// Required types of other expressions that consume a `main` result.
    expr_types: Vec<Option<HType>>,
    /// Names of parameters the body assigns to, so only those replacement
    /// locals become mutable.
    written: Vec<String>,
}

/// What a `main` call result would have to produce at one use.
#[derive(Clone, Copy)]
enum MainUse {
    /// A `let` initializer, with the annotation when the binding has one.
    Let(Option<HType>),
    /// Any other expression position, with a required type when the position
    /// constrains it (condition, operand, function argument).
    Expr(Option<HType>),
}

/// The type a literal, a visible binding or a simple operator-typed
/// expression fixes from its syntax and visible scope alone. Shared by
/// `main_call_shape` and the binding-use walk (`name_use_in`), so an
/// equality sibling or an assigned value resolves variables, parameters,
/// local bindings and calls the same way (the sibling's type is read from the same syntactic view
/// everywhere).
/// `locals` is the visible scope, innermost last; a shadowing binding with
/// no known type hides the outer name rather than falling through to it.
pub(super) fn syntactic_type(
    expr: &ast::Expr,
    locals: &[(String, Option<HType>)],
    functions: &HashMap<String, usize>,
    program: &ast::Program,
) -> Option<HType> {
    match &expr.kind {
        ast::ExprKind::Int(_) => Some(HType::Int),
        ast::ExprKind::Bool(_) => Some(HType::Bool),
        ast::ExprKind::Paren(inner) => syntactic_type(inner, locals, functions, program),
        ast::ExprKind::Unary { op, .. } => Some(HType::unary_result(*op)),
        ast::ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
        ast::ExprKind::Var { name, .. } => locals
            .iter()
            .rev()
            .find(|(local, _)| local == name)
            .and_then(|(_, ty)| *ty),
        ast::ExprKind::Call { name, .. } => functions.get(name.as_str()).and_then(|&index| {
            program.functions[index].return_type.map(|ty| match ty {
                ast::Type::Int => HType::Int,
                ast::Type::Bool => HType::Bool,
            })
        }),
        _ => None,
    }
}

/// The type a visible binding requires of an assigned value, shared by
/// `main_call_shape` and the binding-use walk so both resolve an assignment
/// target the same way: `locals` is the visible scope, innermost last, and
/// a shadowing binding with no known type hides the outer name.
pub(super) fn assignment_target_type(
    locals: &[(String, Option<HType>)],
    name: &str,
) -> Option<HType> {
    locals
        .iter()
        .rev()
        .find(|(local, _)| local == name)
        .and_then(|(_, ty)| *ty)
}

fn main_call_shape(
    block: &ast::Block,
    param_names: &[(String, HType)],
    functions: &HashMap<String, usize>,
    program: &ast::Program,
) -> MainCallShape {
    let mut shape = MainCallShape::default();
    fn param_type(ty: ast::Type) -> HType {
        match ty {
            ast::Type::Int => HType::Int,
            ast::Type::Bool => HType::Bool,
        }
    }
    fn visit(
        expr: &ast::Expr,
        shape: &mut MainCallShape,
        use_kind: Option<MainUse>,
        locals: &[(String, Option<HType>)],
        functions: &HashMap<String, usize>,
        program: &ast::Program,
    ) {
        match &expr.kind {
            ExprKind::Call { name, args, .. } => {
                if name == "main" {
                    if !args.is_empty() {
                        shape.with_arg = true;
                    }
                    // A discarded statement or an already compatible unit
                    // tail needs no replacement for the call's result.
                    match use_kind {
                        Some(MainUse::Let(ty)) => shape.let_types.push(ty),
                        Some(MainUse::Expr(ty)) => shape.expr_types.push(ty),
                        None => {}
                    }
                } else {
                    let param_types: Option<Vec<HType>> =
                        functions.get(name.as_str()).map(|&index| {
                            program.functions[index]
                                .params
                                .iter()
                                .map(|p| param_type(p.ty))
                                .collect()
                        });
                    for (i, arg) in args.iter().enumerate() {
                        let ty = param_types.as_ref().and_then(|v| v.get(i).copied());
                        visit(
                            arg,
                            shape,
                            Some(MainUse::Expr(ty)),
                            locals,
                            functions,
                            program,
                        );
                    }
                }
            }
            ExprKind::Print { args, .. } => {
                for arg in args {
                    visit(
                        arg,
                        shape,
                        Some(MainUse::Expr(None)),
                        locals,
                        functions,
                        program,
                    );
                }
            }
            ExprKind::Paren(inner) => visit(inner, shape, use_kind, locals, functions, program),
            ExprKind::Unary { op, operand, .. } => {
                let ty = Some(HType::unary_result(*op));
                visit(
                    operand,
                    shape,
                    Some(MainUse::Expr(ty)),
                    locals,
                    functions,
                    program,
                );
            }
            ExprKind::Binary { op, lhs, rhs, .. } => {
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    // An equality operand takes the sibling's type when that
                    // type is clear from syntax; an unknown sibling leaves
                    // the choice open but the operand is still consumed.
                    let lhs_type = syntactic_type(lhs, locals, functions, program);
                    let rhs_type = syntactic_type(rhs, locals, functions, program);
                    visit(
                        lhs,
                        shape,
                        Some(MainUse::Expr(rhs_type)),
                        locals,
                        functions,
                        program,
                    );
                    visit(
                        rhs,
                        shape,
                        Some(MainUse::Expr(lhs_type)),
                        locals,
                        functions,
                        program,
                    );
                } else {
                    let ty = Some(HType::binary_operand(*op));
                    visit(
                        lhs,
                        shape,
                        Some(MainUse::Expr(ty)),
                        locals,
                        functions,
                        program,
                    );
                    visit(
                        rhs,
                        shape,
                        Some(MainUse::Expr(ty)),
                        locals,
                        functions,
                        program,
                    );
                }
            }
            _ => {}
        }
    }
    /// `tail_consumed` is true for the function body's own tail, whose value
    /// the declared return type consumes; a nested block's tail is discarded
    /// and a `main(...)` call there needs no replacement.
    fn walk(
        block: &ast::Block,
        shape: &mut MainCallShape,
        params: &[String],
        scope_in: &[(String, Option<HType>)],
        functions: &HashMap<String, usize>,
        program: &ast::Program,
        tail_consumed: bool,
        function_return: Option<HType>,
    ) {
        // Bindings visible in this block: the enclosing scope plus each `let`
        // as it is passed. A `let` initializer is visited before its own
        // binding is added, so `let x = x;` reads the earlier binding.
        let mut scope: Vec<(String, Option<HType>)> = scope_in.to_vec();
        // A name no statement or tail in this block's subtree reads needs no
        // binding-use walk at all: its uses are empty by construction. The
        // set is collected once per block, on the first unannotated `main()`
        // binding, so many such bindings do not each rescan the block.
        let mut mentions: Option<std::collections::HashSet<String>> = None;
        for statement in &block.statements {
            match statement {
                Stmt::Let { name, init, ty, .. } => {
                    // An unannotated binding initialized by `main()` takes
                    // the type its uses in this block require, so
                    // `let x = main(); x == true` replaces the call with a
                    // `Bool` value rather than the former return type.
                    let required = ty.map(param_type).or_else(|| {
                        if !is_main_call(init) {
                            return None;
                        }
                        let mentioned = mentions.get_or_insert_with(|| {
                            let mut set = std::collections::HashSet::new();
                            mentioned_names(block, &mut set);
                            set
                        });
                        if !mentioned.contains(name.as_str()) {
                            #[cfg(test)]
                            USE_SKIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            return None;
                        }
                        #[cfg(test)]
                        USE_WALKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let uses = name_use_in(
                            block,
                            name,
                            init,
                            function_return.unwrap_or(HType::Unit),
                            tail_consumed,
                            &scope,
                            functions,
                            program,
                        );
                        let needs_bool = uses.bool_read || uses.bool_write;
                        let needs_int = uses.int_read || uses.int_write;
                        match (needs_bool, needs_int) {
                            (true, false) => Some(HType::Bool),
                            (false, true) => Some(HType::Int),
                            _ => None,
                        }
                    });
                    visit(
                        init,
                        shape,
                        Some(MainUse::Let(required)),
                        &scope,
                        functions,
                        program,
                    );
                    let binding =
                        required.or_else(|| syntactic_type(init, &scope, functions, program));
                    scope.push((name.clone(), binding));
                }
                Stmt::Assign { name, value, .. } => {
                    if params.iter().any(|param| param == name) && !shape.written.contains(name) {
                        shape.written.push(name.clone());
                    }
                    // The assigned value must fit the binding's type, so a
                    // `main()` assigned to a `Bool` local names `false`
                    // rather than the former return type.
                    let target_type = assignment_target_type(&scope, name);
                    visit(
                        value,
                        shape,
                        Some(MainUse::Expr(target_type)),
                        &scope,
                        functions,
                        program,
                    );
                }
                Stmt::Expr { expr: inner } => {
                    // An expression statement discards the call's result.
                    visit(inner, shape, None, &scope, functions, program)
                }
                Stmt::Block(body) => walk(
                    body,
                    shape,
                    params,
                    &scope,
                    functions,
                    program,
                    false,
                    function_return,
                ),
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    for (cond, body) in branches {
                        visit(
                            cond,
                            shape,
                            Some(MainUse::Expr(Some(HType::Bool))),
                            &scope,
                            functions,
                            program,
                        );
                        walk(
                            body,
                            shape,
                            params,
                            &scope,
                            functions,
                            program,
                            false,
                            function_return,
                        );
                    }
                    if let Some(body) = else_block {
                        walk(
                            body,
                            shape,
                            params,
                            &scope,
                            functions,
                            program,
                            false,
                            function_return,
                        );
                    }
                }
                Stmt::While { cond, body } => {
                    visit(
                        cond,
                        shape,
                        Some(MainUse::Expr(Some(HType::Bool))),
                        &scope,
                        functions,
                        program,
                    );
                    walk(
                        body,
                        shape,
                        params,
                        &scope,
                        functions,
                        program,
                        false,
                        function_return,
                    );
                }
                Stmt::Loop { body } => walk(
                    body,
                    shape,
                    params,
                    &scope,
                    functions,
                    program,
                    false,
                    function_return,
                ),
                Stmt::Return {
                    value: Some(value), ..
                } => visit(
                    value,
                    shape,
                    Some(MainUse::Expr(function_return)),
                    &scope,
                    functions,
                    program,
                ),
                _ => {}
            }
        }
        if let Some(tail) = &block.tail {
            // A tail call to `main` in a function that returns no value
            // becomes a unit call, which already fits the repaired unit
            // tail, whether that function is `main` itself or another
            // unit function; in a function with a return type the call's
            // result is that function's value and must be replaced
            // A nested
            // block's tail is discarded, so a `main()` call directly in
            // it needs no replacement, but an operator inside that tail
            // still consumes the call's result and is visited.
            let tail_use = if !tail_consumed {
                None
            } else if is_main_call(tail) && function_return.is_none() {
                None
            } else {
                Some(MainUse::Expr(function_return))
            };
            visit(tail, shape, tail_use, &scope, functions, program);
        }
    }
    let main_params: Vec<String> = param_names.iter().map(|(name, _)| name.clone()).collect();
    let main_scope: Vec<(String, Option<HType>)> = param_names
        .iter()
        .map(|(name, ty)| (name.clone(), Some(*ty)))
        .collect();
    walk(
        block,
        &mut shape,
        &main_params,
        &main_scope,
        functions,
        program,
        true,
        None,
    );
    // A call to `main` in another function is part of the same signature
    // edit: after removing a parameter or a return type, that call must drop
    // the arguments or replace the consumed result. The
    // `main` declaration is looked up once, so a program with many functions
    // does not turn this walk into a quadratic scan.
    let main_declaration = main_function_in(program);
    for other in &program.functions {
        if std::ptr::eq(other, main_declaration) {
            continue;
        }
        let other_params: Vec<String> = other.params.iter().map(|p| p.name.clone()).collect();
        let other_scope: Vec<(String, Option<HType>)> = other
            .params
            .iter()
            .map(|p| {
                (
                    p.name.clone(),
                    Some(match p.ty {
                        ast::Type::Int => HType::Int,
                        ast::Type::Bool => HType::Bool,
                    }),
                )
            })
            .collect();
        let other_return = other.return_type.map(|ty| match ty {
            ast::Type::Int => HType::Int,
            ast::Type::Bool => HType::Bool,
        });
        let other_shape = {
            let mut s = MainCallShape::default();
            walk(
                &other.body,
                &mut s,
                &other_params,
                &other_scope,
                functions,
                program,
                true,
                other_return,
            );
            s
        };
        if other_shape.with_arg {
            shape.other_with_arg = true;
        }
        shape.other_let_types.extend(other_shape.let_types);
        shape.other_expr_types.extend(other_shape.expr_types);
    }
    shape
}

/// The `main` declaration of the program, for comparing it by pointer.
fn main_function_in(program: &ast::Program) -> &ast::Function {
    program
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("the checker already verified that `main` exists")
}

/// Collects every name the block (including its nested blocks) mentions as
/// a read or an assignment target, in one pass. A binding-use walk for a
/// name outside this set cannot find any use: reads of the tracked binding
/// and of its aliases all start from a `main()`-initialized binding named
/// here, so the set is a conservative filter for skipping the walk.
fn mentioned_names(block: &ast::Block, names: &mut std::collections::HashSet<String>) {
    fn walk_expr(expr: &ast::Expr, names: &mut std::collections::HashSet<String>) {
        match &expr.kind {
            ExprKind::Var { name, .. } => {
                names.insert(name.clone());
            }
            ExprKind::Paren(inner) => walk_expr(inner, names),
            ExprKind::Unary { operand, .. } => walk_expr(operand, names),
            ExprKind::Binary { lhs, rhs, .. } => {
                walk_expr(lhs, names);
                walk_expr(rhs, names);
            }
            ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
                for arg in args {
                    walk_expr(arg, names);
                }
            }
            _ => {}
        }
    }
    fn walk_stmt(statement: &ast::Stmt, names: &mut std::collections::HashSet<String>) {
        match statement {
            Stmt::Let { init, .. } => walk_expr(init, names),
            Stmt::Assign { name, value, .. } => {
                names.insert(name.clone());
                walk_expr(value, names);
            }
            Stmt::Expr { expr: inner } => walk_expr(inner, names),
            Stmt::Block(body) => mentioned_names(body, names),
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    walk_expr(cond, names);
                    mentioned_names(body, names);
                }
                if let Some(body) = else_block {
                    mentioned_names(body, names);
                }
            }
            Stmt::While { cond, body } => {
                walk_expr(cond, names);
                mentioned_names(body, names);
            }
            Stmt::Loop { body } => mentioned_names(body, names),
            Stmt::Return {
                value: Some(value), ..
            } => walk_expr(value, names),
            _ => {}
        }
    }
    for statement in &block.statements {
        walk_stmt(statement, names);
    }
    if let Some(tail) = &block.tail {
        walk_expr(tail, names);
    }
}

/// Whether `expr` is a call to `main`, possibly wrapped in parentheses.
fn is_main_call(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ExprKind::Paren(inner) => is_main_call(inner),
        ExprKind::Call { name, .. } => name == "main",
        _ => false,
    }
}

/// The value sample to name for a `main` call whose result is consumed: the
/// type the use requires when it is known, otherwise the function's own
/// former return type, and `0` when nothing constrains it.
fn main_sample(types: &[Option<HType>], former: Option<HType>) -> &'static str {
    if types.iter().any(|ty| *ty == Some(HType::Bool)) {
        return "false";
    }
    if types.iter().any(|ty| *ty == Some(HType::Int)) {
        return "0";
    }
    match former {
        Some(HType::Bool) => "false",
        _ => "0",
    }
}

/// The replacement clause for a group of `main` calls whose results are used.
/// When the group contains both a `Bool` use and an `Int` use, one universal
/// sample cannot satisfy both, so the clause names each type's value
/// ; otherwise it keeps the single-sample wording.
fn main_sample_clause(prefix: &str, types: &[Option<HType>], former: Option<HType>) -> String {
    let needs_bool = types.iter().any(|ty| *ty == Some(HType::Bool));
    let needs_int = types.iter().any(|ty| *ty == Some(HType::Int));
    if needs_bool && needs_int {
        format!(
            "{prefix} with `false` where a `Bool` is required and `0` where an `Int` is required"
        )
    } else {
        let sample = main_sample(types, former);
        format!("{prefix} with a value such as `{sample}`")
    }
}

pub(super) fn bad_main_signature(function: &ast::Function, program: &ast::Program) -> Diagnostic {
    let location = &function.name_loc;
    let param_names: Vec<(String, HType)> = function
        .params
        .iter()
        .map(|param| {
            (
                param.name.clone(),
                match param.ty {
                    ast::Type::Int => HType::Int,
                    ast::Type::Bool => HType::Bool,
                },
            )
        })
        .collect();
    let functions: HashMap<String, usize> = program
        .functions
        .iter()
        .enumerate()
        .map(|(index, f)| (f.name.clone(), index))
        .collect();
    let shape = main_call_shape(&function.body, &param_names, &functions, program);
    let mut used = HashSet::new();
    collect_used_names(&function.body, &mut used);
    let mut help = "declare `main` as `fn main() { ... }`".to_string();
    // A removed parameter that the body still reads must become a local
    // binding; one the body writes must be mutable, or the replacement
    // local would still be rejected by an immutable assignment. Only the
    // parameters actually written become mutable.
    let bindings: Vec<String> = function
        .params
        .iter()
        .filter(|param| used.contains(&param.name))
        .map(|param| {
            let mutability = if shape.written.contains(&param.name) {
                "mut "
            } else {
                ""
            };
            format!(
                "declare `let {mutability}{} = {};` inside `main` before its use",
                param.name,
                sample_value(ast_type(param.ty))
            )
        })
        .collect();
    if !bindings.is_empty() {
        help.push_str(", and ");
        help.push_str(&bindings.join(", "));
    }
    if function.return_type.is_some() {
        let has_tail = function.body.tail.is_some() && block_completes(&function.body);
        if has_tail || block_has_value_return(&function.body) {
            help.push_str(
                ", and print or remove the returned value in the body because `main` returns no value",
            );
        }
    }
    // Calls to `main` whose result is used must be replaced by a value, and
    // the binding they initialize stays, so a `let` initializer is not simply
    // dropped.
    let former = match function.return_type {
        Some(ast::Type::Int) => Some(HType::Int),
        Some(ast::Type::Bool) => Some(HType::Bool),
        None => None,
    };
    if shape.with_arg || shape.other_with_arg {
        help.push_str(", and remove the argument from every call to `main`");
    }
    let let_types: Vec<Option<HType>> = shape
        .let_types
        .iter()
        .chain(shape.other_let_types.iter())
        .copied()
        .collect();
    if !let_types.is_empty() {
        help.push_str(", and ");
        help.push_str(&main_sample_clause(
            "replace `main()` in the `let` initializer",
            &let_types,
            former,
        ));
    }
    let expr_types: Vec<Option<HType>> = shape
        .expr_types
        .iter()
        .chain(shape.other_expr_types.iter())
        .copied()
        .collect();
    if !expr_types.is_empty() {
        help.push_str(", and ");
        help.push_str(&main_sample_clause(
            "replace every other call to `main` whose result is used",
            &expr_types,
            former,
        ));
    }
    help.push('.');
    Diagnostic::new(
        codes::E1006,
        *location,
        "`main` must take no parameters and declare no return type",
        "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help,
    )
}

#[cfg(test)]
mod rescans {
    use super::{USE_SKIPS, USE_WALKS};
    use crate::lexer::lex;
    use crate::parser::parse;
    use crate::sema::check;
    use std::sync::atomic::Ordering;

    fn first_help(source: &str) -> Option<String> {
        let tokens = lex(source).ok()?;
        let program = parse(&tokens).ok()?;
        check(&program).err().map(|d| d.help)
    }

    // A block with several unannotated `main()` bindings whose names the
    // block never reads must skip every binding-use walk, and still name
    // the former return type as the replacement sample.
    #[test]
    fn unmentioned_bindings_skip_the_binding_use_walk() {
        let source = "fn main() -> Int {
    let a = main();
    let b = main();
    let c = main();
    let d = main();
    0
}";
        USE_WALKS.store(0, Ordering::Relaxed);
        USE_SKIPS.store(0, Ordering::Relaxed);
        let help = first_help(source).expect("rejected");
        assert!(
            USE_SKIPS.load(Ordering::Relaxed) >= 4,
            "four unmentioned bindings skip: {}",
            USE_SKIPS.load(Ordering::Relaxed)
        );
        assert_eq!(
            USE_WALKS.load(Ordering::Relaxed),
            0,
            "no mentioned binding to walk"
        );
        assert!(help.contains("with a value such as `0`"), "{}", help);

        // A block where the bindings are read still walks each one.
        let source = "fn main() -> Int {
    let a = main();
    let b = main();
    print(a + b);
    0
}";
        USE_WALKS.store(0, Ordering::Relaxed);
        USE_SKIPS.store(0, Ordering::Relaxed);
        let _ = first_help(source);
        assert!(
            USE_WALKS.load(Ordering::Relaxed) >= 2,
            "mentioned bindings walk: {}",
            USE_WALKS.load(Ordering::Relaxed)
        );
        assert_eq!(
            USE_SKIPS.load(Ordering::Relaxed),
            0,
            "no skip when every binding is read"
        );
    }
}
