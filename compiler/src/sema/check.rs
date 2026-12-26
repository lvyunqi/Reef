use std::collections::{HashMap, HashSet};

use crate::ast::{self, BinOp, ExprKind, Stmt, Type, UnOp};
use crate::diag::{Diagnostic, Location, codes};
use crate::hir::{self, HType};

/// The largest number of parameters one function declaration may have.
///
/// The backend addresses a block's parameters with a 16-bit index, so a list
/// longer than that cannot be compiled. The limit is set far below the
/// backend's own bound, where no hand-written declaration comes near it.
pub const MAX_FUNCTION_PARAMETERS: u32 = 1024;

/// Checks a parsed program and lowers it to the typed intermediate form.
pub fn check(program: &ast::Program) -> Result<hir::Program, Diagnostic> {
    let mut names: HashMap<String, usize> = HashMap::new();
    for (index, function) in program.functions.iter().enumerate() {
        if function.name == "print" {
            return Err(redeclare_print(&function.name_loc));
        }
        if names.contains_key(&function.name) {
            return Err(duplicate_function(&function.name_loc, &function.name));
        }
        names.insert(function.name.clone(), index);
    }

    let Some(&main_index) = names.get("main") else {
        return Err(missing_main());
    };
    let main_function = &program.functions[main_index];
    if !main_function.params.is_empty() || main_function.return_type.is_some() {
        return Err(bad_main_signature(main_function, program));
    }

    // The parameter-count limit is a declaration check: it runs over every
    // declaration before any body is checked, so an oversized declaration is
    // reported even when an earlier body would fail against it first.
    for function in program.functions.iter() {
        if function.params.len() > MAX_FUNCTION_PARAMETERS as usize {
            return Err(too_many_parameters(
                &function.params[MAX_FUNCTION_PARAMETERS as usize].name_loc,
                &function.name,
                function.params.len(),
            ));
        }
    }

    let mut functions = Vec::with_capacity(program.functions.len());
    for function in program.functions.iter() {
        functions.push(check_function(program, &names, function)?);
    }
    Ok(hir::Program { functions })
}

/// A variable binding currently in scope.
#[derive(Debug, Clone, Copy)]
struct Binding {
    ty: HType,
    slot: u32,
    mutable: bool,
}

/// Which surrounding position requires a value type, for the help of an
/// undefined name inside an operator operand (recheck9 item 1).
#[derive(Clone, Copy, PartialEq, Eq)]
enum NeedKind {
    /// An `if` or `while` condition, which must be `Bool`.
    Condition,
    /// The operand of `return`, which must have the function's return type.
    Return,
    /// The tail of a function body, which must have the declared return type.
    Tail,
    /// An expression checked against an explicit expected type.
    Expected,
    /// An operand of an enclosing operator, which needs the operator's
    /// operand type (recheck12 A1).
    Operand,
}

/// Where the expression being checked is used, so diagnostic help can name
/// an edit that is valid at that position (REQ-072).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// A statement expression or a block tail whose value is discarded.
    Discarded,
    /// The condition of `if` or `while`, which must be `Bool`.
    Condition,
    /// The operand of `return expr;`, whose type is the function's return
    /// type: `Return(HType)` names it so a help can say whether a value or
    /// a bare `return;` is required (recheck8 A6).
    Return(HType),
    /// An expression checked against an explicit expected type.
    Expected(HType),
    /// The initializer of an annotated `let` binding: the expression must
    /// produce the annotated type and a help that moves a call to a
    /// statement must still initialize the binding (recheck25 P2-04).
    ExpectedInit(HType),
    /// The tail expression of a function body that can complete normally,
    /// whose type is the function's declared return type (REQ-032). The
    /// help of a value-discarding mistake must keep a value of that type:
    /// moving a call or `print` to a statement leaves the function without
    /// its tail value (E1107), so the help names a statement plus a tail
    /// expression or explicit return of the declared type (recheck6 A3).
    Tail(HType),
    /// An operand of an operator that requires the operand to have the
    /// given type: unary `-` and `!`, arithmetic and ordering, and
    /// `&&`/`||`.
    Operand(HType),
    /// An operand of `==` or `!=`, which requires both operands to have
    /// the same type (`Int` or `Bool`); the other operand's type when it is
    /// already known.
    OperandSame(Option<HType>, bool),
    /// An operand of an operator whose own result type cannot satisfy the
    /// surrounding position (a condition, `return`, tail, or expected type).
    /// `wanted` is the operand type the operator requires when it is known,
    /// `needed` is the type the position needs, and `kind` names the
    /// position so the help can say how to satisfy it (recheck9 item 1).
    OperandCut {
        wanted: Option<HType>,
        /// The other operand's type when this cut records an operand of
        /// `==` or `!=` and the sibling was already checked; `None` for
        /// other operators and for a sibling whose type is not yet known
        /// (recheck21 P2-01).
        peer: Option<HType>,
        /// Whether that sibling call sits directly inside parentheses, so a
        /// help that moves it to a statement also names the unwrapping
        /// (recheck22 P3-01).
        peer_wrapped: bool,
        /// The type the surrounding operator itself produces, which the
        /// position rejects (recheck9 item 1).
        result: HType,
        /// The type the inner expression produces when its own operands are
        /// valid: the type a repaired operand or unit sibling must be
        /// replaced with, which is not the surrounding operator's result
        /// when the inner operator produces another type (recheck28 P2-02).
        own: HType,
        needed: HType,
        kind: NeedKind,
        /// Noun phrase naming the operation that produced `result`, such as
        /// "the comparison", for the help step.
        source: &'static str,
        /// Clause saying what that operation produces, such as "a comparison
        /// produces a `Bool`".
        produces: &'static str,
    },
    /// An expression with no type expectation of its own: an unannotated
    /// `let` initializer, a `print` argument, or an untyped operand.
    Value,
    /// The initializer of an unannotated `let` binding: the position needs a
    /// value type, and a help that moves a call or `print` to a statement
    /// must keep the binding, so it also names the value to initialize it
    /// with (recheck23 P2-05).
    Init,
}

/// A sample value of `ty` for a help sentence, such as `0` or `false`.
fn sample_value(ty: HType) -> &'static str {
    match ty {
        HType::Int => "0",
        HType::Bool => "false",
        HType::Unit => "()",
    }
}

/// A checker for one function body.
struct Checker<'a> {
    program: &'a ast::Program,
    names: &'a HashMap<String, usize>,
    /// The body of the function being checked, for help that must account
    /// for its returns and reachable tail (recheck25 P2-05).
    function_body: &'a ast::Block,
    /// Name of the function being checked, for recursive-call help.
    function_name: &'a str,
    scopes: Vec<HashMap<String, Binding>>,
    next_slot: u32,
    loop_depth: u32,
    return_type: HType,
    /// Whether this is the entry function. `main` cannot declare a return
    /// type, so a tail type mismatch needs a different help sentence.
    is_main: bool,
    /// The context of the expression currently being checked.
    context: Context,
    /// Whether the expression currently being checked is wrapped in at least
    /// one pair of parentheses, so an E1103 help that moves a call to a
    /// statement can also say to drop the parentheses (recheck12 A2).
    parenthesised: bool,
}

fn check_function<'a>(
    program: &'a ast::Program,
    names: &'a HashMap<String, usize>,
    function: &'a ast::Function,
) -> Result<hir::Function, Diagnostic> {
    let mut seen = HashSet::new();
    for param in &function.params {
        if !seen.insert(param.name.clone()) {
            return Err(duplicate_param(&param.name_loc, &param.name));
        }
    }
    let return_type = match function.return_type {
        Some(Type::Int) => HType::Int,
        Some(Type::Bool) => HType::Bool,
        None => HType::Unit,
    };

    let mut params = HashMap::new();
    for (slot, param) in function.params.iter().enumerate() {
        params.insert(
            param.name.clone(),
            Binding {
                ty: ast_type(param.ty),
                slot: slot as u32,
                mutable: false,
            },
        );
    }

    let mut checker = Checker {
        program,
        names,
        function_body: &function.body,
        function_name: &function.name,
        scopes: vec![params],
        next_slot: function.params.len() as u32,
        loop_depth: 0,
        return_type,
        is_main: function.name == "main",
        context: Context::Value,
        parenthesised: false,
    };

    // The function body's own block scope.
    checker.scopes.push(HashMap::new());
    let mut statements = Vec::with_capacity(function.body.statements.len());
    for statement in &function.body.statements {
        statements.push(checker.statement(statement)?);
    }
    let completes_normally = block_completes(&function.body);
    let tail = match &function.body.tail {
        Some(tail) if completes_normally => Some(checker.expected_tail(tail, return_type)?),
        Some(tail) => Some(checker.discarded(tail)?),
        None => {
            if return_type != HType::Unit && completes_normally {
                return Err(missing_value_at_name(
                    &function.name_loc,
                    &function.name,
                    return_type,
                ));
            }
            None
        }
    };
    checker.scopes.pop();

    Ok(hir::Function {
        name: function.name.clone(),
        param_types: function.params.iter().map(|p| ast_type(p.ty)).collect(),
        return_type,
        body: hir::Block { statements, tail },
        slot_count: checker.next_slot,
        completes_normally,
    })
}

fn ast_type(ty: Type) -> HType {
    match ty {
        Type::Int => HType::Int,
        Type::Bool => HType::Bool,
    }
}

impl Checker<'_> {
    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn allocate_slot(&mut self) -> u32 {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) {
                return Some(*binding);
            }
        }
        None
    }

    fn bind(&mut self, name: String, binding: Binding) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, binding);
        }
    }

    fn statement(&mut self, statement: &Stmt) -> Result<hir::Stmt, Diagnostic> {
        match statement {
            Stmt::Let {
                name,
                mutable,
                ty,
                init,
                ..
            } => {
                let (init, binding_type) = match ty {
                    Some(annotation) => {
                        let annotation = ast_type(*annotation);
                        // `expected_let_init` keeps the annotated context
                        // through the unit, print and undefined-name helpers,
                        // so their help names the binding's value
                        // (recheck26 P3-01).
                        let init = self.expected_let_init(name, init, annotation)?;
                        (init, annotation)
                    }
                    None => {
                        let checked = self.value_in(init, Context::Init)?;
                        if checked.ty == HType::Unit {
                            return Err(unit_where_value_for_init(checked.location, init));
                        }
                        let ty = checked.ty;
                        (checked, ty)
                    }
                };
                let slot = self.allocate_slot();
                self.bind(
                    name.clone(),
                    Binding {
                        ty: binding_type,
                        slot,
                        mutable: *mutable,
                    },
                );
                Ok(hir::Stmt::Let { slot, init })
            }
            Stmt::Assign {
                name,
                name_loc,
                value,
            } => {
                let Some(binding) = self.lookup(name) else {
                    return Err(if self.names.contains_key(name) {
                        function_as_assignment_target(name_loc, name)
                    } else {
                        undefined_assignment_target(name_loc, name)
                    });
                };
                if !binding.mutable {
                    return Err(assign_to_immutable(name_loc, name));
                }
                let value = self.expected(value, binding.ty)?;
                Ok(hir::Stmt::Assign {
                    slot: binding.slot,
                    value,
                })
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                let mut checked = Vec::with_capacity(branches.len());
                for (cond, body) in branches {
                    let cond = self.condition(cond, "if")?;
                    let body = self.discard_block(body)?;
                    checked.push((cond, body));
                }
                let else_block = match else_block {
                    Some(block) => Some(self.discard_block(block)?),
                    None => None,
                };
                Ok(hir::Stmt::If {
                    branches: checked,
                    else_block,
                })
            }
            Stmt::While { cond, body } => {
                let cond = self.condition(cond, "while")?;
                self.loop_depth += 1;
                let body = self.discard_block(body)?;
                self.loop_depth -= 1;
                Ok(hir::Stmt::While { cond, body })
            }
            Stmt::Loop { body } => {
                self.loop_depth += 1;
                let body = self.discard_block(body)?;
                self.loop_depth -= 1;
                Ok(hir::Stmt::Loop { body })
            }
            Stmt::Return { kw_loc, value } => match value {
                Some(value) => {
                    let value = self.return_value(value)?;
                    Ok(hir::Stmt::Return { value: Some(value) })
                }
                None => {
                    if self.return_type != HType::Unit {
                        return Err(bare_return_in_value_function(
                            kw_loc,
                            self.function_name,
                            self.return_type,
                            self.function_body,
                        ));
                    }
                    Ok(hir::Stmt::Return { value: None })
                }
            },
            Stmt::Break { kw_loc } => {
                if self.loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "break"));
                }
                Ok(hir::Stmt::Break)
            }
            Stmt::Continue { kw_loc } => {
                if self.loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "continue"));
                }
                Ok(hir::Stmt::Continue)
            }
            Stmt::Expr { expr } => Ok(hir::Stmt::Expr(self.discarded(expr)?)),
            Stmt::Block(block) => Ok(hir::Stmt::Block(self.discard_block(block)?)),
        }
    }

    /// Checks a block whose value is discarded.
    fn discard_block(&mut self, block: &ast::Block) -> Result<hir::Block, Diagnostic> {
        self.push_scope();
        let mut statements = Vec::with_capacity(block.statements.len());
        for statement in &block.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match &block.tail {
            Some(tail) => Some(self.discarded(tail)?),
            None => None,
        };
        self.pop_scope();
        Ok(hir::Block { statements, tail })
    }

    /// Checks a condition, which must have type `Bool`.
    fn condition(&mut self, expr: &ast::Expr, keyword: &str) -> Result<hir::Expr, Diagnostic> {
        let mut inner = expr;
        let mut wrapped = false;
        while let ExprKind::Paren(next) = &inner.kind {
            wrapped = true;
            inner = next;
        }
        if let ExprKind::Print { kw_loc, args } = &inner.kind {
            // Check the arguments before rejecting the result type. A
            // condition needs a Bool, so the help names the statement plus a
            // Bool condition (print(1); if true { }) instead of leaving an
            // empty condition behind (recheck11 A3). A parenthesised print in
            // a condition is rejected the same way, naming the parentheses
            // (recheck27 P2-01).
            if let Err(mut diagnostic) = self.print_arguments(args) {
                let help = diagnostic.help.trim_end_matches('.');
                let move_first = if wrapped {
                    "remove the parentheses around the `print` and move the `print(...);` to a statement first"
                } else {
                    "move the `print(...);` to a statement first"
                };
                diagnostic.help = format!(
                    "{help}, then {move_first} and write a `Bool` condition such as `0 < 1`."
                );
                return Err(diagnostic);
            }
            return Err(print_where_value_in(*kw_loc, Context::Condition, wrapped));
        }
        let checked = self.value_in(expr, Context::Condition)?;
        if checked.ty != HType::Bool {
            return Err(non_bool_condition(checked.location, keyword, checked.ty));
        }
        Ok(checked)
    }

    /// Checks an expression in a position where a value is required, with no
    /// expectation about which type it has.
    fn value(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        self.value_in(expr, Context::Value)
    }

    /// Checks a value expression in `context` and restores the previous
    /// context afterwards.
    fn value_in(&mut self, expr: &ast::Expr, context: Context) -> Result<hir::Expr, Diagnostic> {
        let previous = self.context;
        self.context = context;
        // The flag marks a call or `print` that sits directly inside a
        // parenthesis group. A value position reached through another
        // expression (an operand of `(n() + 1) * 2`) is not wrapped itself,
        // so its help must not say to drop the surrounding group and change
        // the precedence (recheck21 P3-02).
        let was_parenthesised = self.parenthesised;
        self.parenthesised = false;
        let result = match &expr.kind {
            ExprKind::Print { kw_loc, args } => {
                // Check the arguments before rejecting the result type.
                let parenthesised = self.parenthesised;
                self.print_arguments(args)
                    .and_then(|_| Err(print_where_value_in(*kw_loc, context, parenthesised)))
            }
            _ => self.infer(expr),
        };
        self.context = previous;
        self.parenthesised = was_parenthesised;
        result
    }

    /// Checks `expr` by inference in `context` and restores the previous
    /// context afterwards.
    fn infer_in(&mut self, expr: &ast::Expr, context: Context) -> Result<hir::Expr, Diagnostic> {
        let previous = self.context;
        self.context = context;
        let was_parenthesised = self.parenthesised;
        self.parenthesised = false;
        let result = self.infer(expr);
        self.context = previous;
        self.parenthesised = was_parenthesised;
        result
    }

    /// Checks an expression whose value is discarded: an expression statement,
    /// or the tail of a block whose value is dropped. `print` is valid here
    /// ([io.md](../../docs/spec/io.md) REQ-060), and any other expression is
    /// checked for its own errors while its type is ignored. A parenthesised
    /// group is transparent to this context, so a `print` written in a group
    /// keeps the same validity.
    fn discarded(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        match &expr.kind {
            ExprKind::Print { kw_loc, args } => {
                let args = self.print_arguments(args)?;
                Ok(hir::Expr {
                    kind: hir::ExprKind::Print { args },
                    ty: HType::Unit,
                    location: *kw_loc,
                })
            }
            ExprKind::Paren(inner) => {
                let mut checked = self.discarded(inner)?;
                checked.location = expr.location;
                Ok(checked)
            }
            _ => self.infer_in(expr, Context::Discarded),
        }
    }

    /// Checks an expression against an expected type. The expression's own
    /// subexpressions are checked first, then its result against `expected`.
    fn expected(&mut self, expr: &ast::Expr, expected: HType) -> Result<hir::Expr, Diagnostic> {
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            // Diagnostics ordering: an expression's own subexpressions are
            // checked before its result against the expected type.
            let args = self.print_arguments(args)?;
            if expected != HType::Unit {
                // A `print` passed as an argument of a parenthesised call is
                // not itself wrapped, so its help must not name the outer
                // parentheses (recheck22 P3-01).
                let wrapped = is_parenthesised(expr);
                return Err(print_where_value_in(
                    *kw_loc,
                    Context::Expected(expected),
                    wrapped,
                ));
            }
            return Ok(hir::Expr {
                kind: hir::ExprKind::Print { args },
                ty: HType::Unit,
                location: *kw_loc,
            });
        }
        // A parenthesised group is transparent to a unit tail: a group around
        // `print` is valid where a bare `print` is (REQ-014, REQ-060). Other
        // parenthesised expressions keep the ordinary type checking path.
        if expected == HType::Unit
            && is_parenthesised_print(expr)
            && let ExprKind::Paren(inner) = &expr.kind
        {
            let mut checked = self.expected(inner, expected)?;
            checked.location = expr.location;
            return Ok(checked);
        }
        let checked = self.infer_in(expr, Context::Expected(expected))?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::Expected(expected),
                expr,
            ));
        }
        if self.is_main && expected == HType::Unit {
            return Err(type_mismatch_in_main(checked.location, found));
        }
        if expected == HType::Unit && block_has_bare_return(self.function_body) {
            return Err(type_mismatch_in_unit_tail_with_bare_return(
                checked.location,
                found,
            ));
        }
        Err(type_mismatch(checked.location, expected, found))
    }

    /// Checks an annotated `let` initializer against its annotation with
    /// the initializer context, so a help that moves a call or `print` to
    /// a statement also names the value that keeps the binding
    /// (recheck25 P2-04).
    fn expected_let_init(
        &mut self,
        name: &str,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<hir::Expr, Diagnostic> {
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            self.print_arguments(args)?;
            let wrapped = is_parenthesised(expr);
            return Err(print_where_value_in(
                *kw_loc,
                Context::ExpectedInit(expected),
                wrapped,
            ));
        }
        let checked = self.infer_in(expr, Context::ExpectedInit(expected))?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::ExpectedInit(expected),
                expr,
            ));
        }
        let scope: Vec<(String, Option<HType>)> = self
            .scopes
            .iter()
            .flat_map(|scope| {
                scope
                    .iter()
                    .map(|(name, binding)| (name.clone(), Some(binding.ty)))
            })
            .collect();
        let uses = name_use_in(
            self.function_body,
            name,
            expr,
            self.return_type,
            true,
            &scope,
            self.names,
            self.program,
        );
        let found_is_value = matches!(found, HType::Int | HType::Bool);
        // A read forces the binding's type; an assignment's value can be
        // changed too, so a conflicting assignment is named beside the
        // binding edit instead of making the help fail again (recheck28
        // P2-05).
        if found_is_value {
            let reads_bool = uses.bool_read;
            let reads_int = uses.int_read;
            let writes_bool = uses.bool_write;
            let writes_int = uses.int_write;
            let needs_bool = reads_bool || writes_bool;
            let needs_int = reads_int || writes_int;
            let has_reads = reads_bool || reads_int;
            let reason = |ty: HType| -> String {
                if has_reads {
                    format!("the binding is used where {} is required", type_article(ty))
                } else {
                    format!(
                        "the binding is assigned where {} is required",
                        type_article(ty)
                    )
                }
            };
            let mismatch = |help: String| {
                Diagnostic::new(
                    codes::E1101,
                    checked.location,
                    format!(
                        "type mismatch: expected `{}`, found `{}`",
                        expected.name(),
                        found.name()
                    ),
                    format!(
                        "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
                        found.name(),
                        expected.name()
                    ),
                    help,
                )
            };
            match (needs_bool, needs_int) {
                (false, false) => {}
                (true, true) => {
                    if reads_bool && reads_int {
                        return Err(mismatch(
                            "change the binding and its uses to one type: the binding is used where both `Int` and `Bool` are required, so changing only the annotation or the initializer still leaves a use rejected.".to_string(),
                        ));
                    }
                    if !reads_bool && !reads_int {
                        return Err(mismatch(
                            "change the binding and its assignments to one type: the binding is assigned both `Int` and `Bool` values, so changing only the annotation or the initializer still leaves an assignment rejected.".to_string(),
                        ));
                    }
                    let target = if reads_bool { HType::Bool } else { HType::Int };
                    let sample = sample_value(target);
                    let article = type_article(target);
                    if expected == target {
                        return Err(mismatch(format!(
                            "change the expression to produce `{}` such as `{}`, and change the assigned value to {} value such as `{}`; {}.",
                            target.name(),
                            sample,
                            article,
                            sample,
                            reason(target)
                        )));
                    }
                    return Err(mismatch(format!(
                        "change the expected type to `{}` and change the assigned value to {} value such as `{}`; {}.",
                        target.name(),
                        article,
                        sample,
                        reason(target)
                    )));
                }
                _ => {
                    let target = if needs_bool { HType::Bool } else { HType::Int };
                    let sample = sample_value(target);
                    if expected == target {
                        return Err(mismatch(format!(
                            "change the expression to produce `{}` such as `{}`; {}.",
                            target.name(),
                            sample,
                            reason(target)
                        )));
                    }
                    return Err(mismatch(format!(
                        "change the expected type to `{}`; {}.",
                        target.name(),
                        reason(target)
                    )));
                }
            }
        }
        Err(type_mismatch(checked.location, expected, found))
    }

    /// Checks the tail expression of a function body that can complete
    /// normally against the declared return type. On a mismatch the help
    /// must keep the function's required value (recheck6 A3).
    fn expected_tail(
        &mut self,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<hir::Expr, Diagnostic> {
        // A unit-returning function (including `main`) keeps the ordinary
        // unit-tail rules: `print` may be the tail and a parenthesised group
        // is transparent. Only a non-unit return type needs the tail-aware
        // help that keeps the required value (recheck6 A3).
        if expected == HType::Unit {
            return self.expected(expr, expected);
        }
        if let ExprKind::Print { kw_loc, args } = &expr.kind {
            self.print_arguments(args)?;
            return Err(print_where_value_in(
                *kw_loc,
                Context::Tail(expected),
                false,
            ));
        }
        let checked = self.infer_in(expr, Context::Tail(expected))?;
        let found = checked.ty;
        if found == expected {
            return Ok(checked);
        }
        if found == HType::Unit {
            return Err(unit_where_value_parenthesised(
                checked.location,
                Context::Tail(expected),
                expr,
            ));
        }
        if self.is_main && expected == HType::Unit {
            return Err(type_mismatch_in_main(checked.location, found));
        }
        if let Some(op) = outer_binary_operator(expr) {
            return Err(mismatch_in_operator_position(
                checked.location,
                expected,
                found,
                op,
                Context::Tail(expected),
            ));
        }
        Err(type_mismatch_in_tail(
            checked.location,
            expected,
            found,
            block_has_value_return(self.function_body),
            body_calls_own_name(self.function_body, self.function_name),
        ))
    }

    /// Checks the operand of `return expr;` against the declared return type.
    ///
    /// A `print` expression is `E1111` at the `print` keyword, and a unit
    /// expression is `E1105` at the start of the expression, in every
    /// function including one that returns unit: a return operand is never a
    /// unit-block tail (REQ-031).
    fn return_value(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        let checked = self.value_in(expr, Context::Return(self.return_type))?;
        if checked.ty == HType::Unit {
            // No expression of type unit can be a return operand: in a
            // function that returns unit, "call a function that returns a
            // value" would produce E1101, so the help names the statement
            // form and the bare `return;` instead (REQ-072).
            let wrapped = is_parenthesised(expr);
            if self.is_main || self.return_type == HType::Unit {
                return Err(unit_in_unit_return(checked.location, wrapped));
            }
            return Err(unit_return_where_value(
                checked.location,
                self.return_type,
                wrapped,
            ));
        }
        if checked.ty == self.return_type {
            return Ok(checked);
        }
        if self.is_main {
            return Err(type_mismatch_in_main_return(checked.location, checked.ty));
        }
        if self.return_type == HType::Unit {
            return Err(type_mismatch_in_unit_return(checked.location, checked.ty));
        }
        if let Some(op) = outer_binary_operator(expr) {
            return Err(mismatch_in_operator_position(
                checked.location,
                self.return_type,
                checked.ty,
                op,
                Context::Return(self.return_type),
            ));
        }
        Err(type_mismatch_in_return(
            checked.location,
            self.return_type,
            checked.ty,
            self.function_body,
            body_calls_own_name(self.function_body, self.function_name),
        ))
    }

    fn print_arguments(&mut self, args: &[ast::Expr]) -> Result<Vec<hir::PrintArg>, Diagnostic> {
        let mut checked = Vec::with_capacity(args.len());
        for arg in args {
            if let ExprKind::Print {
                kw_loc,
                args: inner,
            } = &arg.kind
            {
                // Diagnostics ordering: a nested `print` is rejected for its
                // result type only after its own arguments are checked, so a
                // direct nested `print` and a parenthesised one report the
                // same first error.
                self.print_arguments(inner)?;
                return Err(print_where_value(*kw_loc));
            }
            if let ExprKind::Str(bytes) = &arg.kind {
                checked.push(hir::PrintArg::Str(bytes.clone()));
                continue;
            }
            let value = self.value(arg)?;
            match value.ty {
                HType::Int | HType::Bool => checked.push(hir::PrintArg::Expr(value)),
                HType::Unit => {
                    return Err(unit_where_value_parenthesised(
                        value.location,
                        Context::Value,
                        arg,
                    ));
                }
            }
        }
        Ok(checked)
    }

    /// The type an expression will have when it checks, read from the
    /// syntax and the visible bindings without reporting anything. Used
    /// only to enrich the help of an earlier operand's error with the
    /// sibling's type (recheck25 P2-02).
    fn probe_type(&self, expr: &ast::Expr) -> Option<HType> {
        match &expr.kind {
            ExprKind::Paren(inner) => self.probe_type(inner),
            ExprKind::Print { .. } => Some(HType::Unit),
            ExprKind::Int(_) => Some(HType::Int),
            ExprKind::Bool(_) => Some(HType::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => {
                if let Some(binding) = self.lookup(name) {
                    Some(binding.ty)
                } else {
                    self.names
                        .get(name)
                        .map(|&index| function_return_type(&self.program.functions[index]))
                }
            }
            ExprKind::Call { name, .. } => self
                .names
                .get(name)
                .map(|&index| function_return_type(&self.program.functions[index])),
            ExprKind::Unary { op, .. } => Some(HType::unary_result(*op)),
            ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
        }
    }

    /// Appends the enclosing position's edit to a diagnostic raised inside
    /// an expression whose own result has type `result`: once the inner
    /// error is fixed, the enclosing operator or comparison may still need
    /// its other operand repaired (recheck25 P2-01).
    fn with_enclosing_step(&self, mut diagnostic: Diagnostic, result: HType) -> Diagnostic {
        let inner_argument = matches!(
            diagnostic.code,
            codes::E1001
                | codes::E1002
                | codes::E1007
                | codes::E1008
                | codes::E1103
                | codes::E1104
                | codes::E1105
                | codes::E1109
                | codes::E1111
        );
        let clause = enclosing_operand_step(self.context, result)
            .or_else(|| enclosing_position_step(self.context, result));
        let unit_position = matches!(
            self.context,
            Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
        );
        let clause = match clause {
            Some(clause) => Some(clause),
            None if inner_argument
                && matches!(result, HType::Unit)
                && !unit_position
                && !matches!(self.context, Context::Return(HType::Unit)) =>
            {
                enclosing_position_step(self.context, HType::Bool)
            }
            None => None,
        };
        let _ = inner_argument;
        if let Some(clause) = clause {
            let help = diagnostic.help.trim_end_matches('.');
            diagnostic.help = format!("{help}, and {clause}.");
        }
        diagnostic
    }

    fn infer(&mut self, expr: &ast::Expr) -> Result<hir::Expr, Diagnostic> {
        let location = expr.location;
        match &expr.kind {
            ExprKind::Int(value) => Ok(hir::Expr {
                kind: hir::ExprKind::Int(*value),
                ty: HType::Int,
                location,
            }),
            ExprKind::Bool(value) => Ok(hir::Expr {
                kind: hir::ExprKind::Bool(*value),
                ty: HType::Bool,
                location,
            }),
            ExprKind::Str(_) => Err(string_outside_print(location, self.context)),
            ExprKind::Var { name, name_loc } => {
                if let Some(binding) = self.lookup(name) {
                    return Ok(hir::Expr {
                        kind: hir::ExprKind::Var(binding.slot),
                        ty: binding.ty,
                        location,
                    });
                }
                if let Some(&index) = self.names.get(name) {
                    let function_type = function_return_type(&self.program.functions[index]);
                    return Err(function_used_as_value(
                        name_loc,
                        name,
                        function_type,
                        self.context,
                    ));
                }
                Err(undefined_variable(name_loc, name, self.context))
            }
            ExprKind::Call {
                name,
                callee_loc,
                args,
            } => {
                // REQ-024: a name followed by `(` denotes a function, so a
                // declared function wins over a visible variable of that name.
                let Some(&index) = self.names.get(name) else {
                    return Err(if let Some(binding) = self.lookup(name) {
                        variable_called_as_function(callee_loc, name, binding.ty, self.context)
                    } else {
                        unknown_callee(callee_loc, name, self.context)
                    });
                };
                let declared = &self.program.functions[index];
                let params: Vec<HType> = declared.params.iter().map(|p| ast_type(p.ty)).collect();
                if params.len() != args.len() {
                    let callee_return = function_return_type(declared);
                    return Err(wrong_argument_count(
                        callee_loc,
                        name,
                        params.len(),
                        args.len(),
                        self.context,
                        callee_return,
                        self.parenthesised,
                    ));
                }
                let callee_return = function_return_type(declared);
                let mut checked = Vec::with_capacity(args.len());
                for (arg, param_type) in args.iter().zip(params.iter()) {
                    match self.expected(arg, *param_type) {
                        Ok(value) => checked.push(value),
                        Err(mut diagnostic) => {
                            if diagnostic.code == codes::E1008
                                && diagnostic.help.contains("returns no value")
                            {
                                let help = diagnostic.help.trim_end_matches('.');
                                diagnostic.help = format!(
                                    "{help}, then pass a value of type `{}` such as `{}` to `{name}`.",
                                    param_type.name(),
                                    sample_value(*param_type)
                                );
                            }
                            return Err(self.with_enclosing_step(diagnostic, callee_return));
                        }
                    }
                }
                Ok(hir::Expr {
                    kind: hir::ExprKind::Call {
                        function: index,
                        args: checked,
                    },
                    ty: callee_return,
                    location,
                })
            }
            ExprKind::Print { kw_loc, args } => {
                // A parenthesised `print` reaches the checker here; keep the
                // same argument-first ordering as the direct position, and
                // keep the tail-aware help of a non-unit function (A3).
                if let Err(diagnostic) = self.print_arguments(args) {
                    // A `print` argument error is reported at the argument;
                    // the `print` itself adds its own position step when it is
                    // rejected as a value (recheck26 P2-01).
                    return Err(diagnostic);
                }
                Err(print_where_value_in(
                    *kw_loc,
                    self.context,
                    self.parenthesised,
                ))
            }
            ExprKind::Unary {
                op,
                op_loc,
                operand,
            } => {
                let (wanted, result) = (HType::unary_result(*op), HType::unary_result(*op));
                // The operand is checked with the operator's requirement as
                // its context, so a name-resolution help does not suggest an
                // edit the operator would reject (REQ-072); the type error
                // itself is still reported at the operator, after the operand.
                // When the unary result cannot satisfy the surrounding
                // position (`if -x`), an undefined name inside the operand is
                // told the position's need too (recheck9 item 1).
                // When the operator sits inside an operand whose surrounding
                // position rejects an outer result, the operand carries that
                // outer mismatch through as well (recheck12 A1).
                let operand_wrapped = is_parenthesised(operand);
                let operand_context = unary_operand_context(self.context, *op, wanted, result);
                let operand = self.value_in(operand, operand_context)?;
                if operand.ty != wanted {
                    return Err(bad_unary_operand(
                        *op_loc,
                        *op,
                        operand.ty,
                        self.context,
                        operand_wrapped,
                    ));
                }
                Ok(hir::Expr {
                    kind: hir::ExprKind::Unary {
                        op: *op,
                        op_location: *op_loc,
                        operand: Box::new(operand),
                    },
                    ty: result,
                    location,
                })
            }
            ExprKind::Binary {
                op,
                op_loc,
                lhs,
                rhs,
            } => {
                // Each operand is checked with the operator's requirement as
                // its context (REQ-072); the type error is still reported at
                // the operator after both operands, in source order.
                let result_type = HType::binary_result(*op);
                let lhs_wrapped = is_parenthesised(lhs);
                let rhs_wrapped = is_parenthesised(rhs);
                let (lhs, rhs) = match op {
                    BinOp::Eq | BinOp::Ne => {
                        // Read the right operand's type from the syntax before
                        // checking the left one, so the left operand is checked
                        // once with its sibling as the peer. Rechecking a failed
                        // left operand a second time made a failing equality
                        // chain cost exponential time (recheck26 P1-01).
                        let peer = self.probe_type(rhs);
                        let lhs_context = comparison_operand_context(
                            self.context,
                            peer,
                            peer.is_some() && rhs_wrapped,
                        );
                        let lhs = self.value_in(lhs, lhs_context)?;
                        // The right operand sees the left operand's type,
                        // including unit: unit can never be an operand of
                        // `==` or `!=`, so the help must say to replace the
                        // unit side instead of speaking of "the other side's
                        // type" as if it could be matched (recheck8 A7).
                        let rhs_context =
                            comparison_operand_context(self.context, Some(lhs.ty), lhs_wrapped);
                        let rhs = self.value_in(rhs, rhs_context)?;
                        (lhs, rhs)
                    }
                    _ => {
                        let wanted = match op {
                            BinOp::Add
                            | BinOp::Sub
                            | BinOp::Mul
                            | BinOp::Div
                            | BinOp::Rem
                            | BinOp::Lt
                            | BinOp::Le
                            | BinOp::Gt
                            | BinOp::Ge => HType::Int,
                            BinOp::And | BinOp::Or | BinOp::Eq | BinOp::Ne => HType::Bool,
                        };
                        let lhs_context = operand_context(self.context, *op, wanted, result_type);
                        let lhs = self.value_in(lhs, lhs_context)?;
                        let rhs_context = operand_context(self.context, *op, wanted, result_type);
                        let rhs = self.value_in(rhs, rhs_context)?;
                        (lhs, rhs)
                    }
                };
                // Only the operand types are decided here. Whether the
                // operator's own result satisfies the surrounding position
                // is decided by the caller that holds the full expression,
                // so a mismatch is reported at the start of that expression
                // (for example the `(` of a parenthesised group) rather than
                // at the operator inside it (recheck11 A1).
                let result = check_binary_operand_types(
                    *op_loc,
                    *op,
                    lhs.ty,
                    rhs.ty,
                    lhs_wrapped,
                    rhs_wrapped,
                    self.context,
                )?;
                Ok(hir::Expr {
                    kind: hir::ExprKind::Binary {
                        op: *op,
                        op_location: *op_loc,
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    },
                    ty: result,
                    location,
                })
            }
            ExprKind::Paren(inner) => {
                let was_parenthesised = self.parenthesised;
                self.parenthesised = true;
                let result = self.infer(inner);
                self.parenthesised = was_parenthesised;
                let mut checked = result?;
                checked.location = location;
                Ok(checked)
            }
        }
    }
}

/// Returns whether `expr` is a `print` call, possibly inside parentheses.
fn is_parenthesised_print(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ExprKind::Print { .. } => true,
        ExprKind::Paren(inner) => is_parenthesised_print(inner),
        _ => false,
    }
}

/// Checks the operand types of a binary operator and returns the result type.
fn check_binary_operand_types(
    op_location: Location,
    op: BinOp,
    lhs: HType,
    rhs: HType,
    lhs_wrapped: bool,
    rhs_wrapped: bool,
    context: Context,
) -> Result<HType, Diagnostic> {
    let operands_match = match HType::binary_operand(op) {
        HType::Int | HType::Bool => lhs == rhs && lhs == HType::binary_operand(op),
        // Equality accepts two operands of the same comparison type.
        HType::Unit => lhs == rhs && matches!(lhs, HType::Int | HType::Bool),
    };
    if !operands_match {
        return Err(bad_binary_operands(
            op_location,
            op,
            lhs,
            rhs,
            lhs_wrapped,
            rhs_wrapped,
            required_type(context),
            context,
        ));
    }
    Ok(HType::binary_result(op))
}

/// Returns the binary operator at the top of `expr` after stripping any
/// enclosing parentheses, so a result-type mismatch can keep the
/// operator-aware help while still being reported at the start of the whole
/// expression (recheck11 A1).
fn outer_binary_operator(expr: &ast::Expr) -> Option<BinOp> {
    match &expr.kind {
        ExprKind::Paren(inner) => outer_binary_operator(inner),
        ExprKind::Binary { op, .. } => Some(*op),
        _ => None,
    }
}

// Flow analysis. All of it is purely syntactic: there is no constant folding.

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
fn block_completes(block: &ast::Block) -> bool {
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

// Diagnostic constructors. Wording rules: `message` has no trailing period;
// `reason` and `help` are complete sentences ending with a period.

fn duplicate_function(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1003,
        *location,
        format!("function `{name}` is declared more than once"),
        "every function name must be unique, because a call names its target by that name alone.",
        "rename one of the two functions, or remove the duplicate declaration.",
    )
}

/// `print` is a builtin name, not a user function; declaring one is E1003
/// at the name, worded for a single declaration that reuses the builtin.
fn redeclare_print(location: &Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1003,
        *location,
        "function `print` cannot be declared: the name is reserved for the builtin",
        "the builtin `print` is not a user function and its name cannot be declared or shadowed.",
        "rename the function to another name.",
    )
}

fn missing_main() -> Diagnostic {
    Diagnostic::new(
        codes::E1005,
        Location::start(),
        "the program has no `main` function",
        "a Reef program starts executing at the function named `main`, and this file does not define one.",
        "add `fn main() { }` at the top level of the program.",
    )
}

/// Collects the variable names used anywhere in a block, including
/// assignment targets, so a signature-change help can name the bindings it
/// removes (recheck25 P2-05).
fn collect_used_names(block: &ast::Block, used: &mut HashSet<String>) {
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
fn block_has_value_return(block: &ast::Block) -> bool {
    count_value_returns(block) > 0
}

/// Whether the block uses the result of a call to the function named `name`
/// anywhere: a call whose value is discarded does not depend on the return
/// type (REQ-033), so it does not make a return-type change invalid
/// (recheck27 P3-01).
fn body_calls_own_name(block: &ast::Block, name: &str) -> bool {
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
    // consumed values (recheck28 P2-06).
    fn visit_discarded(expr: &ast::Expr, name: &str) -> bool {
        match &expr.kind {
            ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
                args.iter().any(|arg| visit(arg, name))
            }
            ExprKind::Paren(inner) => visit_discarded(inner, name),
            _ => false,
        }
    }
    // A nested statement block's tail value is discarded, so a call there is
    // not a consumed result; only the function body's own tail is used
    // (recheck28 P3-01).
    fn walk_statements(block: &ast::Block, name: &str) -> bool {
        for statement in &block.statements {
            let hit = match statement {
                Stmt::Let { init, .. } => visit(init, name),
                Stmt::Assign { value, .. } => visit(value, name),
                Stmt::Expr { expr } => visit_discarded(expr, name),
                Stmt::Block(body) => walk_statements(body, name),
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    branches
                        .iter()
                        .any(|(cond, body)| visit(cond, name) || walk_statements(body, name))
                        || else_block
                            .as_ref()
                            .is_some_and(|body| walk_statements(body, name))
                }
                Stmt::While { cond, body } => visit(cond, name) || walk_statements(body, name),
                Stmt::Loop { body } => walk_statements(body, name),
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
fn count_value_returns(block: &ast::Block) -> usize {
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

/// Where the body uses a call to `main`, so a signature change can name the
/// edit for each shape: a call with arguments, a call whose result is used in
/// an expression or initializer, or a parameter that the body writes.
#[derive(Default)]
struct MainCallShape {
    with_arg: bool,
    /// Whether a call to `main` from another function passes arguments, so
    /// a removed parameter needs each call site's arguments removed too
    /// (review29 P2-06).
    other_with_arg: bool,
    /// Whether another function consumes a `main` result as a value in a
    /// `let` initializer or expression, so the signature change must name
    /// that replacement as well (review29 P2-06).
    other_let_types: Vec<Option<HType>>,
    other_expr_types: Vec<Option<HType>>,
    /// Required types of `let` initializers that consume a `main` result;
    /// `None` stands for an unannotated binding (recheck28 P2-04).
    let_types: Vec<Option<HType>>,
    /// Required types of other expressions that consume a `main` result.
    expr_types: Vec<Option<HType>>,
    /// Names of parameters the body assigns to, so only those replacement
    /// locals become mutable (recheck28 P2-04).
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
/// local bindings and calls the same way (review29 P2-02, reopened: the
/// sibling's type is read from the same syntactic view everywhere).
/// `locals` is the visible scope, innermost last; a shadowing binding with
/// no known type hides the outer name rather than falling through to it.
fn syntactic_type(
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
fn assignment_target_type(locals: &[(String, Option<HType>)], name: &str) -> Option<HType> {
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
                    // tail needs no replacement for the call's result
                    // (recheck28 P2-04).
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
                    // the choice open but the operand is still consumed
                    // (review29 P2-02, reopened).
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
    /// and a `main(...)` call there needs no replacement (recheck28 P2-04).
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
        // binding is added, so `let x = x;` reads the earlier binding
        // (review29 P2-04, reopened).
        let mut scope: Vec<(String, Option<HType>)> = scope_in.to_vec();
        for statement in &block.statements {
            match statement {
                Stmt::Let { name, init, ty, .. } => {
                    // An unannotated binding initialized by `main()` takes
                    // the type its uses in this block require, so
                    // `let x = main(); x == true` replaces the call with a
                    // `Bool` value rather than the former return type
                    // (reopened review29 P2-02/P2-06).
                    let required = ty.map(param_type).or_else(|| {
                        if !is_main_call(init) {
                            return None;
                        }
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
                    // rather than the former return type (reopened review29
                    // P2-05).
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
            // (recheck28 P2-04, review29 P2-06, reopened). A nested
            // block's tail is discarded, so a `main()` call directly in
            // it needs no replacement, but an operator inside that tail
            // still consumes the call's result and is visited (reopened
            // review29 P2-06).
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
    // the arguments or replace the consumed result (review29 P2-06).
    for other in &program.functions {
        if std::ptr::eq(other, main_function_in(program)) {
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
/// former return type, and `0` when nothing constrains it (recheck28 P2-04).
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
/// (reopened review29 P2-04); otherwise it keeps the single-sample wording.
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

fn bad_main_signature(function: &ast::Function, program: &ast::Program) -> Diagnostic {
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
    // parameters actually written become mutable (recheck27 P2-04,
    // recheck28 P2-04).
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
    // dropped (recheck27 P2-04).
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

fn duplicate_param(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1004,
        *location,
        format!("parameter `{name}` is declared more than once"),
        "two parameters of one function cannot share a name, because a use of that name would be ambiguous.",
        "rename one of the parameters.",
    )
}

fn too_many_parameters(location: &Location, name: &str, found: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E0205,
        *location,
        format!(
            "function `{name}` declares {found} parameters, more than the limit of {MAX_FUNCTION_PARAMETERS}"
        ),
        format!(
            "a function declaration may have at most {MAX_FUNCTION_PARAMETERS} parameters, the most the compiler can compile."
        ),
        "split the function into smaller functions, or pass fewer parameters.",
    )
}

/// The second half of a help for a name inside an operator operand whose
/// result cannot satisfy the surrounding position: how to make the position
/// valid as well as the operand (recheck9 item 1).
/// Joins a leading clause and a trailing step clause into one sentence: an
/// empty step adds nothing, and a base ending in `, then` keeps its
/// connective, so no `, .` is left behind (recheck28 P3-01).
fn join_step(base: &str, step: &str) -> String {
    let base = base.trim_end_matches('.');
    let step = step.trim();
    if step.is_empty() {
        let without = base
            .strip_suffix(", then")
            .or_else(|| base.strip_suffix(" then"))
            .unwrap_or(base);
        format!("{without}.")
    } else if base.ends_with(", then") || base.ends_with(" then") {
        format!("{base} {step}.")
    } else {
        format!("{base}, {step}.")
    }
}

fn outer_need_step(
    kind: NeedKind,
    needed: HType,
    result: HType,
    source: &str,
    produces: &str,
) -> String {
    match (needed, result) {
        (HType::Bool, HType::Int) => match kind {
            NeedKind::Condition => {
                "and compare the result because a condition needs a `Bool`".to_string()
            }
            NeedKind::Expected => {
                "and compare the result because `Bool` is required here".to_string()
            }
            NeedKind::Return => {
                "and return a value of type `Bool` by comparing the result".to_string()
            }
            NeedKind::Tail => {
                "and give the function a tail value of type `Bool` by comparing the result"
                    .to_string()
            }
            NeedKind::Operand => {
                "and compare the result because the operator needs a `Bool` operand".to_string()
            }
        },
        (HType::Int, HType::Bool) => match kind {
            NeedKind::Expected => {
                format!("and write an `Int` expression instead of {source}, because {produces}")
            }
            NeedKind::Return => {
                format!("and return a value of type `Int` instead of {source}, because {produces}")
            }
            NeedKind::Tail => {
                format!(
                    "and give the function a tail value of type `Int` instead of {source}, because {produces}"
                )
            }
            NeedKind::Condition => "and write a `Bool` expression instead".to_string(),
            NeedKind::Operand => {
                format!("and write an `Int` expression instead of {source}, because {produces}")
            }
        },
        (HType::Unit, HType::Unit) if kind == NeedKind::Return => {
            "and write `return;` without a value".to_string()
        }
        (HType::Unit, _) if kind == NeedKind::Return => {
            "and write `return;` without a value after printing the result".to_string()
        }
        (HType::Unit, HType::Unit) => {
            "and leave the statement in place, because the block's value must be `()`".to_string()
        }
        (HType::Unit, _) => {
            "and print the result in a statement, because the block's value must be `()`"
                .to_string()
        }
        // The type already matches the position: nothing is left to change,
        // so no clause is appended instead of restating the same type
        // (recheck27 P3-01).
        _ if needed == result => String::new(),
        _ => format!(
            "and make the expression produce `{}` instead of `{}`",
            needed.name(),
            result.name()
        ),
    }
}

fn undefined_variable(location: &Location, name: &str, context: Context) -> Diagnostic {
    let reason =
        "no visible `let` binding or parameter has this name at this point in the program.";
    let unit_return = context == Context::Return(HType::Unit);
    let help = if unit_return {
        format!(
            "the function returns no value, so write `return;` without an operand; to show `{name}`, declare `let {name} = ...;` and print it in a statement before returning."
        )
    } else {
        match context {
            Context::Expected(HType::Unit) => format!(
                "the block's value must be `()`; remove this expression, or declare `{name}` with `let {name} = ...;` and print it instead."
            ),
            Context::Expected(expected)
            | Context::ExpectedInit(expected)
            | Context::Operand(expected) => format!(
                "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling.",
                expected.name()
            ),
            Context::Tail(expected) => format!(
                "declare the variable with `let {name}: {} = ...;` before this tail, or give the function {} tail value.",
                expected.name(),
                type_article(expected)
            ),
            Context::OperandSame(Some(HType::Unit), _) => format!(
                "declare the variable with `let {name}: Int = ...;` before this use, or fix the spelling, and replace the `()` operand with a value of the same type."
            ),
            Context::OperandSame(Some(ty), _) => format!(
                "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling.",
                ty.name()
            ),
            Context::OperandSame(None, _) => format!(
                "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, so both operands of `==` or `!=` have the same type."
            ),
            Context::Condition => format!(
                "declare the variable with `let {name}: Bool = ...;` before this use, or write a comparison such as `0 < 1`."
            ),
            Context::Return(needed) => format!(
                "declare the variable with `let {name}: {} = ...;` before this return, or fix the spelling.",
                needed.name()
            ),
            Context::OperandCut {
                wanted,
                peer,
                result,
                own,
                needed,
                kind,
                source,
                produces,
                ..
            } => {
                // The operand's type alone cannot make the surrounding
                // expression valid: the operator produces `result`, but the
                // position needs `needed`, so the help names both steps
                // (recheck9 item 1). A unit peer also needs its own
                // replacement (recheck22 P2-02).
                let declared = match wanted {
                    Some(ty) => format!(
                        "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling",
                        ty.name()
                    ),
                    None if peer == Some(HType::Unit) => format!(
                        "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, and replace the `()` operand with a value of the same type"
                    ),
                    // The sibling's type is known: only a declaration of
                    // that type makes the comparison check (recheck25 P2-02).
                    None if let Some(ty) = peer => format!(
                        "declare the variable with `let {name}: {} = ...;` before this use, or fix the spelling",
                        ty.name()
                    ),
                    None => format!(
                        "declare the variable with `let {name}: Int = ...;` or `let {name}: Bool = ...;` before this use, or fix the spelling, so both operands of `==` or `!=` have the same type"
                    ),
                };
                let step = outer_need_step(kind, needed, result, source, produces);
                // The unit sibling is replaced with the type the repaired
                // inner expression has, not the enclosing operator's own
                // result: `g() == (missing + 2)` needs an `Int` sibling while
                // `g() == (missing < 2)` needs a `Bool` one (recheck28 P2-02).
                let replacement = if own == HType::Unit { result } else { own };
                let peer_clause = match (peer, wanted) {
                    (Some(HType::Unit), Some(_)) if replacement != HType::Unit => format!(
                        " and replace the `()` operand with {} so both operands of `==` or `!=` have the same type",
                        operand_article(replacement)
                    ),
                    _ => String::new(),
                };
                join_step(&format!("{declared}{peer_clause}"), &step)
            }
            _ => format!(
                "declare the variable with `let {name} = ...;` before this use, or fix the spelling."
            ),
        }
    };
    Diagnostic::new(
        codes::E1001,
        *location,
        format!("undefined variable `{name}`"),
        reason,
        help,
    )
}

/// E1001 at the target of an assignment statement. The generic help suggests
/// adding an immutable `let`, which would still fail with E1106 on the
/// assignment that remains, so this help names `let mut` as well.
fn undefined_assignment_target(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1001,
        *location,
        format!("undefined variable `{name}`"),
        "no visible `let` binding or parameter has this name at this point in the program.",
        format!(
            "declare `{name}` first with `let mut {name} = ...;` if it changes, or write `let {name} = ...;` here to bind it once."
        ),
    )
}

/// Returns the type a call to `function` produces.
fn function_return_type(function: &ast::Function) -> HType {
    match function.return_type {
        Some(Type::Int) => HType::Int,
        Some(Type::Bool) => HType::Bool,
        None => HType::Unit,
    }
}

fn function_used_as_value(
    location: &Location,
    name: &str,
    function_type: HType,
    context: Context,
) -> Diagnostic {
    let reason = "a function name may appear only as the callee of a call, and Reef has no first-class functions.";
    let help = match context {
        Context::Discarded => format!(
            "call the function as `{name}(...)`, or use a variable of type `Int` or `Bool` here."
        ),
        Context::Condition => match function_type {
            HType::Bool => {
                format!("call the function as `{name}(...)` to use its `Bool` result.")
            }
            HType::Int => format!(
                "call the function as `{name}(...)` and compare the result, as in `{name}(...) > 0`."
            ),
            HType::Unit => format!(
                "call the function as a statement `{name}(...);` before the condition, then write a `Bool` condition such as `true`; it returns no value."
            ),
        },
        Context::Return(needed) => {
            let enclosing_return = needed;
            if enclosing_return == HType::Unit {
                format!(
                    "write `return;` without a value, or call the function as a statement `{name}(...);` before returning."
                )
            } else if function_type == enclosing_return {
                format!(
                    "call the function as `{name}(...)` to return its `{}` value.",
                    function_type.name()
                )
            } else if function_type == HType::Unit {
                format!(
                    "call the function as a statement `{name}(...);` before returning a value of type `{}`; it returns no value.",
                    enclosing_return.name()
                )
            } else {
                format!(
                    "call the function as `{name}(...)` where its `{}` result is used, or return a value of type `{}`.",
                    function_type.name(),
                    enclosing_return.name()
                )
            }
        }
        Context::ExpectedInit(expected) => {
            return function_used_as_value_init(location, name, function_type, expected);
        }
        Context::Expected(expected) => {
            if expected == HType::Unit {
                if function_type == HType::Unit {
                    format!(
                        "call the function as `{name}(...)` to run it, or remove the expression."
                    )
                } else {
                    format!(
                        "call the function as `print({name}(...))` to show its `{}` result, or remove the expression.",
                        function_type.name()
                    )
                }
            } else if function_type == expected {
                format!(
                    "call the function as `{name}(...)` to produce `{}`.",
                    expected.name()
                )
            } else if function_type == HType::Unit {
                format!(
                    "call the function as a statement `{name}(...);`; it returns no value and cannot produce `{}`.",
                    expected.name()
                )
            } else {
                format!(
                    "call the function as `{name}(...)` in an expression of type `{}`; its result is `{}`.",
                    expected.name(),
                    function_type.name()
                )
            }
        }
        Context::Operand(wanted) => {
            if function_type == wanted {
                format!(
                    "call the function as `{name}(...)` to produce the `{}` operand.",
                    wanted.name()
                )
            } else if function_type == HType::Unit {
                format!(
                    "call the function as a statement `{name}(...);`; it returns no value and cannot supply {} operand.",
                    type_article(wanted)
                )
            } else {
                format!(
                    "the operator needs an operand of type `{}` and `{name}(...)` returns `{}`, so use an expression of type `{}` instead.",
                    wanted.name(),
                    function_type.name(),
                    wanted.name()
                )
            }
        }
        Context::OperandSame(other, _) => match other {
            Some(HType::Unit) => {
                // The other operand is unit: both sides need a real value
                // type, because matching `()` would only produce E1104
                // (recheck8 A7). A function name here must become a value or
                // a call too (recheck24 P2-02).
                if function_type == HType::Unit {
                    format!(
                        "call the function as a statement `{name}(...);` and replace the `()` operand with a value of type `Int` or `Bool`, then compare two values of the same type, because neither `()` operand can be compared."
                    )
                } else {
                    format!(
                        "call `{name}(...)` to produce {} value and replace the `()` operand with {}, because unit cannot be an operand of `==` or `!=`.",
                        type_article(function_type),
                        operand_article(function_type)
                    )
                }
            }
            Some(ty) => {
                if function_type == ty {
                    format!(
                        "call the function as `{name}(...)` to produce {} operand.",
                        type_article(ty)
                    )
                } else if function_type == HType::Unit {
                    format!(
                        "call the function as a statement `{name}(...);` and replace this operand with {}, because the function returns no value and cannot be an operand of `==` or `!=`.",
                        operand_article(ty)
                    )
                } else {
                    format!(
                        "call `{name}(...)` to produce {}, then change the `{}` operand to {} so both operands of `==` or `!=` have the same type, or replace this operand with {}.",
                        type_article(function_type),
                        ty.name(),
                        operand_article(function_type),
                        operand_article(ty)
                    )
                }
            }
            None => {
                // Left side of `==` / `!=`: the other operand's type is not
                // known yet, so the help names an edit that does check: call
                // the function and make the other operand its type, or
                // replace the name with a value of the other operand's type.
                // A unit function can never be an operand (recheck6 A2).
                if function_type == HType::Unit {
                    format!(
                        "call the function as a statement `{name}(...);`, compare the other operand with a value of the same type (replace it with an `Int` or `Bool` expression if it is not a value), because the function returns no value and neither side may be `()`."
                    )
                } else {
                    format!(
                        "call the function as `{name}(...)` and compare it with {} operand, replacing the other operand if it has another type, because both operands of `==` and `!=` must have the same type, either `Int` or `Bool`.",
                        type_article(function_type)
                    )
                }
            }
        },
        Context::Tail(expected) => {
            if function_type == HType::Unit {
                format!(
                    "call the function `{name}(...);` as a statement first and then give the function a tail value of type `{}` or an explicit `return`, because it returns no value.",
                    expected.name()
                )
            } else if expected == HType::Unit {
                format!(
                    "call the function as `{name}(...)`; its `{}` result cannot be a unit tail, so print it in a statement instead.",
                    function_type.name()
                )
            } else if function_type == expected {
                format!(
                    "call the function as `{name}(...)` to produce the `{}` tail value.",
                    expected.name()
                )
            } else {
                format!(
                    "call the function as `{name}(...)` in a statement, and give the function {} tail value, because its result `{}` does not match the declared return type.",
                    type_article(expected),
                    function_type.name()
                )
            }
        }
        Context::Value => {
            if function_type == HType::Unit {
                format!("call the function as a statement `{name}(...);`; it returns no value.")
            } else {
                format!(
                    "call the function as `{name}(...)` to use its `{}` result.",
                    function_type.name()
                )
            }
        }
        Context::Init => {
            if function_type == HType::Unit {
                format!(
                    "call the function as a statement `{name}(...);`, then initialize the variable with a value such as `0`; it returns no value."
                )
            } else {
                format!(
                    "call the function as `{name}(...)` to initialize the variable with its `{}` result.",
                    function_type.name()
                )
            }
        }
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result,
            own,
            needed,
            kind,
            source,
            produces,
        } => {
            let step = outer_need_step(kind, needed, result, source, produces);
            let repaired = if own == HType::Unit { result } else { own };
            match wanted {
                Some(wanted) if function_type == wanted && peer == Some(HType::Unit) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "call the function as `{name}(...)` to produce the `{}` operand, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                            wanted.name(),
                            operand_article(wanted)
                        ),
                        &step,
                    )
                }
                Some(wanted) if function_type == wanted => join_step(
                    &format!(
                        "call the function as `{name}(...)` to produce the `{}` operand",
                        wanted.name()
                    ),
                    &step,
                ),
                _ if function_type == HType::Unit && peer == Some(HType::Unit) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "call the function as a statement `{name}(...);`; it returns no value; {unwrap}call the `()` operand as a statement too and replace both operands with values of the same type"
                        ),
                        &step,
                    )
                }
                _ if function_type == HType::Unit
                    && wanted.is_none()
                    && peer.is_none()
                    && needed == HType::Unit =>
                {
                    format!(
                        "call the function as a statement `{name}(...);`; it returns no value, then print the other operand in a statement, because the block's value must be `()`."
                    )
                }
                _ if function_type == HType::Unit && peer.is_some() => {
                    // The sibling takes the repaired side's own type, not the
                    // comparison's `Bool` result (recheck28 P2-02).
                    join_step(
                        &format!(
                            "call the function as a statement `{name}(...);`, replace this operand with {} so both operands of `==` or `!=` have the same type",
                            operand_article(repaired)
                        ),
                        &step,
                    )
                }
                _ if function_type == HType::Unit => join_step(
                    &format!(
                        "call the function as a statement `{name}(...);`; it returns no value"
                    ),
                    &step,
                ),
                Some(wanted) => join_step(
                    &format!(
                        "the operator needs an operand of type `{}` and `{name}(...)` returns `{}`, so use an expression of type `{}` instead",
                        wanted.name(),
                        function_type.name(),
                        wanted.name()
                    ),
                    &step,
                ),
                None if peer == Some(HType::Unit) => join_step(
                    &format!(
                        "call the function as `{name}(...)` to produce {}, then call the `()` operand as a statement and replace the `()` operand with a value of the same type, namely {}",
                        type_article(function_type),
                        operand_article(function_type)
                    ),
                    &step,
                ),
                None if matches!(peer, Some(ty) if ty == function_type) => join_step(
                    &format!(
                        "call the function as `{name}(...)` to use its `{}` result",
                        function_type.name()
                    ),
                    &step,
                ),
                None if let Some(ty) = peer => join_step(
                    &format!(
                        "call the function as `{name}(...)` to use its `{}` result, and change the `{}` operand to `{}` so both operands of `==` or `!=` have the same type",
                        function_type.name(),
                        ty.name(),
                        function_type.name()
                    ),
                    &step,
                ),
                None => join_step(
                    &format!(
                        "call the function as `{name}(...)` to use its `{}` result",
                        function_type.name()
                    ),
                    &step,
                ),
            }
        }
    };
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be used as a value"),
        reason,
        help,
    )
}

/// E1008 in an annotated `let` initializer: the binding needs a value of
/// the annotated type, so moving a unit call to a statement must also give
/// the variable a value (recheck25 P2-04).
fn function_used_as_value_init(
    location: &Location,
    name: &str,
    function_type: HType,
    expected: HType,
) -> Diagnostic {
    let reason = "a function name may appear only as the callee of a call, and Reef has no first-class functions.";
    let help = if function_type == expected {
        format!(
            "call the function as `{name}(...)` to initialize the variable with its `{}` result.",
            function_type.name()
        )
    } else if function_type == HType::Unit {
        format!(
            "call the function as a statement `{name}(...);`, then initialize the variable with a value of type `{}` such as `{}`; it returns no value.",
            expected.name(),
            sample_value(expected)
        )
    } else {
        format!(
            "call the function as `{name}(...)` in a statement, then initialize the variable with a value of type `{}`, because its result is `{}`.",
            expected.name(),
            function_type.name()
        )
    };
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be used as a value"),
        reason,
        help,
    )
}

/// E1008 at the left side of an assignment statement. Calling the function,
/// the value-position help, cannot make `f() = 1;` valid, so this help
/// points at a mutable variable instead.
fn function_as_assignment_target(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1008,
        *location,
        format!("function `{name}` cannot be assigned to"),
        "a function name may appear only as the callee of a call, and the target of an assignment must be a mutable variable.",
        format!(
            "assign to a mutable variable instead, or call the function as `{name}(...)` without assigning to it."
        ),
    )
}

fn variable_called_as_function(
    location: &Location,
    name: &str,
    variable_type: HType,
    context: Context,
) -> Diagnostic {
    let reason = "a variable holds a value of type `Int` or `Bool`, and only declared functions can be called.";
    let help = match context {
        Context::Discarded => {
            "remove this expression, or call a declared function instead; a variable cannot be called."
                .to_string()
        }
        Context::Condition => {
            if variable_type == HType::Bool {
                format!(
                    "remove the argument list after `{name}` to test `{name}` directly, or rename the call to the function you meant."
                )
            } else {
                format!(
                    "remove the argument list after `{name}` and compare it, as in `{name} != 0`, or call a declared function instead."
                )
            }
        }
        Context::Return(needed) => {
            let enclosing_return = needed;
            if enclosing_return == HType::Unit {
                format!(
                    "write `return;` without a value, or print `{name}` before returning; a variable cannot be called."
                )
            } else if variable_type == enclosing_return {
                format!(
                    "remove the argument list after `{name}` to return its value, or rename the call to the function you meant."
                )
            } else {
                format!(
                    "return an expression of type `{}`; `{name}` has type `{}`.",
                    enclosing_return.name(),
                    variable_type.name()
                )
            }
        }
        Context::ExpectedInit(expected) => {
            return variable_called_as_function_init(location, name, variable_type, expected);
        }
        Context::Expected(expected) => {
            if expected == HType::Unit {
                format!(
                    "write `print({name})` to show its value, or remove the expression; a variable cannot be called."
                )
            } else if variable_type == expected {
                format!(
                    "remove the argument list after `{name}`, or rename the call to the function you meant."
                )
            } else {
                format!(
                    "use an expression of type `{}`; `{name}` has type `{}`.",
                    expected.name(),
                    variable_type.name()
                )
            }
        }
        Context::Operand(wanted) => {
            if variable_type == wanted {
                format!(
                    "remove the argument list after `{name}` to use its `{}` value as the operand.",
                    wanted.name()
                )
            } else {
                format!(
                    "the operator needs an operand of type `{}` and `{name}` has type `{}`, so use an expression of type `{}` instead.",
                    wanted.name(),
                    variable_type.name(),
                    wanted.name()
                )
            }
        }
        Context::OperandSame(other, _) => match other {
            Some(HType::Unit) => format!(
                "remove the argument list after `{name}` to use its `{}` value, and replace the `()` operand with {}; unit can never be an operand of `==` or `!=`.",
                variable_type.name(),
                operand_article(variable_type)
            ),
            Some(ty) => {
                if variable_type == ty {
                    format!(
                        "remove the argument list after `{name}` to compare its `{}` value.",
                        ty.name()
                    )
                } else {
                    format!(
                        "both operands must have the same type, but `{name}` has type `{}` while the other operand is `{}`; remove the argument list after `{name}` and change the other operand to `{}`, or use a variable of type `{}` here.",
                        variable_type.name(),
                        ty.name(),
                        variable_type.name(),
                        ty.name()
                    )
                }
            }
            None => format!(
                "remove the argument list after `{name}` to use its `{}` value, and compare it with an operand of the same type, replacing the other operand if it has another type; both operands of `==` and `!=` must have the same type, either `Int` or `Bool`.",
                variable_type.name()
            ),
        },
        Context::Tail(expected) => {
            if variable_type == expected {
                format!(
                    "remove the argument list after `{name}` to produce the `{}` tail value.",
                    expected.name()
                )
            } else {
                format!(
                    "this function returns `{}`, `{name}` has type `{}`, so give the function {} tail value or call a declared function that returns it.",
                    expected.name(),
                    variable_type.name(),
                    type_article(expected)
                )
            }
        }
        Context::Value | Context::Init => format!(
            "remove the argument list after `{name}`, or rename the call to the function you meant."
        ),
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result,
            own: _,
            needed,
            kind,
            source,
            produces,
        } => {
            let step = outer_need_step(kind, needed, result, source, produces);
            match wanted {
                Some(wanted) if variable_type == wanted && peer == Some(HType::Unit) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(&format!(
                        "remove the argument list after `{name}` to use its `{}` value as the operand, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                        wanted.name(),
                        operand_article(wanted)
                    ), &step)
                }
                Some(wanted) if variable_type == wanted => join_step(&format!(
                    "remove the argument list after `{name}` to use its `{}` value as the operand",
                    wanted.name()
                ), &step),
                Some(wanted) => join_step(&format!(
                    "the operator needs an operand of type `{}` and `{name}` has type `{}`, so use an expression of type `{}` instead",
                    wanted.name(),
                    variable_type.name(),
                    wanted.name()
                ), &step),
                None if peer == Some(HType::Unit) => join_step(&format!(
                    "remove the argument list after `{name}` to use its `{}` value, call the `()` operand as a statement, and replace the `()` operand with a value of the same type, namely {}, so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    operand_article(variable_type)
                ), &step),
                None if matches!(peer, Some(ty) if ty == variable_type) => join_step(&format!(
                    "remove the argument list after `{name}` to use its `{}` value",
                    variable_type.name()
                ), &step),
                None if let Some(ty) = peer => join_step(&format!(
                    "remove the argument list after `{name}` to use its `{}` value, and change the `{}` operand to `{}` so both operands of `==` or `!=` have the same type",
                    variable_type.name(),
                    ty.name(),
                    variable_type.name()
                ), &step),
                None => join_step(&format!(
                    "remove the argument list after `{name}`, or rename the call to the function you meant"
                ), &step),
            }
        },
    };
    Diagnostic::new(
        codes::E1007,
        *location,
        format!("variable `{name}` cannot be called"),
        reason,
        help,
    )
}

/// E1007 in an annotated `let` initializer: removing the argument list
/// must produce the annotated type and keep the binding (recheck25 P2-04).
fn variable_called_as_function_init(
    location: &Location,
    name: &str,
    variable_type: HType,
    expected: HType,
) -> Diagnostic {
    let reason = "a variable holds a value of type `Int` or `Bool`, and only declared functions can be called.";
    let help = if variable_type == expected {
        format!(
            "remove the argument list after `{name}` to initialize the variable with its `{}` value, or rename the call to the function you meant.",
            expected.name()
        )
    } else {
        format!(
            "remove the argument list after `{name}` and initialize the variable with a value of type `{}`, because `{name}` has type `{}`, or rename the call to the function you meant.",
            expected.name(),
            variable_type.name()
        )
    };
    Diagnostic::new(
        codes::E1007,
        *location,
        format!("variable `{name}` cannot be called"),
        reason,
        help,
    )
}

fn unknown_callee(location: &Location, name: &str, context: Context) -> Diagnostic {
    // Declaring the function or fixing the name is the first step; when the
    // position needs a particular type or the callee cannot satisfy it, the
    // help names the second step too: a return type plus a comparison for a
    // condition (recheck12 A5), a statement form where a value is needed
    // without a type, and the bare `return;` in a unit function.
    let declare = format!("declare the function at the top level with a return type of");
    let help = match context {
        Context::Return(HType::Unit) => {
            // In a function that returns nothing, no user function's result
            // can be returned directly: a unit callee is E1105 and a value
            // callee is E1101, so declaring the function and dropping the
            // return value are both needed (review-9a99154 3, recheck8 A6).
            format!(
                "declare the function at the top level and call it as a statement `{name}(...);` before a bare `return;`, or remove the unused call and write `return;`."
            )
        }
        Context::Return(needed) => format!(
            "{declare} `{}` and call it as `{name}(...);` after the return, or pass it as the value of `return`.",
            needed.name()
        ),
        Context::Tail(expected) if expected != HType::Unit => format!(
            "{declare} `{}` and call it as `{name}(...)`, or call it as a statement and give a tail value of type `{}`.",
            expected.name(),
            expected.name()
        ),
        Context::Expected(expected) if expected != HType::Unit => format!(
            "{declare} `{}` and call it as `{name}(...)`, or declare it to return nothing and use a value of type `{}` instead.",
            expected.name(),
            expected.name()
        ),
        Context::Condition => format!(
            "{declare} `Bool` and call it as `{name}(...)`, or `Int` and compare the result as in `{name}(...) > 0`, because a condition needs a `Bool`."
        ),
        Context::Operand(wanted) => format!(
            "{declare} `{}` and call it as `{name}(...)` to produce the operand, because the operator needs `{}`.",
            wanted.name(),
            wanted.name()
        ),
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => format!(
            "{declare} `{}` and call it as `{name}(...)`, because the other operand has type `{}` and both operands of `==` or `!=` must have the same type.",
            ty.name(),
            ty.name()
        ),
        Context::OperandSame(Some(HType::Unit), _) => format!(
            "{declare} `Int` or `Bool` and call it as `{name}(...)`, and replace the `()` operand, because unit cannot be an operand of `==` or `!=`."
        ),
        Context::OperandSame(None, _) => format!(
            "{declare} `Int` or `Bool` and call it as `{name}(...)` so both operands have the same type."
        ),
        Context::OperandCut {
            wanted,
            peer,
            result,
            needed,
            kind,
            source,
            produces,
            ..
        } => {
            let step = outer_need_step(kind, needed, result, source, produces);
            match wanted {
                Some(wanted) => join_step(
                    &format!("{declare} `{}` and call it as `{name}(...)`", wanted.name()),
                    &step,
                ),
                None if peer == Some(HType::Unit) => join_step(
                    &format!(
                        "{declare} `Int` or `Bool` and call it as `{name}(...)`, and replace the `()` operand with a value of the same type"
                    ),
                    &step,
                ),
                None if let Some(ty) = peer => join_step(
                    &format!(
                        "{declare} `{}` and call it as `{name}(...)`, or declare it to return the other operand's type",
                        ty.name()
                    ),
                    &step,
                ),
                None => join_step(
                    &format!("{declare} `Int` or `Bool` and call it as `{name}(...)`"),
                    &step,
                ),
            }
        }
        Context::Value => format!(
            "{declare} a value type and call it as `{name}(...)`, or call it as a statement `{name}(...);`."
        ),
        Context::Init => format!(
            "{declare} a value type and call it as `{name}(...)` to initialize the variable, or declare it to return nothing and call it as a statement `{name}(...);` first and then initialize the variable with a value such as `0`."
        ),
        Context::ExpectedInit(expected) => format!(
            "{declare} `{}` and call it as `{name}(...)` to initialize the variable, or declare it to return nothing and call it as a statement `{name}(...);` first and then initialize the variable with a value of type `{}` such as `{}`.",
            expected.name(),
            expected.name(),
            sample_value(expected)
        ),
        Context::Expected(HType::Unit) | Context::Tail(HType::Unit) => format!(
            "declare the function at the top level to return nothing and call it as a statement `{name}(...);`, or declare it to return a value type and print the result in a statement."
        ),
        Context::Expected(_)
        | Context::Tail(_)
        | Context::OperandSame(Some(_), _)
        | Context::Discarded => {
            "declare the function at the top level, or fix the spelling of the name.".to_string()
        }
    };
    Diagnostic::new(
        codes::E1002,
        *location,
        format!("unknown function `{name}`"),
        "a call must name a declared function, and no function of this name is declared in the program.",
        help,
    )
}

fn wrong_argument_count(
    location: &Location,
    name: &str,
    expected: usize,
    found: usize,
    context: Context,
    callee_return: HType,
    parenthesised: bool,
) -> Diagnostic {
    let plural = if expected == 1 { "" } else { "s" };
    let help = match context {
        Context::Return(needed) => {
            if needed == HType::Unit {
                // A unit function cannot return a call at all: after fixing
                // the argument count, `return g();` would be E1105
                // (review-9a99154 3, recheck8 A6).
                format!(
                    "pass exactly {expected} argument{plural} to `{name}` and call it as a statement `{name}(...);` before a bare `return;`, because a unit function cannot return a value."
                )
            } else if callee_return == needed {
                format!(
                    "pass exactly {expected} argument{plural} to `{name}` and return its `{}` result.",
                    needed.name()
                )
            } else {
                format!(
                    "pass exactly {expected} argument{plural} to `{name}` and call it as a statement first, then return a value of type `{}`.",
                    needed.name()
                )
            }
        }
        Context::Tail(tail) => {
            if tail == HType::Unit {
                format!("pass exactly {expected} argument{plural} to `{name}`.")
            } else if callee_return == tail {
                format!(
                    "pass exactly {expected} argument{plural} to `{name}` and use its `{}` result as the tail value.",
                    tail.name()
                )
            } else {
                format!(
                    "pass exactly {expected} argument{plural} to `{name}` and call it as a statement first, then give the function a tail value of type `{}`.",
                    tail.name()
                )
            }
        }
        // A position that needs a value type can still reject the call after
        // its argument count is fixed, when the callee returns another type
        // (or unit); name that second step too (recheck11 A5).
        Context::Condition => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Bool {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call}, then call it as a statement first and compare a value such as `0 < 1`, because the function returns no value."
                )
            } else {
                format!(
                    "{call} and compare its `{}` result, as in `{name}(...) > 0`, because a condition needs a `Bool`.",
                    callee_return.name()
                )
            }
        }
        Context::ExpectedInit(needed) if needed != HType::Unit => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == needed {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then initialize the variable with a value of type `{}` such as `{}`, because the function returns no value.",
                    needed.name(),
                    sample_value(needed)
                )
            } else {
                format!(
                    "{call}, then initialize the variable with a value of type `{}` instead, because `{name}(...)` returns `{}`.",
                    needed.name(),
                    callee_return.name()
                )
            }
        }
        Context::Expected(needed) if needed != HType::Unit => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == needed {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then supply a value of type `{}` here, because the function returns no value.",
                    needed.name()
                )
            } else {
                format!(
                    "{call}, then supply an expression of type `{}` instead, because `{name}(...)` returns `{}`.",
                    needed.name(),
                    callee_return.name()
                )
            }
        }
        Context::Operand(wanted) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == wanted {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then use {} operand, because the function returns no value.",
                    type_article(wanted)
                )
            } else {
                format!(
                    "{call}, then use an operand of type `{}` instead, because `{name}(...)` returns `{}`.",
                    wanted.name(),
                    callee_return.name()
                )
            }
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == ty {
                format!("{call}.")
            } else if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then compare {} value, because the function returns no value.",
                    type_article(ty)
                )
            } else {
                format!(
                    "{call}, then compare its `{}` result with another `{}` expression, because both operands must have the same type.",
                    callee_return.name(),
                    callee_return.name()
                )
            }
        }
        // The other operand of `==` or `!=` is unit: unit can never be an
        // operand, so fixing the count alone still leaves the comparison
        // rejected (E1104). The help names both steps, because following
        // only the first one leaves the program rejected (REQ-072, recheck20).
        Context::OperandSame(Some(HType::Unit), peer_wrapped) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                if peer_wrapped {
                    format!(
                        "{call}, remove the parentheses around the `()` operand, call both it and the call as statements first, and compare two values of the same type, because unit cannot be an operand of `==` or `!=`."
                    )
                } else {
                    format!(
                        "{call}, call both it and the `()` operand as statements first, and compare two values of the same type, because unit cannot be an operand of `==` or `!=`."
                    )
                }
            } else {
                let value = if callee_return == HType::Int {
                    "an `Int` value"
                } else {
                    "a `Bool` value"
                };
                format!(
                    "{call} to produce {value}, and replace the `()` operand with {}, because unit cannot be an operand of `==` or `!=`.",
                    operand_article(callee_return)
                )
            }
        }
        // An unconstrained value position (an unannotated `let` initializer
        // or a `print` argument) accepts any value type, but not unit: after
        // the count is fixed, a unit callee still fails as a value
        // (recheck12 A2).
        Context::Value | Context::Init => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then use a value such as `0` here, because the function returns no value."
                )
            } else {
                format!("{call}.")
            }
        }
        // Left side of `==` or `!=` before the other type is known: a unit
        // callee still fails as an operand after the count is fixed, and so
        // does a value callee when the other side has another type. The help
        // names both steps, because following only the count leaves the
        // comparison rejected (REQ-072, recheck18 item 1).
        Context::OperandSame(None, _) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                format!(
                    "{call} and call it as a statement first, then compare two values of the same type, either `Int` or `Bool`, because the function returns no value and unit cannot be an operand of `==` or `!=`."
                )
            } else {
                format!(
                    "{call}, then compare its `{}` result with another `{}` expression, because both operands must have the same type.",
                    callee_return.name(),
                    callee_return.name()
                )
            }
        }
        // An operand of an operator whose own result cannot satisfy the
        // surrounding position: an operand with the wrong type would still
        // fail the operator after the count is fixed, and the outer position
        // still needs its edit (recheck12 A2).
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result,
            own,
            needed,
            kind,
            source,
            produces,
        } => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            let step = outer_need_step(kind, needed, result, source, produces);
            // The comparison's repaired side takes this operator's own result
            // type, not the enclosing comparison's `Bool` (recheck28 P2-02).
            let repaired = if own == HType::Unit { result } else { own };
            match wanted {
                Some(wanted)
                    if callee_return == wanted
                        && matches!(peer, Some(ty) if ty != HType::Unit && ty != repaired) =>
                {
                    let ty = peer.unwrap();
                    join_step(
                        &format!(
                            "{call} to produce {} value, then change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                            type_article(wanted),
                            ty.name(),
                            operand_article(repaired)
                        ),
                        &step,
                    )
                }
                Some(wanted) if callee_return == wanted && peer == Some(HType::Unit) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    // The unit sibling matches this operator's own result
                    // type, which is `Bool` for a comparison and `Int` for
                    // arithmetic under one (recheck26 P2-02, recheck28
                    // P2-02).
                    join_step(
                        &format!(
                            "{call} to produce {} value, then {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                            type_article(wanted),
                            operand_article(repaired)
                        ),
                        &step,
                    )
                }
                Some(wanted) if callee_return == wanted => join_step(
                    &format!(
                        "{call} and use its `{}` result as the operand",
                        wanted.name()
                    ),
                    &step,
                ),
                Some(wanted) if callee_return == HType::Unit => join_step(
                    &format!(
                        "{call}, then call it as a statement first, because the function returns no value, and use {} instead",
                        operand_article(wanted)
                    ),
                    &step,
                ),
                Some(wanted) => join_step(
                    &format!(
                        "{call} and use {} operand instead, because `{name}(...)` returns `{}`",
                        type_article(wanted),
                        callee_return.name()
                    ),
                    &step,
                ),
                None => match (peer, callee_return) {
                    // A comparison cut whose sibling was already checked:
                    // naming only the count would leave the comparison
                    // rejected, so each arm also names the operand edit
                    // (recheck21 P2-01, recheck22 P2-01).
                    (Some(HType::Unit), HType::Unit) if peer_wrapped => join_step(
                        &format!(
                            "{call}, remove the parentheses around the `()` operand, call both it and the call as statements first, and compare two values of the same type"
                        ),
                        &step,
                    ),
                    (Some(HType::Unit), HType::Unit) => join_step(
                        &format!(
                            "{call}, call both it and the `()` operand as statements first, and compare two values of the same type"
                        ),
                        &step,
                    ),
                    (Some(HType::Unit), ret) if peer_wrapped => join_step(
                        &format!(
                            "{call} to produce {}, remove the parentheses around the `()` operand and call it as a statement too, then compare the result with another `{}` expression",
                            type_article(ret),
                            ret.name()
                        ),
                        &step,
                    ),
                    (Some(HType::Unit), ret) => join_step(
                        &format!(
                            "{call} to produce {}, call the `()` operand as a statement too, and compare the result with another `{}` expression",
                            type_article(ret),
                            ret.name()
                        ),
                        &step,
                    ),
                    (Some(ty), HType::Unit) => join_step(
                        &format!(
                            "{call}, then call it as a statement first, because the function returns no value, and compare the `{}` operand with another `{}` expression",
                            ty.name(),
                            ty.name()
                        ),
                        &step,
                    ),
                    (Some(ty), ret) if ret != ty => join_step(
                        &format!(
                            "{call} to produce {}, and replace the `{}` operand with {} so both operands have type `{}`",
                            type_article(ret),
                            ty.name(),
                            operand_article(ret),
                            ret.name()
                        ),
                        &step,
                    ),
                    (None, HType::Unit) => join_step(
                        &format!(
                            "{call}, then call it as a statement first, because the function returns no value, and compare two values of the same type, either `Int` or `Bool`, replacing the other operand if it is not a value"
                        ),
                        &step,
                    ),
                    (None, ret) => join_step(
                        &format!(
                            "{call}, then compare its `{}` result with another `{}` expression, replacing the other operand if it has another type, because both operands must have the same type",
                            ret.name(),
                            ret.name()
                        ),
                        &step,
                    ),
                    (_, _) => join_step(&format!("{call}"), &step),
                },
            }
        }
        // A unit position (a unit function tail or a `main` tail): a callee
        // that returns a value still cannot be a unit tail after the count is
        // fixed, so the call must become a statement (recheck12 A2).
        Context::Expected(HType::Unit) => {
            let call = format!("pass exactly {expected} argument{plural} to `{name}`");
            if callee_return == HType::Unit {
                format!("{call}.")
            } else {
                format!(
                    "{call} and call it as a statement `{name}(...);` instead, because its `{}` result cannot be a unit tail.",
                    callee_return.name()
                )
            }
        }
        // A discarded statement accepts any return type, and a value
        // position accepts any value type, so fixing the count is enough.
        _ => format!("pass exactly {expected} argument{plural} to `{name}`."),
    };
    let help = if parenthesised {
        format!(
            "remove the parentheses around the call and {}",
            lower_first(&help)
        )
    } else {
        help
    };
    Diagnostic::new(
        codes::E1103,
        *location,
        format!(
            "function `{name}` takes {} argument{}, found {found}",
            expected, plural
        ),
        "the number of arguments in a call must equal the number of parameters in the declaration.",
        help,
    )
}

/// Lowercases the first character of `text`, for a sentence embedded after
/// a prefix such as "remove the parentheses around the call and ".
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The type a surrounding position requires, when it requires a value type,
/// with the kind of position for the help of an undefined name inside an
/// operator operand.
fn outer_value_need(context: Context) -> Option<(HType, NeedKind)> {
    match context {
        Context::Condition => Some((HType::Bool, NeedKind::Condition)),
        // A unit-returning function has no valid return operand, so the
        // outer need is `()`: an operator's result can never satisfy it
        // (recheck12 A1).
        Context::Return(ty) => Some((ty, NeedKind::Return)),
        // A unit function tail (`main` or a function with no return type)
        // keeps its requirement through an operator: declaring the name alone
        // leaves `missing + 1` as a value where the block must produce `()`,
        // so the operand help must also say to print the result in a
        // statement (recheck17 R17-P2-02).
        Context::Tail(ty) => Some((ty, NeedKind::Tail)),
        Context::Expected(ty) | Context::ExpectedInit(ty) => Some((ty, NeedKind::Expected)),
        // An operand position of an enclosing operator requires the
        // operator's operand type, so an inner operator whose result is
        // another type can carry that requirement down (recheck12 A1).
        Context::Operand(ty) if ty != HType::Unit => Some((ty, NeedKind::Operand)),
        // An operator inside an already-cut operand keeps the outermost
        // mismatch's need, so a second operator level cannot drop it
        // (recheck11 A2, recheck12 A1).
        Context::OperandCut { needed, kind, .. } => Some((needed, kind)),
        _ => None,
    }
}

/// The edit an enclosing position still needs after an expression whose
/// result type is `result` is repaired: an equality sibling that is unit or
/// has another type is named with its replacement, and an outer position
/// step is appended when the enclosing operator's result still cannot
/// satisfy it (recheck25 P2-01).
/// The edit a plain surrounding position still needs when the enclosing
/// call's own result type cannot satisfy it (recheck26 P2-01).
fn enclosing_position_step(context: Context, result: HType) -> Option<String> {
    match context {
        Context::Condition if result == HType::Unit => Some(
            "call the function as a statement first, then write a `Bool` condition such as `0 < 1`"
                .to_string(),
        ),
        Context::Condition if result != HType::Bool => {
            Some("compare its result because a condition needs a `Bool`".to_string())
        }
        Context::Expected(needed) | Context::ExpectedInit(needed) => {
            Some(call_result_step(context, needed, result)).filter(|step| !step.is_empty())
        }
        Context::Tail(needed) | Context::Return(needed) => {
            Some(call_result_step(context, needed, result)).filter(|step| !step.is_empty())
        }
        // An unannotated `let` initializer keeps its binding, so moving a unit
        // call to a statement leaves a value to initialize it with
        // (recheck28 P2-01).
        Context::Init if result == HType::Unit => Some(
            "call it as a statement first, then initialize the variable with a value such as `0`, because the call returns no value"
                .to_string(),
        ),
        // A `print` argument cannot be unit, so a moved call leaves a value to
        // supply in its place (recheck28 P2-01).
        Context::Value if result == HType::Unit => Some(
            "call it as a separate statement first, then supply a value here, because the call returns no value"
                .to_string(),
        ),
        _ => None,
    }
}

/// How the surrounding position is satisfied after a call whose result has
/// type `result` is repaired, when the position needs `needed`.
fn call_result_step(context: Context, needed: HType, result: HType) -> String {
    if needed == HType::Unit {
        // A unit call already satisfies a unit tail or statement, so only a
        // return operand still needs an edit: the operand goes and the
        // statement stays (recheck28 P2-01).
        if result == HType::Unit {
            return if matches!(context, Context::Return(_)) {
                "call it as a statement first, then write `return;` without a value, because the call returns no value"
                    .to_string()
            } else {
                String::new()
            };
        }
        if matches!(context, Context::Return(_)) {
            "print the result in a statement and write `return;` without a value".to_string()
        } else {
            "print the result in a statement, because the block's value must be `()`".to_string()
        }
    } else if result == HType::Unit {
        format!(
            "call it as a statement first, then supply {} here, because the call returns no value",
            operand_article(needed)
        )
    } else if needed == HType::Bool {
        "compare its result because the position needs a `Bool`".to_string()
    } else {
        "use an `Int` expression instead of the call, because the call returns a `Bool`".to_string()
    }
}

fn enclosing_operand_step(context: Context, result: HType) -> Option<String> {
    match context {
        Context::OperandSame(Some(HType::Unit), claimed) => {
            let text = if result == HType::Unit {
                "call both operands as statements first and compare two values of the same type, because neither `()` operand can be compared".to_string()
            } else {
                let unwrap = if claimed {
                    "remove the parentheses around the `()` operand, "
                } else {
                    ""
                };
                format!(
                    "{unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    operand_article(result)
                )
            };
            Some(text)
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit && result != ty => {
            if result == HType::Unit {
                Some(format!(
                    "call the function as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    operand_article(ty)
                ))
            } else {
                Some(format!(
                    "change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                    ty.name(),
                    operand_article(result)
                ))
            }
        }
        Context::OperandSame(None, _) if result == HType::Unit => Some(
            "call the function as a statement and compare two values of the same type, because unit cannot be an operand of `==` or `!=`"
                .to_string(),
        ),
        Context::Operand(wanted) if result != wanted => {
            if result == HType::Unit {
                Some(format!(
                    "call the function as a statement and replace it with {}, because the operator needs that operand type",
                    operand_article(wanted)
                ))
            } else if wanted == HType::Bool && result == HType::Int {
                Some(
                    "compare the call's result, as in `n(...) == 0`, so the operand is a `Bool`"
                        .to_string(),
                )
            } else if wanted == HType::Int && result == HType::Bool {
                Some(
                    "replace the call with an `Int` expression because the operator needs an `Int` operand"
                        .to_string(),
                )
            } else {
                None
            }
        }
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result: outer_result,
            own,
            needed,
            kind,
            source,
            produces,
        } => {
            // The comparison's repaired side takes the inner expression's own
            // type; the enclosing result still decides the position step
            // (recheck28 P2-02).
            let own_type = own;
            if let Some(ty) = wanted
                && result != ty
            {
                let _ = peer_wrapped;
                return Some(format!(
                    "the operator needs an operand of type `{}`, so use {} instead, then {}",
                    ty.name(),
                    operand_article(ty),
                    outer_need_step(kind, needed, outer_result, source, produces)
                        .trim_start_matches("and ")
                ));
            }
            // The comparison itself has no operand requirement, so a
            // repaired side needs the same sibling and destination steps
            // the comparison's own operand context names (recheck28 P2-01).
            if wanted.is_none() {
                let inner =
                    enclosing_operand_step(Context::OperandSame(peer, peer_wrapped), result)?;
                let inner = inner.trim_end_matches('.');
                let step = outer_need_step(kind, needed, outer_result, source, produces);
                let step = step.trim_start_matches("and ");
                let joined = join_step(&inner, step);
                return Some(joined.trim_end_matches('.').to_string());
            }
            // The sibling must match the type of the expression being
            // repaired when that type is a value type; the comparison's own
            // `Bool` result is only the fallback (recheck26 P2-01).
            let repaired = if own_type != HType::Unit {
                own_type
            } else if result != HType::Unit {
                result
            } else {
                outer_result
            };
            let mut clauses: Vec<String> = Vec::new();
            match peer {
                Some(HType::Unit) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    if outer_result == HType::Unit {
                        clauses.push(format!(
                            "{unwrap}call the `()` operand as a statement too, because unit cannot be an operand of `==` or `!=`"
                        ));
                    } else {
                        clauses.push(format!(
                            "{unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                            operand_article(repaired)
                        ));
                    }
                }
                Some(ty) if ty != HType::Unit && repaired != ty => {
                    clauses.push(format!(
                        "change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                        ty.name(),
                        operand_article(repaired)
                    ));
                }
                _ => {}
            }
            if needed != outer_result {
                let step = outer_need_step(kind, needed, outer_result, source, produces);
                clauses.push(step.trim_start_matches("and ").to_string());
            }
            if clauses.is_empty() {
                None
            } else {
                Some(clauses.join(", then "))
            }
        }
        _ => None,
    }
}

/// The operand context for a unary operator: when the operator sits inside an
/// operand whose position already rejects an outer result, the outer
/// mismatch is kept so the help names the operator the position actually
/// rejects; otherwise a conflict between the operator's own result and the
/// surrounding position is recorded, and a compatible case keeps the plain
/// operand type (recheck12 A1).
fn unary_operand_context(outer: Context, op: UnOp, wanted: HType, result: HType) -> Context {
    if let Context::OperandCut {
        peer,
        peer_wrapped,
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            peer,
            peer_wrapped,
            wanted: Some(wanted),
            result: outer_result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        let (source, produces) = unary_source(op);
        return Context::OperandCut {
            peer: None,
            peer_wrapped: false,
            wanted: Some(wanted),
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    // A unary operator inside a comparison with a known non-unit peer must
    // still produce that peer's type, so its operand keeps the peer
    // requirement (recheck25 P2-01).
    if let Context::OperandSame(Some(ty), peer_wrapped) = outer
        && (ty == HType::Unit || result != ty)
        && result != HType::Unit
    {
        let (source, produces) = unary_source(op);
        // The peer field carries the comparison's requirement; when the peer
        // is a concrete type the unary cannot produce, the help changes that
        // peer rather than asking the unary to change its result type, so the
        // outer step is empty (recheck28 P3-01).
        let needed = if ty == HType::Unit { result } else { result };
        let kind = NeedKind::Operand;
        return Context::OperandCut {
            wanted: Some(wanted),
            peer: Some(ty),
            peer_wrapped,
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    Context::Operand(wanted)
}

/// The noun phrase and clause for what a unary operator produces.
fn unary_source(op: UnOp) -> (&'static str, &'static str) {
    match op {
        UnOp::Neg => ("the arithmetic expression", "`-` produces an `Int`"),
        UnOp::Not => ("the `!` expression", "`!` produces a `Bool`"),
    }
}

/// The noun phrase and clause for what a binary operator produces.
fn binary_source(op: BinOp) -> (&'static str, &'static str) {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            ("the comparison", "a comparison produces a `Bool`")
        }
        BinOp::And => ("the `&&` expression", "`&&` produces a `Bool`"),
        BinOp::Or => ("the `||` expression", "`||` produces a `Bool`"),
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            ("the arithmetic expression", "arithmetic produces an `Int`")
        }
    }
}

/// The operand context for an operator whose operands must have `wanted`
/// and whose own result is `result`: when the surrounding position needs a
/// different type, the operand carries that fact so an undefined name is
/// not told to declare a type that would still fail at the position
/// (recheck9 item 1).
fn operand_context(outer: Context, op: BinOp, wanted: HType, result: HType) -> Context {
    // Keep an outer mismatch already recorded by an enclosing operator; this
    // operator only adds its direct operand requirement (recheck12 A1).
    if let Context::OperandCut {
        peer,
        peer_wrapped,
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            peer,
            peer_wrapped,
            wanted: Some(wanted),
            result: outer_result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        let (source, produces) = binary_source(op);
        return Context::OperandCut {
            peer: None,
            peer_wrapped: false,
            wanted: Some(wanted),
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    // An operator inside a comparison with a known non-unit peer must still
    // produce that peer's type, so its operands keep the peer requirement
    // (recheck24 P2-01).
    if let Context::OperandSame(Some(ty), peer_wrapped) = outer
        && (ty == HType::Unit || result != ty)
        && result != HType::Unit
    {
        let (source, produces) = binary_source(op);
        let (needed, kind) = if ty == HType::Unit {
            (result, NeedKind::Operand)
        } else {
            (ty, NeedKind::Operand)
        };
        return Context::OperandCut {
            wanted: Some(wanted),
            peer: Some(ty),
            peer_wrapped,
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    Context::Operand(wanted)
}

fn comparison_operand_context(
    outer: Context,
    other: Option<HType>,
    other_wrapped: bool,
) -> Context {
    // Keep an outer mismatch already recorded by an enclosing operator; the
    // comparison operands only know that both sides must share one type
    // (recheck12 A1).
    if let Context::OperandCut {
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            wanted: None,
            peer: other,
            peer_wrapped: other_wrapped,
            result: outer_result,
            own: HType::Bool,
            needed,
            kind,
            source,
            produces,
        };
    }
    let result = HType::Bool;
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        return Context::OperandCut {
            wanted: None,
            peer: other,
            peer_wrapped: other_wrapped,
            result,
            own: HType::Bool,
            needed,
            kind,
            source: "the comparison",
            produces: "a comparison produces a `Bool`",
        };
    }
    Context::OperandSame(other, other_wrapped)
}

/// The type a surrounding position requires, when it requires a value type.
/// A unit position, a value position, and the unknown side of a comparison
/// require no particular type.
fn required_type(context: Context) -> Option<HType> {
    match context {
        Context::Condition => Some(HType::Bool),
        Context::Return(ty) if ty != HType::Unit => Some(ty),
        Context::Expected(ty)
        | Context::ExpectedInit(ty)
        | Context::Tail(ty)
        | Context::Operand(ty)
            if ty != HType::Unit =>
        {
            Some(ty)
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => Some(ty),
        Context::OperandCut { needed, .. } => Some(needed),
        _ => None,
    }
}

fn bad_unary_operand(
    location: Location,
    op: UnOp,
    operand: HType,
    context: Context,
    operand_wrapped: bool,
) -> Diagnostic {
    let (symbol, wanted) = match op {
        UnOp::Neg => ("-", "Int"),
        UnOp::Not => ("!", "Bool"),
    };
    let wanted_ty = HType::unary_result(op);
    let result = HType::unary_result(op);
    let required = required_type(context);
    let unit_position = matches!(
        context,
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
    );
    let condition = context == Context::Condition;
    // The enclosing operator's required operand type, when this expression
    // is an operand of a cut: replacing the whole operator expression must
    // produce that type, not the outer operator's result (recheck25 P2-03).
    let cut_step = match context {
        Context::OperandCut {
            wanted: enclosing_wanted,
            needed,
            kind,
            source,
            produces,
            result: outer_result,
            ..
        } => {
            let step = outer_need_step(kind, needed, outer_result, source, produces);
            Some((
                step.strip_prefix("and ").unwrap_or(&step).to_string(),
                outer_result,
                enclosing_wanted,
            ))
        }
        _ => None,
    };
    let unit_return = context == Context::Return(HType::Unit);
    // No operator in M1 accepts a unit operand, so the generic "use an
    // operator that accepts ()" advice would always fail again; a unit
    // operand comes from a call or print that belongs in its own statement.
    // When the operator's own result cannot satisfy the surrounding
    // position (`if -true {}`, `fn main() { !1 }`), fixing the operand would
    // still fail there, so the help names the type the position needs or
    // the print step (review-9a99154 3, recheck23 P2-04).
    let help = if let Some((step, outer_result, enclosing_wanted)) = cut_step {
        let _ = outer_result;
        if let Some(ty) = enclosing_wanted
            && ty != result
        {
            // The enclosing operator needs another type of this expression:
            // fixing only this operand still leaves a wrong operand for it
            // (recheck24 P2-04, recheck25 P2-03).
            join_step(
                &format!(
                    "replace the `{symbol}` expression with an expression of type `{}`, then",
                    ty.name()
                ),
                &step,
            )
        } else if operand == HType::Unit {
            // Moving the call to a statement removes the operand, so the
            // replacement value is named as well (recheck25 P2-04).
            let unwrap = if operand_wrapped {
                "remove the parentheses around the call, "
            } else {
                ""
            };
            join_step(
                &format!(
                    "replace the `()` operand with an expression of type `{wanted}`, or {unwrap}call the function as a separate statement first and use an expression of type `{wanted}` such as `{}` as the operand, then",
                    sample_value(wanted_ty)
                ),
                &step,
            )
        } else {
            join_step(&format!("change the operand to `{wanted}`, then"), &step)
        }
    } else if unit_return {
        format!(
            "change the operand to `{wanted}`, print the result in a statement, and write `return;` without a value."
        )
    } else if unit_position {
        format!(
            "change the operand to `{wanted}` and print the result in a statement, because the block's value must be `()`."
        )
    } else if required.is_some_and(|needed| needed != result) {
        if result == HType::Bool {
            "`!` produces a `Bool`, but an `Int` value is required here, so write an `Int` expression instead."
                .to_string()
        } else {
            "`-` produces an `Int`, but a `Bool` value is required here, so write a `Bool` expression instead, such as a comparison `0 < 1`."
                .to_string()
        }
    } else if operand == HType::Unit {
        let unwrap = if operand_wrapped {
            "remove the parentheses around the call, "
        } else {
            ""
        };
        let value = sample_value(wanted_ty);
        let base = format!(
            "replace the `()` operand with an expression of type `{wanted}`, or {unwrap}call the function as a separate statement first and use a value such as `{value}` as the operand"
        );
        if condition {
            format!("{base}, then write a `Bool` condition such as `0 < 1`.")
        } else if unit_position {
            format!(
                "{base}, then print the result in a statement, because the block's value must be `()`."
            )
        } else {
            format!("{base}.")
        }
    } else if unit_position {
        format!(
            "change the operand to `{wanted}` and print the result in a statement, because the block's value must be `()`."
        )
    } else if op == UnOp::Neg && operand == HType::Bool {
        // A Bool operand of `-` is usually a comparison; there is no
        // operator that accepts a Bool here, so the help names the Int
        // value to negate instead.
        "replace the operand with the `Int` value to negate, such as a variable or a literal, because a `Bool` has no negated form."
            .to_string()
    } else {
        format!(
            "change the operand to `{wanted}`, because `{symbol}` is defined only on `{wanted}`."
        )
    };
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}`",
            operand.name()
        ),
        format!("the `{symbol}` operator requires an operand of type `{wanted}`."),
        help,
    )
}

/// Rewrites the "or call the function as a separate statement instead"
/// alternative of a binary-operand help into a complete edit for the
/// surrounding position: the moved call leaves a hole that must be filled
/// with a value, and a unit tail or initializer must still receive a
/// complete value (recheck25 P2-04). Returns the rewritten help and whether
/// the position's final step is already included.
fn rewrite_statement_alternative(
    help: &str,
    context: Context,
    result: HType,
    lhs_unit_wrapped: bool,
    rhs_unit_wrapped: bool,
    operand_type: Option<HType>,
) -> (String, bool) {
    // Keep the raw context: an annotated initializer's dedicated arm is only
    // reachable without normalizing it to `Expected` first (recheck26 P3-01).
    let unwrap = if lhs_unit_wrapped || rhs_unit_wrapped {
        "remove the parentheses around the `()` operand, "
    } else {
        ""
    };
    let (replacement, handled_step) = match context {
        Context::Condition => (
            format!(
                "or {unwrap}call the function as a separate statement first, then write a `Bool` condition such as `0 < 1`."
            ),
            true,
        ),
        Context::Init => (
            format!(
                "or {unwrap}call the function as a separate statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                result.name(),
                sample_value(result)
            ),
            true,
        ),
        Context::ExpectedInit(ty) if ty != HType::Unit => (
            format!(
                "or {unwrap}call the function as a separate statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                ty.name(),
                sample_value(ty)
            ),
            true,
        ),
        Context::ExpectedInit(HType::Unit) => (String::new(), false),
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit) => {
            let value = match result {
                HType::Int => "an `Int` expression such as `0 + 1`",
                HType::Bool => "a `Bool` expression such as `0 < 1`",
                HType::Unit => "a value",
            };
            (
                format!(
                    "or {unwrap}call the function as a separate statement first, then print {value} in a statement, because the block's value must be `()`."
                ),
                true,
            )
        }
        Context::Expected(ty) | Context::Tail(ty) | Context::Return(ty) | Context::Operand(ty)
            if ty != HType::Unit =>
        {
            (
                format!(
                    "or {unwrap}call the function as a separate statement first, then supply a value of type `{}` here.",
                    ty.name()
                ),
                true,
            )
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => (
            format!(
                "or {unwrap}call the function as a separate statement first, then supply a value of type `{}` here.",
                ty.name()
            ),
            true,
        ),
        // An unconstrained value position (a `print` argument or an untyped
        // operand): the moved call still needs a replacement for the operand
        // (recheck25 P2-04).
        Context::Value => (
            match operand_type {
                Some(ty) if ty != HType::Unit => format!(
                    "or {unwrap}call the function as a separate statement first, then use {} as the operand and make both operands `{}`.",
                    operand_article(ty),
                    ty.name()
                ),
                _ => format!(
                    "or {unwrap}call the function as a separate statement first, then compare two values of the same type."
                ),
            },
            true,
        ),
        _ => (String::new(), false),
    };
    if replacement.is_empty() {
        return (help.to_string(), false);
    }
    let plural = replacement.replace(
        "call the function as a separate statement first",
        "call the functions as separate statements first",
    );
    let rewritten = help
        .replace(
            "or call the function as a separate statement instead.",
            &replacement,
        )
        .replace(
            "or call the functions as separate statements instead.",
            &plural,
        );
    // A replacement that matched no statement alternative did not add the
    // position's final step, so the caller must still append it (recheck26
    // P2-03).
    (rewritten.clone(), handled_step && rewritten != help)
}

/// The type the operator requires of its operands, used to complete the
/// statement alternative: it comes from the operator, never from the
/// sibling, which can have another type (recheck26 P2-03). For `==` and
/// `!=` either value type fits, so the non-unit sibling is named when it is
/// a value type and the operand is otherwise unconstrained.
fn statement_operand_type(op: BinOp, lhs: HType, rhs: HType) -> Option<HType> {
    match HType::binary_operand(op) {
        // `Eq`/`Ne` accept either value type, so the non-unit sibling names
        // the operand type when one side is unit (review29 task 9).
        HType::Unit => match (lhs, rhs) {
            (HType::Unit, other) | (other, HType::Unit) if other != HType::Unit => Some(other),
            _ => None,
        },
        required => Some(required),
    }
}

fn bad_binary_operands(
    location: Location,
    op: BinOp,
    lhs: HType,
    rhs: HType,
    lhs_wrapped: bool,
    rhs_wrapped: bool,
    required: Option<HType>,
    context: Context,
) -> Diagnostic {
    let _ = (lhs_wrapped, rhs_wrapped);
    let symbol = op.symbol();
    let unit_operand = lhs == HType::Unit || rhs == HType::Unit;
    let both_unit = lhs == HType::Unit && rhs == HType::Unit;
    let mixed = !unit_operand && lhs != rhs;
    let both_bool = lhs == HType::Bool && rhs == HType::Bool;
    let both_int = lhs == HType::Int && rhs == HType::Int;
    let result = HType::binary_result(op);
    // The reason is the operator's own rule, never a type the operator does
    // not require (recheck12 A3): `&&` and `||` require two `Bool` operands,
    // arithmetic and ordering require two `Int` operands, and `==` / `!=`
    // require both operands to have the same type.
    let reason = match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            format!("the `{symbol}` operator requires two operands of type `Int`.")
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            format!("the `{symbol}` operator compares two operands of type `Int`.")
        }
        BinOp::And | BinOp::Or => {
            format!("the `{symbol}` operator requires two operands of type `Bool`.")
        }
        BinOp::Eq | BinOp::Ne => {
            format!(
                "the `{symbol}` operator requires both operands to have the same type, either `Int` or `Bool`."
            )
        }
    };
    // When the operator's own result cannot satisfy the surrounding
    // position (`if true + false {}`, `fn f() -> Int { true && false }`),
    // fixing only the operands would still fail at the position; the help
    // names the type the position needs instead of a replacement that would
    // change the result type to the wrong one (recheck12 A3).
    if let Some(needed) = required {
        if needed != result {
            if let Context::OperandCut {
                wanted: Some(enclosing_wanted),
                result: outer_result,
                ..
            } = context
                && enclosing_wanted != result
            {
                // The enclosing operator needs another operand type for
                // this expression; fixing this operator's operands alone
                // leaves it wrong (recheck24 P2-04). The replacement type is
                // that operand type, not the enclosing operator's result
                // (recheck25 P2-03).
                let (_, kind) = outer_value_need(context).unwrap_or((needed, NeedKind::Tail));
                let (outer_source, outer_produces) = match context {
                    Context::OperandCut {
                        source, produces, ..
                    } => (source, produces),
                    _ => binary_source(op),
                };
                let step =
                    outer_need_step(kind, needed, outer_result, outer_source, outer_produces);
                let step = step.strip_prefix("and ").unwrap_or(&step);
                let replace = join_step(
                    &format!(
                        "replace the `{symbol}` expression with {} instead, then",
                        operand_article(enclosing_wanted)
                    ),
                    &step,
                );
                return Diagnostic::new(
                    codes::E1104,
                    location,
                    format!(
                        "operator `{symbol}` cannot be applied to `{}` and `{}`",
                        lhs.name(),
                        rhs.name()
                    ),
                    reason,
                    replace,
                );
            }
            let help = if needed == HType::Unit {
                // The operator's result cannot be a unit value: fix the
                // operands and then perform the position's step (print the
                // result in a statement, or write `return;` after printing)
                // (recheck22 P2-03).
                let (_, kind) = outer_value_need(context).unwrap_or((needed, NeedKind::Tail));
                let (source, produces) = binary_source(op);
                let step = outer_need_step(kind, needed, result, source, produces);
                let step = step.strip_prefix("and ").unwrap_or(&step);
                let fix = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        "make both operands `Int`"
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        "replace both operands with `Int` expressions"
                    }
                    BinOp::And | BinOp::Or => "make both operands `Bool`",
                    BinOp::Eq | BinOp::Ne => {
                        "make both operands the same type, either `Int` or `Bool`"
                    }
                };
                join_step(&format!("{fix}, then"), &step)
            } else if result == HType::Bool {
                format!(
                    "`{symbol}` produces a `Bool`, but an `Int` value is required here, so write an `Int` expression instead."
                )
            } else if result == HType::Int
                && matches!(
                    context,
                    Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
                )
            {
                // An arithmetic operator in a unit tail produces an Int, not
                // a unit value: fix the operands, then print the result in a
                // statement (recheck23 P2-04).
                let fix = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        "make both operands `Int`"
                    }
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                        "replace both operands with `Int` expressions"
                    }
                    BinOp::And | BinOp::Or => "make both operands `Bool`",
                    BinOp::Eq | BinOp::Ne => {
                        "make both operands the same type, either `Int` or `Bool`"
                    }
                };
                format!(
                    "{fix}, then print the result in a statement, because the block's value must be `()`."
                )
            } else if both_bool {
                "write `==` or `!=` to compare the two `Bool` values, or replace both operands with `Int` values and compare the result, as in `1 + 0 > 0`."
                    .to_string()
            } else if both_unit {
                "replace both `()` operands with `Int` expressions and compare the result, as in `1 + 0 > 0`, or call the functions as separate statements instead."
                    .to_string()
            } else if unit_operand
                && (lhs != HType::Unit && lhs != HType::Int
                    || rhs != HType::Unit && rhs != HType::Int)
            {
                "replace the `()` operand with an `Int` expression and the other operand with an `Int` expression, then compare the result, as in `1 + 0 > 0`, or call the function as a separate statement instead."
                    .to_string()
            } else if unit_operand {
                "replace the `()` operand with an `Int` expression and compare the result, as in `1 + 0 > 0`, or call the function as a separate statement instead."
                    .to_string()
            } else {
                format!(
                    "make both operands `Int` and compare the result, as in `1 + 0 > 0`; `{symbol}` produces an `Int`, so compare it to get a `Bool`."
                )
            };
            let operand_type = statement_operand_type(op, lhs, rhs);
            let (help, _) = rewrite_statement_alternative(
                &help,
                context,
                result,
                lhs == HType::Unit && lhs_wrapped,
                rhs == HType::Unit && rhs_wrapped,
                operand_type,
            );
            return Diagnostic::new(
                codes::E1104,
                location,
                format!(
                    "operator `{symbol}` cannot be applied to `{}` and `{}`",
                    lhs.name(),
                    rhs.name()
                ),
                reason,
                help,
            );
        }
    }
    // The operands do not match the operator's own rule and the result type
    // is fine for the position: the help names an edit that fixes the
    // operands and keeps the result type (recheck12 A3).
    let help = match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            if both_unit {
                "the operator needs two `Int` operands: replace both `()` operands with `Int` expressions, or call the functions as separate statements instead.".to_string()
            } else if unit_operand
                && (lhs != HType::Unit && lhs != HType::Int
                    || rhs != HType::Unit && rhs != HType::Int)
            {
                "the operator needs two `Int` operands: replace the `()` operand with an `Int` expression and the other operand with an `Int` expression, or call the function as a separate statement instead.".to_string()
            } else if unit_operand {
                if matches!(
                    context,
                    Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
                ) {
                    // Fixing the operand alone still leaves an `Int` where the
                    // block must produce `()` (recheck28 P2-03).
                    "replace the `()` operand with an `Int` expression and print the result in a statement; or call the function as a separate statement instead.".to_string()
                } else {
                    "replace the `()` operand with an `Int` expression, or call the function as a separate statement instead.".to_string()
                }
            } else if mixed {
                format!(
                    "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together."
                )
            } else if both_bool {
                // Comparing two Bool values with `==` would produce a Bool,
                // so it is only a valid edit when the position needs no
                // particular type; in an `Int` position only the arithmetic
                // edit keeps the result type (recheck12 A3).
                if required.is_none() {
                    "write `==` or `!=` to compare the two `Bool` values, or replace both operands with `Int` values to do arithmetic."
                        .to_string()
                } else {
                    "replace both operands with `Int` values; arithmetic produces an `Int`, not a `Bool`."
                        .to_string()
                }
            } else {
                "change both operands to `Int`; arithmetic is defined on `Int` only.".to_string()
            }
        }
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if both_unit {
                "the operator compares two `Int` operands: replace both `()` operands with `Int` expressions, or call the functions as separate statements instead.".to_string()
            } else if unit_operand && (lhs == HType::Bool || rhs == HType::Bool) {
                "replace the `()` operand with an `Int` expression and the other operand with an `Int` expression; a comparison compares two `Int` values, or call the function as a separate statement instead.".to_string()
            } else if unit_operand {
                if matches!(
                    context,
                    Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
                ) {
                    // Fixing the operand alone still leaves an `Int` where the
                    // block must produce `()` (recheck28 P2-03).
                    "replace the `()` operand with an `Int` expression and print the result in a statement; or call the function as a separate statement instead.".to_string()
                } else {
                    "replace the `()` operand with an `Int` expression, or call the function as a separate statement instead.".to_string()
                }
            } else if mixed {
                "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.".to_string()
            } else {
                "change both operands to `Int`; a comparison compares two `Int` values.".to_string()
            }
        }
        BinOp::And | BinOp::Or => {
            if both_unit {
                "the operator needs two `Bool` operands: replace both `()` operands with `Bool` expressions, or call the functions as separate statements instead.".to_string()
            } else if unit_operand
                && (lhs != HType::Unit && lhs != HType::Bool
                    || rhs != HType::Unit && rhs != HType::Bool)
            {
                "the operator needs two `Bool` operands: replace the `()` operand with a `Bool` expression and the other operand with a comparison such as `0 < 1`, or call the function as a separate statement instead.".to_string()
            } else if unit_operand {
                "replace the `()` operand with a `Bool` expression, or call the function as a separate statement instead.".to_string()
            } else if both_int {
                "compare the two `Int` values, as in `0 < 1`, to produce the `Bool` operands instead.".to_string()
            } else {
                "make both operands `Bool`; a comparison such as `0 < 1` produces a `Bool` from an `Int`."
                    .to_string()
            }
        }
        BinOp::Eq | BinOp::Ne => {
            if unit_operand && (lhs == HType::Int || lhs == HType::Bool) {
                format!(
                    "replace the `()` operand with {}, or call the function as a separate statement instead.",
                    operand_article(lhs)
                )
            } else if unit_operand && (rhs == HType::Int || rhs == HType::Bool) {
                format!(
                    "replace the `()` operand with {}, or call the function as a separate statement instead.",
                    operand_article(rhs)
                )
            } else if both_unit {
                "replace both `()` operands with expressions of the same type, either `Int` or `Bool`, or call the functions as separate statements instead.".to_string()
            } else if unit_operand {
                "replace the `()` operand with an `Int` or `Bool` expression, or call the function as a separate statement instead.".to_string()
            } else if mixed {
                "make both operands the same type, either `Int` or `Bool`; no operator in M1 accepts an `Int` and a `Bool` together.".to_string()
            } else {
                "change both operands to the same type, either `Int` or `Bool`.".to_string()
            }
        }
    };
    // The operand edit alone can still leave a wrong result type for the
    // surrounding position: a comparison in a unit tail produces `Bool`, and
    // a condition needs a complete condition after moving a call to a
    // statement (recheck22 P2-03). The statement alternative is completed
    // first so it fills the hole it leaves and carries the final step
    // (recheck25 P2-04).
    let operand_type = statement_operand_type(op, lhs, rhs);
    let (mut help, handled_step) = rewrite_statement_alternative(
        &help,
        context,
        result,
        lhs == HType::Unit && lhs_wrapped,
        rhs == HType::Unit && rhs_wrapped,
        operand_type,
    );
    if !handled_step {
        if let Some((needed, kind)) = outer_value_need(context)
            && needed != result
        {
            let (source, produces) = binary_source(op);
            let step = outer_need_step(kind, needed, result, source, produces);
            let step = step
                .strip_prefix("and ")
                .unwrap_or(&step)
                .trim_end_matches('.')
                .to_string();
            let base = help.trim_end_matches('.');
            let base = base.strip_suffix(" instead").unwrap_or(base);
            help = join_step(&format!("{base}, then"), &step);
        }
    }
    Diagnostic::new(
        codes::E1104,
        location,
        format!(
            "operator `{symbol}` cannot be applied to `{}` and `{}`",
            lhs.name(),
            rhs.name()
        ),
        reason,
        help,
    )
}

/// The type-mismatch diagnostic for an operator whose own result type cannot
/// satisfy a non-unit function tail: the operands may be valid, but the whole
/// expression still produces the wrong type, so the help names the value the
/// function needs (review-9a99154 3).
fn mismatch_in_operator_position(
    location: Location,
    expected: HType,
    found: HType,
    op: BinOp,
    context: Context,
) -> Diagnostic {
    let (_, produces) = binary_source(op);
    // The position decides how the fix is described: a function tail wants
    // the tail replaced, a `return` operand wants a returned value, and any
    // other position wants an expression of the needed type.
    let help = match context {
        Context::Tail(_) => format!(
            "give the function a tail value of type `{}` or an explicit `return`, because {produces}.",
            expected.name()
        ),
        Context::Return(_) => format!(
            "return a value of type `{}`, because {produces}.",
            expected.name()
        ),
        _ => format!(
            "write {} here, or change the expected type to `{}`, because {produces}.",
            operand_article(expected),
            found.name()
        ),
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 at a function's tail. Changing the declared return type is only a
/// local edit when no `return` statement already returns a value of the old
/// type; otherwise that edit must also change every return (recheck25
/// P2-05).
fn type_mismatch_in_tail(
    location: Location,
    expected: HType,
    found: HType,
    has_value_returns: bool,
    recursive: bool,
) -> Diagnostic {
    let help = if recursive {
        format!(
            "change the expression to produce `{}`; changing the return type would invalidate the recursive call in this function.",
            expected.name()
        )
    } else if has_value_returns {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}` and change every `return` statement to return a `{}` value.",
            expected.name(),
            found.name(),
            found.name()
        )
    } else {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        )
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 at the operand of `return`. Changing the declared return type must
/// also update any reachable tail or other value returns, so the help names
/// those edits when they exist (recheck25 P2-05).
fn type_mismatch_in_return(
    location: Location,
    expected: HType,
    found: HType,
    body: &ast::Block,
    recursive: bool,
) -> Diagnostic {
    let has_tail = body.tail.is_some() && block_completes(body);
    // The current `return` is itself a value return; only another one or a
    // reachable tail needs a second edit when the return type changes.
    let has_other_returns = count_value_returns(body) > 1;
    let help = if recursive {
        format!(
            "change the expression to produce `{}`; changing the return type would invalidate the recursive call in this function.",
            expected.name()
        )
    } else if has_tail || has_other_returns {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}` and update every other `return` and the function's tail to match.",
            expected.name(),
            found.name()
        )
    } else {
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        )
    };
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    )
}

/// E1101 for a value tail in a unit function that already contains a bare
/// `return;`: declaring a return type would break that return, so only the
/// local edit is offered (recheck26 P2-04).
fn type_mismatch_in_unit_tail_with_bare_return(location: Location, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!("type mismatch: expected `()`, found `{}`", found.name()),
        format!(
            "a value of type `{}` cannot be used where `()` is required; Reef has no implicit conversions.",
            found.name()
        ),
        "change the expression to produce `()`, or print the value in a statement; the function's bare `return;` keeps the unit return type."
            .to_string(),
    )
}

/// How the binding named `name` is used where the checker can prove it:
/// positions that force a type on a read or on an assigned value. A read
/// fixes the binding's type; an assignment's value can be changed with it
/// (recheck28 P2-05).
#[derive(Clone, Copy, Default)]
struct NameUses {
    bool_read: bool,
    int_read: bool,
    bool_write: bool,
    int_write: bool,
}

/// Collects how the binding named `name` introduced by the initializer
/// `binding_init` is used, starting at the block that declares it and
/// following lexical scopes so a later or inner shadowing `let` is not
/// counted (recheck27 P3-01, recheck28 P2-05).
fn name_use_in(
    block: &ast::Block,
    name: &str,
    binding_init: &ast::Expr,
    return_type: HType,
    tail_is_return: bool,
    scope: &[(String, Option<HType>)],
    functions: &HashMap<String, usize>,
    program: &ast::Program,
) -> NameUses {
    struct Walk<'a> {
        name: &'a str,
        uses: NameUses,
        return_type: HType,
        tail_position: Position,
        scope: Vec<(String, Option<HType>)>,
        /// Other visible bindings currently holding the tracked binding's
        /// value (`let y = x` or `y = x`), innermost last so a shadowing
        /// binding of an alias name stops the transfer.
        aliases: Vec<(String, Option<HType>)>,
        functions: &'a HashMap<String, usize>,
        program: &'a ast::Program,
    }

    impl Walk<'_> {
        /// Walks a block that declares the binding. `own_block` is true for
        /// the declaring block, where the binding's initializer sits; every
        /// preceding statement there runs before the binding exists, so the
        /// walk starts at the `let` itself.
        fn declaring_block(&mut self, block: &ast::Block, binding_init: &ast::Expr) {
            let mut active = false;
            let mut shadowed = false;
            for statement in &block.statements {
                if !active {
                    if let Stmt::Let {
                        name: bound, init, ..
                    } = statement
                        && bound == self.name
                        && std::ptr::eq(init, binding_init)
                    {
                        active = true;
                        // The new binding hides any outer binding of the
                        // same name. Its own type is what this walk is
                        // inferring, so the tracked name is masked until a
                        // use fixes it; a self-comparison `x == x` then
                        // imposes no requirement and an outer parameter's
                        // type does not leak into it (reopened review29
                        // task 9).
                        self.scope.push((bound.clone(), None));
                    }
                    continue;
                }
                if shadowed {
                    continue;
                }
                if matches!(statement, Stmt::Let { name: bound, .. } if bound == self.name) {
                    // The shadowing initializer is checked in the scope before
                    // the new binding, so it still reads this one (REQ-023).
                    self.statement(statement);
                    shadowed = true;
                    continue;
                }
                self.statement(statement);
            }
            if active
                && !shadowed
                && let Some(tail) = &block.tail
            {
                // A function body's tail is the returned value; a nested
                // block's tail is discarded.
                self.expr(tail, self.tail_position);
            }
        }

        fn block(&mut self, block: &ast::Block) {
            let saved = self.scope.len();
            let saved_aliases = self.aliases.len();
            let mut shadowed = false;
            for statement in &block.statements {
                if shadowed {
                    continue;
                }
                if matches!(statement, Stmt::Let { name: bound, .. } if bound == self.name) {
                    self.statement(statement);
                    shadowed = true;
                    continue;
                }
                self.statement(statement);
            }
            if !shadowed && let Some(tail) = &block.tail {
                self.expr(tail, Position::Free);
            }
            self.scope.truncate(saved);
            self.aliases.truncate(saved_aliases);
        }

        /// Whether `expr` reads the tracked binding or one of its current
        /// aliases, so a binding initialized or assigned from it holds the
        /// same value.
        fn reads_tracked(&self, expr: &ast::Expr) -> bool {
            match &expr.kind {
                ExprKind::Paren(inner) => self.reads_tracked(inner),
                ExprKind::Var { name, .. } => {
                    name == self.name || self.aliases.iter().rev().any(|(alias, _)| alias == name)
                }
                _ => false,
            }
        }

        fn statement(&mut self, statement: &Stmt) {
            match statement {
                Stmt::Let {
                    name: bound,
                    init,
                    ty,
                    ..
                } => {
                    let position = match ty {
                        Some(Type::Int) => Position::Int,
                        Some(Type::Bool) => Position::Bool,
                        None => Position::Free,
                    };
                    self.expr(init, position);
                    let binding = ty.map(ast_type).or_else(|| {
                        syntactic_type(init, &self.scope, self.functions, self.program)
                    });
                    self.scope.push((bound.clone(), binding));
                    // A binding initialized from the tracked binding (or an
                    // alias) reads the same value, so uses of the alias
                    // count for the tracked binding too (`let x = main();
                    // let y = x; y == true`), until a type fixes the alias
                    // or a later binding shadows the name (reopened review29
                    // P2-05).
                    if self.reads_tracked(init) {
                        self.aliases.retain(|(alias, _)| alias != bound);
                        self.aliases.push((bound.clone(), ty.map(ast_type)));
                    } else {
                        self.aliases.retain(|(alias, _)| alias != bound);
                    }
                }
                Stmt::Assign { name, value, .. } => {
                    if name == self.name {
                        // The assigned value must have the binding's type, so
                        // the value's own type fixes the binding's type when
                        // it is known (recheck28 P2-05).
                        match syntactic_type(value, &self.scope, self.functions, self.program) {
                            Some(HType::Int) => self.uses.int_write = true,
                            Some(HType::Bool) => self.uses.bool_write = true,
                            _ => {}
                        }
                        self.expr(value, Position::Free);
                    } else {
                        // Assigning to another binding requires the value to
                        // fit that target's type, so `b = x` reads `x` in
                        // `b`'s type even while `x` is being inferred
                        // (reopened review29 P2-05).
                        let target = assignment_target_type(&self.scope, name);
                        self.expr(value, position_for(target));
                        // Assigning a tracked value to another binding makes
                        // that binding an alias; any other assigned value
                        // stops it being one.
                        let from_tracked = self.reads_tracked(value);
                        self.aliases.retain(|(alias, _)| alias != name);
                        if from_tracked {
                            self.aliases.push((name.clone(), target));
                        }
                    }
                }
                Stmt::Expr { expr } => self.expr(expr, Position::Free),
                Stmt::Block(body) => self.block(body),
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    for (cond, body) in branches {
                        self.expr(cond, Position::Condition);
                        self.block(body);
                    }
                    if let Some(body) = else_block {
                        self.block(body);
                    }
                }
                Stmt::While { cond, body } => {
                    self.expr(cond, Position::Condition);
                    self.block(body);
                }
                Stmt::Loop { body } => self.block(body),
                Stmt::Return {
                    value: Some(value), ..
                } => self.expr(value, Position::Return),
                _ => {}
            }
        }

        fn expr(&mut self, expr: &ast::Expr, position: Position) {
            match &expr.kind {
                ExprKind::Var { name, .. }
                    if name == self.name || self.aliases.iter().any(|(alias, _)| alias == name) =>
                {
                    match position {
                        Position::Bool | Position::Condition => self.uses.bool_read = true,
                        Position::Int => self.uses.int_read = true,
                        Position::Return => match self.return_type {
                            HType::Bool => self.uses.bool_read = true,
                            HType::Int => self.uses.int_read = true,
                            HType::Unit => {}
                        },
                        Position::Free => {}
                    }
                }
                ExprKind::Paren(inner) => self.expr(inner, position),
                ExprKind::Unary { op, operand, .. } => {
                    // The operand requirement comes from the shared `HType`
                    // rule, so the walk carries no private operator table.
                    self.expr(operand, position_for(Some(HType::unary_result(*op))));
                }
                ExprKind::Binary { op, lhs, rhs, .. } => {
                    if matches!(op, BinOp::Eq | BinOp::Ne) {
                        // A comparison operand takes the sibling's type when
                        // it is known from syntax and the visible scope, so
                        // `x == b` with a `Bool` parameter reads `x` as Bool
                        // (recheck28 P2-05, reopened).
                        let rhs_type =
                            syntactic_type(rhs, &self.scope, self.functions, self.program);
                        let lhs_type =
                            syntactic_type(lhs, &self.scope, self.functions, self.program);
                        self.expr(lhs, position_for(rhs_type));
                        self.expr(rhs, position_for(lhs_type));
                    } else {
                        let operand = position_for(Some(HType::binary_operand(*op)));
                        self.expr(lhs, operand);
                        self.expr(rhs, operand);
                    }
                }
                ExprKind::Call {
                    name: callee, args, ..
                } => {
                    let params: Option<Vec<HType>> =
                        self.functions.get(callee.as_str()).map(|&index| {
                            self.program.functions[index]
                                .params
                                .iter()
                                .map(|p| match p.ty {
                                    Type::Int => HType::Int,
                                    Type::Bool => HType::Bool,
                                })
                                .collect()
                        });
                    for (i, arg) in args.iter().enumerate() {
                        let pos = params.as_ref().and_then(|v| v.get(i).copied()).map_or(
                            Position::Free,
                            |ty| match ty {
                                HType::Int => Position::Int,
                                HType::Bool => Position::Bool,
                                HType::Unit => Position::Free,
                            },
                        );
                        self.expr(arg, pos);
                    }
                }
                ExprKind::Print { args, .. } => {
                    for arg in args {
                        self.expr(arg, Position::Free);
                    }
                }
                _ => {}
            }
        }
    }

    #[derive(Clone, Copy)]
    enum Position {
        Bool,
        Int,
        Condition,
        Return,
        Free,
    }

    /// The position a value of `ty` forces on an operand: `Int` or `Bool`
    /// when known, and no requirement otherwise.
    fn position_for(ty: Option<HType>) -> Position {
        match ty {
            Some(HType::Int) => Position::Int,
            Some(HType::Bool) => Position::Bool,
            _ => Position::Free,
        }
    }

    let mut walk = Walk {
        name,
        uses: NameUses::default(),
        return_type,
        tail_position: Position::Free,
        scope: scope.to_vec(),
        aliases: Vec::new(),
        functions,
        program,
    };
    // Find the declaring block: the outermost block that directly contains
    // the `let` with this initializer (recheck28 P2-05).
    fn find_declaring<'a>(
        block: &'a ast::Block,
        name: &str,
        binding_init: &ast::Expr,
    ) -> Option<&'a ast::Block> {
        for statement in &block.statements {
            match statement {
                Stmt::Let {
                    name: bound, init, ..
                } if bound == name && std::ptr::eq(init, binding_init) => {
                    return Some(block);
                }
                Stmt::Block(body) => {
                    if let Some(found) = find_declaring(body, name, binding_init) {
                        return Some(found);
                    }
                }
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    for (_, body) in branches {
                        if let Some(found) = find_declaring(body, name, binding_init) {
                            return Some(found);
                        }
                    }
                    if let Some(body) = else_block
                        && let Some(found) = find_declaring(body, name, binding_init)
                    {
                        return Some(found);
                    }
                }
                Stmt::While { body, .. } | Stmt::Loop { body } => {
                    if let Some(found) = find_declaring(body, name, binding_init) {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
        None
    }
    if let Some(declaring) = find_declaring(block, name, binding_init) {
        if std::ptr::eq(declaring, block) && tail_is_return {
            walk.tail_position = Position::Return;
        }
        walk.declaring_block(declaring, binding_init);
    }
    walk.uses
}

/// Whether the block contains a bare `return;` statement.
fn block_has_bare_return(block: &ast::Block) -> bool {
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

fn type_mismatch(location: Location, expected: HType, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        format!(
            "change the expression to produce `{}`, or change the expected type to `{}`.",
            expected.name(),
            found.name()
        ),
    )
}

/// The type-mismatch diagnostic for `return expr;` in a function that
/// returns unit. No expression of type `()` can be a return operand
/// (`return g();` is E1105), so suggesting "produce ()" would lead to
/// another error; the help says to drop the value or declare a return type.
fn type_mismatch_in_unit_return(location: Location, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!("type mismatch: expected `()`, found `{}`", found.name()),
        format!(
            "a value of type `{}` cannot be used where `()` is required; Reef has no implicit conversions.",
            found.name()
        ),
        format!(
            "write `return;` without a value, or declare the function with `-> {}` and give every completing path a value of that type.",
            found.name()
        ),
    )
}

/// The type-mismatch diagnostic for a value in `return expr;` in `main`:
/// `main` has no return type to change, so the ordinary help would lead to
/// E1006. It says to remove the value or print it instead.
fn type_mismatch_in_main_return(location: Location, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!("type mismatch: expected `()`, found `{}`", found.name()),
        format!(
            "a value of type `{}` cannot be used where `()` is required; Reef has no implicit conversions.",
            found.name()
        ),
        "remove the value from `return`, or print it with `print(...)` instead.",
    )
}

/// The type-mismatch diagnostic for a `main` tail: `main` cannot declare a
/// return type, so the ordinary "change the expected type" help would lead
/// to E1006. It says to remove the value or print it instead.
fn type_mismatch_in_main(location: Location, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1101,
        location,
        format!("type mismatch: expected `()`, found `{}`", found.name()),
        format!(
            "a value of type `{}` cannot be used where `()` is required; Reef has no implicit conversions.",
            found.name()
        ),
        "remove the value from the end of `main`, or print it with `print(...)`.",
    )
}

/// E1105 for a unit-valued expression written as the operand of `return`
/// in a function that returns unit (or in `main`). No expression of type
/// `()` can be a return operand, so "call a function that returns a value"
/// would lead to E1101 or E1107; the help names the statement form, `return;`,
/// and the option of declaring a return type instead.
fn unit_in_unit_return(location: Location, parenthesised: bool) -> Diagnostic {
    let help = if parenthesised {
        "write `return;` without a value, or remove the parentheses around the call and run it as a statement before returning."
    } else {
        "write `return;` without a value, or call the function as a statement before returning."
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot be used as the operand of `return`.",
        help,
    )
}

fn unit_where_value_in(location: Location, context: Context) -> Diagnostic {
    match context {
        Context::Tail(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        ),
        Context::ExpectedInit(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        ),
        Context::Expected(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "call the function as a statement first, then supply an expression of type `{}` here.",
                expected.name()
            ),
        ),
        Context::Operand(wanted) => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                wanted.name()
            ),
            format!(
                "call the function as a separate statement first, then use {} here.",
                operand_article(wanted)
            ),
        ),
        Context::OperandSame(Some(ty), wrapped) if ty != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                ty.name()
            ),
            if wrapped {
                format!(
                    "remove the parentheses around the call, call it as a separate statement first, then use {} here.",
                    operand_article(ty)
                )
            } else {
                format!(
                    "call the function as a separate statement first, then use {} here.",
                    operand_article(ty)
                )
            },
        ),
        Context::OperandSame(Some(HType::Unit), wrapped) => {
            let unwrap = if wrapped {
                "remove the parentheses around the call, "
            } else {
                ""
            };
            Diagnostic::new(
                codes::E1105,
                location,
                "expression produces no value",
                "the expression has type `()`, so it cannot be used where a value is required.",
                format!(
                    "{unwrap}call both operands as statements first and compare two values of the same type, because neither `()` operand can be compared."
                ),
            )
        }
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result,
            own,
            needed,
            kind,
            source,
            produces,
        } => {
            let step = outer_need_step(kind, needed, result, source, produces);
            let reason = match wanted {
                Some(ty) => format!(
                    "the expression has type `()`, so it cannot be used where `{}` is required.",
                    ty.name()
                ),
                None => {
                    "the expression has type `()`, so it cannot be used where a value is required."
                        .to_string()
                }
            };
            let help = match (wanted, peer) {
                (Some(ty), Some(HType::Unit)) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "call the function as a separate statement first, then use {} as the operand, {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                            operand_article(ty),
                            operand_article(ty)
                        ),
                        &step,
                    )
                }
                (Some(ty), Some(other)) if other != HType::Unit && other != ty => join_step(
                    &format!(
                        "call the function as a separate statement first, then use {} as the operand and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                        operand_article(ty),
                        other.name(),
                        operand_article(ty)
                    ),
                    &step,
                ),
                (None, Some(other)) if other != HType::Unit && other != own => join_step(
                    &format!(
                        "call the function as a separate statement first, then use {} here and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                        operand_article(own),
                        other.name(),
                        operand_article(own)
                    ),
                    &step,
                ),
                (Some(ty), _) => join_step(
                    &format!(
                        "call the function as a separate statement first, then use {} here",
                        operand_article(ty)
                    ),
                    &step,
                ),
                (None, Some(HType::Unit)) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "call the function as a separate statement first, {unwrap}call the `()` operand as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                        ),
                        &step,
                    )
                }
                (None, Some(ty)) => join_step(
                    &format!(
                        "call the function as a separate statement first, then use {} here",
                        operand_article(ty)
                    ),
                    &step,
                ),
                (None, None) => join_step(
                    &format!(
                        "call the function as a separate statement first, then use a value here"
                    ),
                    &step,
                ),
            };
            Diagnostic::new(
                codes::E1105,
                location,
                "expression produces no value",
                reason,
                help,
            )
        }
        _ => unit_where_value(location),
    }
}

/// Returns "an `Int` expression" or "a `Bool` expression" for an operand
/// help phrase.
fn operand_article(ty: HType) -> String {
    match ty {
        HType::Int => "an `Int` expression".to_string(),
        HType::Bool => "a `Bool` expression".to_string(),
        HType::Unit => "a value".to_string(),
    }
}

/// Returns "a `Bool`" or "an `Int`" for a type placeholder followed by a noun.
///
/// The article depends on the type name, not on the noun after it: every
/// type name in M1 starts with a vowel or a consonant that fixes the
/// article, so a template that hard-codes "a `{}`" reads "a `Int`" or
/// "an `Bool`" (recheck20).
fn type_article(ty: HType) -> String {
    match ty {
        HType::Int => "an `Int`".to_string(),
        HType::Bool => "a `Bool`".to_string(),
        HType::Unit => "a `()`".to_string(),
    }
}

fn print_where_value_in(location: Location, context: Context, parenthesised: bool) -> Diagnostic {
    // Moving `(print(1));` verbatim to statement position would be E0202, so
    // a parenthesised `print` is told to drop the parentheses first
    // (recheck12 A4).
    let statement = if parenthesised {
        "remove the parentheses around the `print` and run it as a statement"
    } else {
        "keep the `print(...);` as a statement"
    };
    match context {
        Context::ExpectedInit(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "{statement}, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        ),
        Context::Tail(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "{statement}, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        ),
        Context::Expected(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "{statement}, then supply a value of type `{}` here.",
                expected.name()
            ),
        ),
        Context::Return(needed) if needed != HType::Unit => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                needed.name()
            ),
            format!(
                "{statement}, then return a value of type `{}`.",
                needed.name()
            ),
        ),
        Context::Return(_) => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be used as the operand of `return`.",
            format!("{statement}, then write `return;` without a value."),
        ),
        Context::Condition => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be a condition.",
            if parenthesised {
                "remove the parentheses around the `print` and move it to a statement first, then give the condition a `Bool` expression such as `true`."
                    .to_string()
            } else {
                "move the `print(...);` to a statement first, then give the condition a `Bool` expression such as `true`."
                    .to_string()
            },
        ),
        // An operand of an operator: the operand type is known for `-`, `!`,
        // arithmetic, ordering and `&&`/`||`, and for the first side of
        // `==`/`!=` when the other side's type is known. Name that type (or
        // say which comparable type) and the comparison step for `==`/`!=`
        // (recheck12 A4).
        Context::Operand(wanted) => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                wanted.name()
            ),
            format!(
                "{statement}, then use {} as the operand.",
                operand_article(wanted)
            ),
        ),
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            format!(
                "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                ty.name()
            ),
            format!(
                "{statement}, then use {} as the operand.",
                operand_article(ty)
            ),
        ),
        Context::OperandSame(Some(HType::Unit), wrapped) => {
            let unwrap = if wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            Diagnostic::new(
                codes::E1111,
                location,
                "`print` cannot be used where a value is required",
                "`print` writes a line and produces no value, so it cannot be an operand.",
                format!(
                    "{statement}, {unwrap}call the unit function as a statement too, and compare two values of the same type, either `Int` or `Bool`."
                ),
            )
        }
        Context::OperandSame(None, _) => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be an operand.",
            format!(
                "{statement}, then compare two values of the same type, either `Int` or `Bool`."
            ),
        ),
        // The operand of an operator whose own result cannot satisfy the
        // surrounding position: name the operand's type, the statement step,
        // and how to make the position valid (recheck12 A4).
        Context::OperandCut {
            wanted,
            peer,
            peer_wrapped,
            result,
            own,
            needed,
            kind,
            source,
            produces,
        } => {
            let step = outer_need_step(kind, needed, result, source, produces);
            let reason = match wanted {
                Some(ty) => format!(
                    "`print` writes a line and produces no value, so it cannot be used where `{}` is required.",
                    ty.name()
                ),
                None => "`print` writes a line and produces no value, so it cannot be an operand."
                    .to_string(),
            };
            // A comparison with a unit sibling must move both calls to
            // statements and compare two values; with a known value sibling
            // only this operand is replaced (recheck25 P2-02).
            let help = match (wanted, peer) {
                (Some(ty), Some(HType::Unit)) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "{statement}, then use {} as the operand, {unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                            operand_article(ty),
                            operand_article(ty)
                        ),
                        &step,
                    )
                }
                (Some(ty), Some(other)) if other != HType::Unit && other != ty => join_step(
                    &format!(
                        "{statement}, then use {} as the operand and change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                        operand_article(ty),
                        other.name(),
                        operand_article(ty)
                    ),
                    &step,
                ),
                (Some(ty), _) => join_step(
                    &format!(
                        "{statement}, then use {} as the operand instead",
                        operand_article(ty)
                    ),
                    &step,
                ),
                (None, Some(HType::Unit)) => {
                    let unwrap = if peer_wrapped {
                        "remove the parentheses around the `()` operand, "
                    } else {
                        ""
                    };
                    join_step(
                        &format!(
                            "{statement}, {unwrap}call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                        ),
                        &step,
                    )
                }
                // The repaired side's own type decides the sibling's type,
                // not the comparison's `Bool` result (recheck28 P2-02).
                (None, Some(ty)) => {
                    let replacement = if own == HType::Unit { ty } else { own };
                    join_step(
                        &format!(
                            "{statement}, then use {} as the operand instead",
                            operand_article(replacement)
                        ),
                        &step,
                    )
                }
                (None, None) => join_step(
                    &format!(
                        "{statement}, then use a comparable expression as the operand instead"
                    ),
                    &step,
                ),
            };
            Diagnostic::new(
                codes::E1111,
                location,
                "`print` cannot be used where a value is required",
                reason,
                help,
            )
        }
        Context::Init => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot initialize a variable.",
            if parenthesised {
                "remove the parentheses around the `print`, run it as a statement first, then initialize the variable with a value such as `0`."
                    .to_string()
            } else {
                "run the `print(...);` as a statement first, then initialize the variable with a value such as `0`."
                    .to_string()
            },
        ),
        _ if parenthesised => Diagnostic::new(
            codes::E1111,
            location,
            "`print` cannot be used where a value is required",
            "`print` writes a line and produces no value, so it cannot be used where a value is required.",
            "remove the parentheses around the `print` and run it as a statement, then supply a value such as `0` or `false` here.",
        ),
        _ => print_where_value(location),
    }
}

/// E1105 for a unit-valued unannotated `let` initializer. A parenthesised
/// expression moved to a statement as `(g());` would be E0202, so the help
/// says to drop the parentheses first (recheck6 A3). An annotated `let`
/// goes through `unit_where_value_parenthesised` with `Expected`, which
/// keeps the expected type in the help (recheck11 A5).
fn unit_where_value_for_init(location: Location, init: &ast::Expr) -> Diagnostic {
    // Moving the call to a statement drops the initializer, so the help names
    // the value that keeps the binding instead of only saying to use the
    // expression as a statement (recheck23 P2-05).
    if is_parenthesised(init) {
        return Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            "the expression has type `()`, so it cannot initialize a variable.",
            "remove the parentheses around the call, call it as a statement first, then initialize the variable with a value such as `0`.",
        );
    }
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot initialize a variable.",
        "call the function as a statement first, then initialize the variable with a value such as `0`.",
    )
}

/// E1105 for a unit-valued expression that is wrapped in parentheses where a
/// value is required. Moving `(g());` verbatim to statement position would
/// be E0202, because an expression statement must be an unwrapped call
/// (REQ-014); the help says to drop the parentheses first and still supply
/// the value the position needs (recheck8 A4, review-9a99154 3).
fn unit_where_value_parenthesised(
    location: Location,
    context: Context,
    wrapped: &ast::Expr,
) -> Diagnostic {
    if !is_parenthesised(wrapped) {
        return unit_where_value_in(location, context);
    }
    match context {
        Context::ExpectedInit(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
        ),
        Context::Expected(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then supply a value of type `{}` here.",
                expected.name()
            ),
        ),
        Context::Value | Context::Discarded => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            "the expression has type `()`, so it cannot be used where a value is required.",
            "remove the parentheses around the call, run it as a statement first, then supply a value such as `0` or `false` here.",
        ),
        Context::Tail(expected) if expected != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be the tail of a function that returns `{}`.",
                expected.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
        ),
        Context::Return(needed) if needed != HType::Unit => Diagnostic::new(
            codes::E1105,
            location,
            "expression produces no value",
            format!(
                "the expression has type `()`, so it cannot be used where `{}` is required.",
                needed.name()
            ),
            format!(
                "remove the parentheses around the call, run it as a statement first, then return a value of type `{}`.",
                needed.name()
            ),
        ),
        _ => unit_where_value_in(location, context),
    }
}

/// E1105 for a unit value in the operand of `return` in a function that
/// returns a value: the operand will not come back, so the help names the
/// value to return and, for a parenthesised call, the statement step first
/// (review-9a99154 3).
fn unit_return_where_value(location: Location, needed: HType, parenthesised: bool) -> Diagnostic {
    let help = if parenthesised {
        format!(
            "remove the parentheses around the call, run it as a statement first, then return a value of type `{}`.",
            needed.name()
        )
    } else {
        format!(
            "call the function as a statement first, then return a value of type `{}`.",
            needed.name()
        )
    };
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        format!(
            "the expression has type `()`, so it cannot be used where `{}` is required.",
            needed.name()
        ),
        help,
    )
}

/// Returns whether `expr` is wrapped in at least one pair of parentheses.
fn is_parenthesised(expr: &ast::Expr) -> bool {
    matches!(expr.kind, ExprKind::Paren(_))
}

fn unit_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1105,
        location,
        "expression produces no value",
        "the expression has type `()`, so it cannot be used where a value is required.",
        "call a function that returns a value here, or use this expression as a statement instead.",
    )
}

fn print_where_value(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E1111,
        location,
        "`print` cannot be used where a value is required",
        "`print` writes a line and produces no value, so it may appear only as a statement or as the tail of a unit block.",
        "move the `print` to statement position, or remove it from this expression.",
    )
}

fn string_outside_print(location: Location, context: Context) -> Diagnostic {
    let reason = "a string literal is not a value in Reef and may appear only directly as an argument of `print`.";
    let unit_return = context == Context::Return(HType::Unit);
    let print_text =
        "a string is not a value; print the text with `print(\"...\");` as a statement,";
    let help = if unit_return {
        "a unit function returns with `return;`; print the text in a statement `print(\"...\");` before returning."
            .to_string()
    } else {
        match context {
            Context::Expected(HType::Unit) => {
                "remove the string from the end of the block, or print it with `print(\"...\");` as a statement."
                    .to_string()
            }
            Context::Tail(expected) => format!(
                "a string is not a value; print the text with `print(\"...\");` as a statement, then give the function a tail value of type `{}` or an explicit `return`.",
                expected.name()
            ),
            Context::Condition => {
                "a string is not a value; print the text in a separate statement first, then write a `Bool` condition such as `0 < 1`."
                    .to_string()
            }
            Context::Init => {
                "a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`."
                    .to_string()
            }
            Context::ExpectedInit(expected) => format!(
                "{print_text} then initialize the variable with a value of type `{}` such as `{}`.",
                expected.name(),
                sample_value(expected)
            ),
            Context::Operand(wanted) => format!(
                "a string is not a value; use {} operand, or print the text with `print(...);` as a statement first, then use {} operand.",
                type_article(wanted),
                type_article(wanted)
            ),
            Context::OperandSame(Some(HType::Unit), wrapped) => {
                if wrapped {
                    "a string is not a value; print the text with `print(\"...\");` as a statement, remove the parentheses around the `()` operand, call the unit function as a statement, and compare two values of the same type, either `Int` or `Bool`.".to_string()
                } else {
                    "a string is not a value; print the text with `print(\"...\");` as a statement, call the unit function as a statement, and compare two values of the same type, either `Int` or `Bool`.".to_string()
                }
            }
            Context::OperandSame(Some(ty), _) => format!(
                "a string is not a value; use {} operand, or print the text with `print(...);` as a statement first and then use {} operand.",
                type_article(ty),
                type_article(ty)
            ),
            Context::OperandSame(None, _) => "a string is not a value; print the text with `print(\"...\");` as a statement, then compare two values of the same type, either `Int` or `Bool`.".to_string(),
            Context::Expected(expected) => format!(
                "{print_text} then supply a value of type `{}` here.",
                expected.name()
            ),
            Context::Return(needed) if needed != HType::Unit => format!(
                "{print_text} then return a value of type `{}`.",
                needed.name()
            ),
            Context::OperandCut {
                wanted,
                peer,
                peer_wrapped,
                result,
                own: _,
                needed,
                kind,
                source,
                produces,
            } => {
                // The operand's type alone cannot fix the surrounding
                // position: the operator produces `result` while the
                // position needs `needed`, so the help names both edits.
                // A unit or value peer still needs its own replacement
                // (recheck22 P2-02), and a grouped peer is unwrapped before
                // it moves to a statement (recheck23 P3-01).
                let step = outer_need_step(kind, needed, result, source, produces);
                match (wanted, peer) {
                    (Some(ty), Some(peer_ty)) if peer_ty != HType::Unit && peer_ty != ty => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} here and change the other {} operand to {} so both operands of `==` or `!=` have the same type",
                        operand_article(ty),
                        peer_ty.name(),
                        ty.name()
                    ), &step),
                    (None, Some(HType::Unit)) if peer_wrapped => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, remove the parentheses around the `()` operand, call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                    ), &step),
                    (None, Some(HType::Unit)) => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, call the unit function as a statement too, then compare two values of the same type, either `Int` or `Bool`"
                    ), &step),
                    (None, Some(ty)) => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} instead and compare the two values",
                        operand_article(ty)
                    ), &step),
                    (Some(ty), _) => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, then use {} here",
                        operand_article(ty)
                    ), &step),
                    (None, None) => join_step(&format!(
                        "a string is not a value; print the text with `print(\"...\");` as a statement, then use an `Int` or `Bool` value here and compare the two values"
                    ), &step),
                }
            }
            _ => {
                "move the string into a `print` argument, or use an `Int` or `Bool` value here."
                    .to_string()
            }
        }
    };
    Diagnostic::new(
        codes::E1109,
        location,
        "string literal used outside a `print` argument",
        reason,
        help,
    )
}

fn non_bool_condition(location: Location, keyword: &str, found: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1102,
        location,
        format!(
            "`{keyword}` condition must have type `Bool`, found `{}`",
            found.name()
        ),
        "a condition decides whether a block runs, so it must be a `Bool`.",
        "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    )
}

fn assign_to_immutable(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1106,
        *location,
        format!("cannot assign to immutable variable `{name}`"),
        "the binding was declared without `mut`, and parameters are always immutable.",
        format!("declare the binding as `let mut {name} = ...;` if it must change."),
    )
}

fn bare_return_in_value_function(
    location: &Location,
    name: &str,
    return_type: HType,
    body: &ast::Block,
) -> Diagnostic {
    // Removing the return type is a local edit only when no reachable tail,
    // other value return or recursive use would break in a unit function
    // (recheck25 P2-05, recheck26 P2-04).
    let tail_is_reachable = body.tail.is_some() && block_completes(body);
    let other_value_returns = block_has_value_return(body);
    let recursive = body_calls_own_name(body, name);
    let completes = block_completes(body);
    let help = if tail_is_reachable || other_value_returns {
        if completes && !tail_is_reachable {
            // Fixing this bare return alone leaves the body able to reach its
            // closing brace without a value, so the tail step is named too
            // (recheck28 P2-06).
            format!(
                "return a value of type `{}`, as in `return {};`, and add a tail value of type `{}` before the closing brace on the completing path.",
                return_type.name(),
                sample_value(return_type),
                return_type.name()
            )
        } else {
            format!(
                "return a value of type `{}`, as in `return {};`.",
                return_type.name(),
                sample_value(return_type)
            )
        }
    } else if recursive && block_completes(body) {
        format!(
            "return a value of type `{}`, as in `return {};`, add a tail value of type `{}` before the closing brace on the completing path, and keep the return type because the recursive call in this function needs it.",
            return_type.name(),
            sample_value(return_type),
            return_type.name()
        )
    } else if recursive {
        format!(
            "return a value of type `{}`, as in `return {};`; the recursive call in this function needs that result type.",
            return_type.name(),
            sample_value(return_type)
        )
    } else if block_completes(body) {
        format!(
            "return a value on every completing path, or remove the return type so the function returns nothing and write `return;` without a value."
        )
    } else {
        "return a value, as in `return value;`, or remove the return type so the function returns nothing and write `return;` without a value."
            .to_string()
    };
    Diagnostic::new(
        codes::E1107,
        *location,
        format!(
            "`return` without a value in a function returning `{}`",
            return_type.name()
        ),
        "a function that declares a return type must return a value of that type.",
        help,
    )
}

fn missing_value_at_name(location: &Location, name: &str, return_type: HType) -> Diagnostic {
    Diagnostic::new(
        codes::E1107,
        *location,
        format!("function `{name}` may complete without a value"),
        format!(
            "the body declares the return type `{}` but can reach its closing brace, where it produces no value.",
            return_type.name()
        ),
        format!(
            "add a tail expression of type `{}`, or make every path return a value.",
            return_type.name()
        ),
    )
}

fn loop_control_outside_loop(location: &Location, keyword: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1110,
        *location,
        format!("`{keyword}` outside a loop"),
        format!(
            "`{keyword}` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop."
        ),
        format!("remove the `{keyword}` statement, or move it inside a loop."),
    )
}
