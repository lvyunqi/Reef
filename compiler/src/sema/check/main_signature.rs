//! `main` signature diagnostics.
//!
//! The shape walk, the sample selection and the `E1006` diagnostic for a
//! `main` that declares parameters or a return type, kept apart from the
//! rest of the checker because the help walks every other function body
//! to name the calls that the signature edit also changes.

use super::flow::{ParamUses, body_summary, collect_param_uses};
use super::scope::VisibleScope;
use super::*;

#[cfg(test)]
std::thread_local! {
    pub(crate) static USE_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static USE_SKIPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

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
    locals: &VisibleScope,
    functions: &HashMap<String, usize>,
    program: &ast::Program,
    records: &RecordTable,
    type_param: Option<&str>,
) -> Option<HType> {
    match &expr.kind {
        ast::ExprKind::Int(_) => Some(HType::Int),
        ast::ExprKind::Bool(_) => Some(HType::Bool),
        ast::ExprKind::Paren(inner) => {
            syntactic_type(inner, locals, functions, program, records, type_param)
        }
        ast::ExprKind::Unary { op, .. } => Some(HType::unary_operand(*op)),
        ast::ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
        ast::ExprKind::Var { name, .. } => locals.lookup(name),
        ast::ExprKind::Call { name, .. } => functions.get(name.as_str()).and_then(|&index| {
            program.functions[index]
                .return_type
                .and_then(|ty| type_hint(ty, records, type_param))
        }),
        _ => None,
    }
}

/// The semantic type of an annotation in a binding-use walk, or `None` when
/// the annotation mentions `type_param`. With `type_param == None` (ordinary
/// checking) this is exactly `ast_type`, preserving golden help text.
pub(super) fn binding_type_hint(
    ty: ast::Type,
    records: &RecordTable,
    type_param: Option<&str>,
) -> Option<HType> {
    match type_param {
        Some(tp) => type_hint(ty, records, Some(tp)),
        None => Some(ast_type(ty, records)),
    }
}

/// Whether the written type mentions the generic type parameter `tp`.
fn mentions_param(ty: ast::Type, tp: &str) -> bool {
    match ty {
        ast::Type::Record(name, _) => name == tp,
        ast::Type::Option(inner, _) => mentions_param(*inner, tp),
        ast::Type::Result(ok, err, _) => mentions_param(*ok, tp) || mentions_param(*err, tp),
        ast::Type::Int | ast::Type::Bool => false,
    }
}

/// The semantic type of a written type when it is already resolved, or
/// `None` for an unknown record name or a type mentioning `type_param`.
pub(super) fn type_hint(
    ty: ast::Type,
    records: &RecordTable,
    type_param: Option<&str>,
) -> Option<HType> {
    if type_param.is_some_and(|tp| mentions_param(ty, tp)) {
        return None;
    }
    match ty {
        ast::Type::Int => Some(HType::Int),
        ast::Type::Bool => Some(HType::Bool),
        ast::Type::Record(name, _) => match records.get(name) {
            Some(record) => Some(HType::Record(record)),
            None => records.variant(name).map(HType::Variant),
        },
        ast::Type::Option(inner, _) => type_hint(*inner, records, type_param)
            .map(|inner| HType::Variant(records.option(inner))),
        ast::Type::Result(ok, err, location) => {
            let ok_ty = type_hint(*ok, records, type_param)?;
            let err_ty = type_hint(*err, records, type_param)?;
            records
                .result_checked(ok_ty, err_ty, location)
                .ok()
                .map(HType::Variant)
        }
    }
}

/// The type a visible binding requires of an assigned value, shared by
/// `main_call_shape` and the binding-use walk so both resolve an assignment
/// target the same way: `locals` is the visible scope, innermost last, and
/// a shadowing binding with no known type hides the outer name.
pub(super) fn assignment_target_type(locals: &VisibleScope, name: &str) -> Option<HType> {
    locals.lookup(name)
}

/// The value type an annotation on a `main` parameter or return names,
/// shared by the shape walk and its callers.
fn main_param_type(ty: ast::Type, records: &RecordTable) -> HType {
    ast_type(ty, records)
}

/// Visits an expression in a `main` shape walk: records the `main()` uses
/// under it and recurses into operands and arguments with the type each
/// position consumes.
/// The program declarations a `main` shape walk reads without changing
/// them: the function index, the AST program and the resolved record types.
#[derive(Clone, Copy)]
struct MainContext<'a> {
    functions: &'a HashMap<String, usize>,
    program: &'a ast::Program,
    records: &'a RecordTable,
}

fn visit_main_uses(
    expr: &ast::Expr,
    shape: &mut MainCallShape,
    use_kind: Option<MainUse>,
    locals: &VisibleScope,
    context: MainContext<'_>,
) {
    let mut walk = MainUseWalk {
        shape,
        locals,
        context,
    };
    walk.visit(expr, use_kind);
}

/// One `visit_main_uses()` recursion: the mutable shape being collected and
/// the read-only program facts every recursive call shares.
struct MainUseWalk<'a> {
    shape: &'a mut MainCallShape,
    locals: &'a VisibleScope,
    context: MainContext<'a>,
}

impl MainUseWalk<'_> {
    /// Visits `expr` under `use_kind`: dispatches on the expression kind.
    fn visit(&mut self, expr: &ast::Expr, use_kind: Option<MainUse>) {
        match &expr.kind {
            ExprKind::Call { name, args, .. } => self.call_uses(name, args, use_kind),
            ExprKind::Print { args, .. } => self.print_uses(args),
            ExprKind::Paren(inner) => self.visit(inner, use_kind),
            ExprKind::Unary { op, operand, .. } => self.unary_uses(*op, operand),
            ExprKind::Binary { op, lhs, rhs, .. } => self.binary_uses(*op, lhs, rhs),
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    self.visit(cond, Some(MainUse::Expr(Some(HType::Bool))));
                    self.block_uses(body, use_kind, None);
                }
                if let Some(body) = else_block {
                    self.block_uses(body, use_kind, None);
                }
            }
            ExprKind::Block(body) => self.block_uses(body, use_kind, None),
            ExprKind::Construct { fields, .. } => {
                for field in fields {
                    self.visit(&field.value, Some(MainUse::Expr(None)));
                }
            }
            ExprKind::Field { base, .. } => self.visit(base, Some(MainUse::Expr(None))),
            ExprKind::Case {
                value: Some(value), ..
            } => self.visit(value, Some(MainUse::Expr(None))),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.visit(scrutinee, Some(MainUse::Expr(None)));
                for arm in arms {
                    let binding = match &arm.pattern.kind {
                        ast::PatternKind::Case {
                            binding: Some((bname, _)),
                            ..
                        } => Some(bname.as_str()),
                        _ => None,
                    };
                    self.block_uses(&arm.body, use_kind, binding);
                }
            }
            _ => {}
        }
    }

    /// Visits the statements and tail of a block whose result is used as
    /// `use_kind`: a continuing tail carries the use to its expressions and
    /// the statements are walked for their own uses.
    fn block_uses(
        &mut self,
        body: &ast::Block,
        use_kind: Option<MainUse>,
        extra_local: Option<&str>,
    ) {
        let mut walk = MainWalk {
            block: body,
            scope: self.locals.clone(),
            mentions: None,
            context: self.context,
            tail_consumed: false,
            function_return: None,
        };
        if let Some(name) = extra_local {
            walk.scope.push(name.to_string(), None);
        }
        for statement in &body.statements {
            walk.statement(statement, self.shape);
        }
        if let Some(tail) = &body.tail {
            self.visit(tail, use_kind);
        }
    }

    /// Visits a call expression: a `main` call records the type its position
    /// consumes, and any other call visits its arguments with the callee's
    /// parameter types.
    fn call_uses(&mut self, name: &str, args: &[ast::Expr], use_kind: Option<MainUse>) {
        if name == "main" {
            if !args.is_empty() {
                self.shape.with_arg = true;
            }
            // A discarded statement or an already compatible unit
            // tail needs no replacement for the call's result.
            match use_kind {
                Some(MainUse::Let(ty)) => self.shape.let_types.push(ty),
                Some(MainUse::Expr(ty)) => self.shape.expr_types.push(ty),
                None => {}
            }
        } else {
            let param_types: Option<Vec<HType>> = self.context.functions.get(name).map(|&index| {
                self.context.program.functions[index]
                    .params
                    .iter()
                    .map(|p| main_param_type(p.ty, self.context.records))
                    .collect()
            });
            for (i, arg) in args.iter().enumerate() {
                let ty = param_types.as_ref().and_then(|v| v.get(i).copied());
                self.visit(arg, Some(MainUse::Expr(ty)));
            }
        }
    }

    /// Visits the arguments of a `print` call, each in an untyped position.
    fn print_uses(&mut self, args: &[ast::Expr]) {
        for arg in args {
            self.visit(arg, Some(MainUse::Expr(None)));
        }
    }

    /// Visits the operand of a unary operator, which requires the operator's
    /// result type.
    fn unary_uses(&mut self, op: UnOp, operand: &ast::Expr) {
        let ty = Some(HType::unary_operand(op));
        self.visit(operand, Some(MainUse::Expr(ty)));
    }

    /// Visits both operands of a binary operator: an equality operand takes
    /// the sibling's syntactic type when that type is clear, and any other
    /// operator requires its own operand type.
    fn binary_uses(&mut self, op: BinOp, lhs: &ast::Expr, rhs: &ast::Expr) {
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            // An equality operand takes the sibling's type when that
            // type is clear from syntax; an unknown sibling leaves
            // the choice open but the operand is still consumed.
            let lhs_type = syntactic_type(
                lhs,
                self.locals,
                self.context.functions,
                self.context.program,
                self.context.records,
                None,
            );
            let rhs_type = syntactic_type(
                rhs,
                self.locals,
                self.context.functions,
                self.context.program,
                self.context.records,
                None,
            );
            self.visit(lhs, Some(MainUse::Expr(rhs_type)));
            self.visit(rhs, Some(MainUse::Expr(lhs_type)));
        } else {
            let ty = HType::binary_operand_rule(op).exact_type();
            self.visit(lhs, Some(MainUse::Expr(ty)));
            self.visit(rhs, Some(MainUse::Expr(ty)));
        }
    }
}

/// Walks a function body for `main()` uses, tracking the visible binding
/// scope and whether the block's tail value is consumed. `tail_consumed` is
/// true for the function body's own tail, whose value the declared return
/// type consumes; a nested block's tail is discarded and a `main(...)` call
/// there needs no replacement.
fn walk_main_uses(
    block: &ast::Block,
    shape: &mut MainCallShape,
    scope_in: &VisibleScope,
    context: MainContext<'_>,
    tail_consumed: bool,
    function_return: Option<HType>,
) {
    let mut walk = MainWalk {
        block,
        scope: scope_in.clone(),
        mentions: None,
        context,
        tail_consumed,
        function_return,
    };
    walk.run(shape);
}

/// One walk over a function body for `main()` uses: the block, the bindings
/// visible inside it, and the facts a statement or tail consults. The
/// collected shape is passed to each step so the walk can read its own
/// bindings while updating the shape.
struct MainWalk<'a> {
    block: &'a ast::Block,
    scope: VisibleScope,
    /// A name no statement or tail in this block's subtree reads needs no
    /// binding-use walk at all: its uses are empty by construction. The
    /// set is collected once per block, on the first unannotated `main()`
    /// binding, so many such bindings do not each rescan the block.
    mentions: Option<std::collections::HashSet<String>>,
    context: MainContext<'a>,
    tail_consumed: bool,
    function_return: Option<HType>,
}

impl MainWalk<'_> {
    /// Walks every statement of the block, then its tail value.
    fn run(&mut self, shape: &mut MainCallShape) {
        for statement in &self.block.statements {
            self.statement(statement, shape);
        }
        self.tail(shape);
    }

    /// Walks one statement, passing each `main()` call the use the
    /// statement's position requires.
    fn statement(&mut self, statement: &ast::Stmt, shape: &mut MainCallShape) {
        match statement {
            Stmt::Let { name, init, ty, .. } => self.let_statement(name, init, *ty, shape),
            Stmt::Assign { name, value, .. } => {
                // The assigned value must fit the binding's type, so a
                // `main()` assigned to a `Bool` local names `false`
                // rather than the former return type.
                let target_type = assignment_target_type(&self.scope, name);
                visit_main_uses(
                    value,
                    shape,
                    Some(MainUse::Expr(target_type)),
                    &self.scope,
                    self.context,
                );
            }
            Stmt::Expr { expr: inner } => self.discarded_use(inner, None, shape),
            Stmt::Discard { expr: inner, .. } => {
                // A `discard` consumes its expression's value: after `main`
                // is declared without a return type the call would yield unit
                // and the discard would be E1105, so such a call is named
                // like a used result and replaced by a value.
                self.discarded_use(inner, Some(MainUse::Expr(None)), shape);
            }
            Stmt::Block(body) => self.nested(body, shape),
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    self.visit_condition(cond, shape);
                    self.nested(body, shape);
                }
                if let Some(body) = else_block {
                    self.nested(body, shape);
                }
            }
            Stmt::While { cond, body } => {
                self.visit_condition(cond, shape);
                self.nested(body, shape);
            }
            Stmt::Loop { body } => self.nested(body, shape),
            Stmt::Return {
                value: Some(value), ..
            } => visit_main_uses(
                value,
                shape,
                Some(MainUse::Expr(self.function_return)),
                &self.scope,
                self.context,
            ),
            _ => {}
        }
    }

    /// Visits a `let` initializer and pushes the binding into the walk's
    /// scope: an unannotated binding initialized by `main()` takes the type
    /// its uses in this block require, so `let x = main(); x == true`
    /// replaces the call with a `Bool` value rather than the former return
    /// type.
    fn let_statement(
        &mut self,
        name: &str,
        init: &ast::Expr,
        ty: Option<ast::Type>,
        shape: &mut MainCallShape,
    ) {
        let required = ty
            .map(|ty| main_param_type(ty, self.context.records))
            .or_else(|| self.inferred_let_type(name, init));
        visit_main_uses(
            init,
            shape,
            Some(MainUse::Let(required)),
            &self.scope,
            self.context,
        );
        let binding = required.or_else(|| {
            syntactic_type(
                init,
                &self.scope,
                self.context.functions,
                self.context.program,
                self.context.records,
                None,
            )
        });
        self.scope.push(name.to_string(), binding);
    }

    /// Visits a statement condition, which consumes a `Bool`.
    fn visit_condition(&mut self, cond: &ast::Expr, shape: &mut MainCallShape) {
        visit_main_uses(
            cond,
            shape,
            Some(MainUse::Expr(Some(HType::Bool))),
            &self.scope,
            self.context,
        );
    }

    /// Visits an expression whose statement value is discarded or consumed
    /// by `discard`: `use_kind` is `None` for an expression statement and
    /// `Some(MainUse::Expr(None))` for a `discard`.
    fn discarded_use(
        &mut self,
        inner: &ast::Expr,
        use_kind: Option<MainUse>,
        shape: &mut MainCallShape,
    ) {
        visit_main_uses(inner, shape, use_kind, &self.scope, self.context);
    }

    /// Walks a nested block whose tail value is discarded.
    fn nested(&mut self, body: &ast::Block, shape: &mut MainCallShape) {
        walk_main_uses(
            body,
            shape,
            &self.scope,
            self.context,
            false,
            self.function_return,
        );
    }

    /// The type an unannotated `let x = main();` binding takes from how
    /// this block's subtree uses `x`, or `None` when the uses require no
    /// single type (or the name is never mentioned, skipping the walk).
    fn inferred_let_type(&mut self, name: &str, init: &ast::Expr) -> Option<HType> {
        if !is_main_call(init) {
            return None;
        }
        let block = self.block;
        let mentioned = self.mentions.get_or_insert_with(|| {
            let mut set = std::collections::HashSet::new();
            mentioned_names(block, &mut set);
            set
        });
        if !mentioned.contains(name) {
            #[cfg(test)]
            USE_SKIPS.with(|count| count.set(count.get() + 1));
            return None;
        }
        #[cfg(test)]
        USE_WALKS.with(|count| count.set(count.get() + 1));
        let uses = name_use_in(
            block,
            name,
            init,
            self.function_return,
            self.tail_consumed,
            &self.scope,
            UseLookup {
                functions: self.context.functions,
                program: self.context.program,
                records: self.context.records,
                type_param: None,
            },
        );
        let needs_bool = uses.bool_read || uses.bool_write;
        let needs_int = uses.int_read || uses.int_write;
        match (needs_bool, needs_int) {
            (true, false) => Some(HType::Bool),
            (false, true) => Some(HType::Int),
            _ => None,
        }
    }

    /// Walks the block's tail value when it has one.
    fn tail(&mut self, shape: &mut MainCallShape) {
        let Some(tail) = &self.block.tail else {
            return;
        };
        // A tail call to `main` in a function that returns no value
        // becomes a unit call, which already fits the repaired unit
        // tail, whether that function is `main` itself or another
        // unit function; in a function with a return type the call's
        // result is that function's value and must be replaced.
        // A nested
        // block's tail is discarded, so a `main()` call directly in
        // it needs no replacement, but an operator inside that tail
        // still consumes the call's result and is visited.
        let tail_use =
            if !self.tail_consumed || (is_main_call(tail) && self.function_return.is_none()) {
                None
            } else {
                Some(MainUse::Expr(self.function_return))
            };
        visit_main_uses(tail, shape, tail_use, &self.scope, self.context);
    }
}

fn main_call_shape(
    block: &ast::Block,
    param_names: &[(String, HType)],
    context: MainContext<'_>,
) -> MainCallShape {
    let mut shape = MainCallShape::default();
    let main_scope = VisibleScope::from_bindings(
        param_names
            .iter()
            .map(|(name, ty)| (name.clone(), Some(*ty))),
    );
    walk_main_uses(block, &mut shape, &main_scope, context, true, None);
    // A call to `main` in another function is part of the same signature
    // edit: after removing a parameter or a return type, that call must drop
    // the arguments or replace the consumed result. The
    // `main` declaration is looked up once, so a program with many functions
    // does not turn this walk into a quadratic scan.
    let main_declaration = main_function_in(context.program);
    for other in &context.program.functions {
        if std::ptr::eq(other, main_declaration) {
            continue;
        }
        let other_scope = VisibleScope::from_bindings(
            other
                .params
                .iter()
                .map(|p| (p.name.clone(), Some(ast_type(p.ty, context.records)))),
        );
        let other_return = other.return_type.map(|ty| ast_type(ty, context.records));
        let other_shape = {
            let mut s = MainCallShape::default();
            walk_main_uses(
                &other.body,
                &mut s,
                &other_scope,
                context,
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
            ExprKind::If {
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
            ExprKind::Block(body) => mentioned_names(body, names),
            ExprKind::Construct { fields, .. } => {
                for field in fields {
                    walk_expr(&field.value, names);
                }
            }
            ExprKind::Field { base, .. } => walk_expr(base, names),
            ExprKind::Case {
                value: Some(value), ..
            } => walk_expr(value, names),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                walk_expr(scrutinee, names);
                for arm in arms {
                    mentioned_names(&arm.body, names);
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
            Stmt::Expr { expr: inner } | Stmt::Discard { expr: inner, .. } => {
                walk_expr(inner, names)
            }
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
    if types.contains(&Some(HType::Bool)) {
        return "false";
    }
    if types.contains(&Some(HType::Int)) {
        return "0";
    }
    match former {
        Some(HType::Bool) => "false",
        Some(HType::Record(record)) => record.sample,
        Some(HType::Variant(variant)) => variant.sample,
        _ => "0",
    }
}

/// The replacement clause for a group of `main` calls whose results are used.
/// When the group contains both a `Bool` use and an `Int` use, one universal
/// sample cannot satisfy both, so the clause names each type's value
/// ; otherwise it keeps the single-sample wording.
fn main_sample_clause(prefix: &str, types: &[Option<HType>], former: Option<HType>) -> String {
    let needs_bool = types.contains(&Some(HType::Bool));
    let needs_int = types.contains(&Some(HType::Int));
    if needs_bool && needs_int {
        format!(
            "{prefix} with `false` where a `Bool` is required and `0` where an `Int` is required"
        )
    } else {
        let sample = main_sample(types, former);
        format!("{prefix} with a value such as `{sample}`")
    }
}

pub(super) fn bad_main_signature(
    function: &ast::Function,
    program: &ast::Program,
    records: &RecordTable,
) -> Diagnostic {
    let location = &function.name_loc;
    let param_names: Vec<(String, HType)> = function
        .params
        .iter()
        .map(|param| (param.name.clone(), ast_type(param.ty, records)))
        .collect();
    let functions: HashMap<String, usize> = program
        .functions
        .iter()
        .enumerate()
        .map(|(index, f)| (f.name.clone(), index))
        .collect();
    let shape = main_call_shape(
        &function.body,
        &param_names,
        MainContext {
            functions: &functions,
            program,
            records,
        },
    );
    let param_names_only: Vec<String> = function
        .params
        .iter()
        .map(|param| param.name.clone())
        .collect();
    let param_uses = collect_param_uses(&function.body, &param_names_only);
    let former = function.return_type.map(|ty| ast_type(ty, records));
    let mut help = "declare `main` as `fn main() { ... }`".to_string();
    for clause in main_binding_help(function, &param_uses, records)
        .into_iter()
        .chain(main_return_help(function))
        .chain(main_call_help(&shape, former))
    {
        help = join_help(&help, HelpJoin::And, &clause);
    }
    help = join_help(&help, HelpJoin::Comma, "");
    Diagnostic::new(
        codes::E1006,
        *location,
        "`main` must take no parameters and declare no return type",
        "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help,
    )
}

/// The `let` bindings the removed parameters need, as one optional help
/// clause. A removed parameter the body still reads must become a local
/// binding, and one the body writes must be mutable or the replacement
/// local would still be rejected by an immutable assignment. Only
/// parameters actually read or written while visible count, so a `let`
/// that shadows a parameter does not keep it alive or make it mutable.
fn main_binding_help(
    function: &ast::Function,
    param_uses: &ParamUses,
    records: &RecordTable,
) -> Option<String> {
    let bindings: Vec<String> = function
        .params
        .iter()
        .filter(|param| {
            param_uses.read.contains(&param.name) || param_uses.written.contains(&param.name)
        })
        .map(|param| {
            let mutability = if param_uses.written.contains(&param.name) {
                "mut "
            } else {
                ""
            };
            format!(
                "declare `let {mutability}{} = {};` inside `main` before its use",
                param.name,
                sample_value(ast_type(param.ty, records))
            )
        })
        .collect();
    if bindings.is_empty() {
        None
    } else {
        Some(bindings.join(", "))
    }
}

/// The step for a declared return type whose body returns or tails a value.
fn main_return_help(function: &ast::Function) -> Option<String> {
    let _ = function.return_type?;
    let body = body_summary(&function.body, &function.name);
    let has_tail = body.has_tail && body.completes;
    if has_tail || body.value_returns > 0 {
        Some(
            "print or remove the returned value in the body because `main` returns no value"
                .to_string(),
        )
    } else {
        None
    }
}

/// The calls to `main` that must change: an argument removed, and a used
/// result replaced by a sample value.
fn main_call_help(shape: &MainCallShape, former: Option<HType>) -> Vec<String> {
    let mut steps = Vec::new();
    if shape.with_arg || shape.other_with_arg {
        steps.push("remove the argument from every call to `main`".to_string());
    }
    let let_types: Vec<Option<HType>> = shape
        .let_types
        .iter()
        .chain(shape.other_let_types.iter())
        .copied()
        .collect();
    if !let_types.is_empty() {
        steps.push(main_sample_clause(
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
        steps.push(main_sample_clause(
            "replace every other call to `main` whose result is used",
            &expr_types,
            former,
        ));
    }
    steps
}

#[cfg(test)]
mod rescans {
    use super::{USE_SKIPS, USE_WALKS};
    use crate::lexer::lex;
    use crate::parser::parse;
    use crate::sema::check;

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
        USE_WALKS.with(|c| c.set(0));
        USE_SKIPS.with(|c| c.set(0));
        let help = first_help(source).expect("rejected");
        assert!(
            USE_SKIPS.with(|c| c.get()) >= 4,
            "four unmentioned bindings skip: {}",
            USE_SKIPS.with(|c| c.get())
        );
        assert_eq!(
            USE_WALKS.with(|c| c.get()),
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
        USE_WALKS.with(|c| c.set(0));
        USE_SKIPS.with(|c| c.set(0));
        let _ = first_help(source);
        assert!(
            USE_WALKS.with(|c| c.get()) >= 2,
            "mentioned bindings walk: {}",
            USE_WALKS.with(|c| c.get())
        );
        assert_eq!(
            USE_SKIPS.with(|c| c.get()),
            0,
            "no skip when every binding is read"
        );
    }
}
