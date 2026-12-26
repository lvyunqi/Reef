use std::collections::{HashMap, HashSet};

use crate::ast::{self, BinOp, ExprKind, Stmt, Type, UnOp};
use crate::diag::{Diagnostic, Location, codes};
use crate::hir::{self, HType};

mod main_signature;
use main_signature::{assignment_target_type, bad_main_signature, syntactic_type};

mod binding_use;
use binding_use::name_use_in;

mod operand_context;
mod operator_diagnostic;
use operand_context::{
    binary_source, comparison_operand_context, enclosing_operand_step, enclosing_position_step,
    operand_context, outer_value_need, required_type, unary_operand_context,
};
use operator_diagnostic::{
    bad_binary_operands, bad_unary_operand, lower_first, mismatch_in_operator_position,
    type_mismatch_in_return, type_mismatch_in_tail, type_mismatch_in_unit_tail_with_bare_return,
};
mod diagnostic;
use diagnostic::{
    assign_to_immutable, bare_return_in_value_function, is_parenthesised,
    loop_control_outside_loop, missing_value_at_name, non_bool_condition, operand_article,
    print_where_value, print_where_value_in, string_outside_print, type_article, type_mismatch,
    type_mismatch_in_main, type_mismatch_in_main_return, type_mismatch_in_unit_return,
    unit_in_unit_return, unit_return_where_value, unit_where_value_for_init,
    unit_where_value_parenthesised,
};

mod name_diagnostic;
use name_diagnostic::{
    function_as_assignment_target, function_return_type, function_used_as_value,
    undefined_assignment_target, undefined_variable, unknown_callee, variable_called_as_function,
    wrong_argument_count,
};

pub use crate::ast::MAX_FUNCTION_PARAMETERS;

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
/// undefined name inside an operator operand.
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
    /// operand type.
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
    /// a bare `return;` is required.
    Return(HType),
    /// An expression checked against an explicit expected type.
    Expected(HType),
    /// The initializer of an annotated `let` binding: the expression must
    /// produce the annotated type and a help that moves a call to a
    /// statement must still initialize the binding.
    ExpectedInit(HType),
    /// The tail expression of a function body that can complete normally,
    /// whose type is the function's declared return type (REQ-032). The
    /// help of a value-discarding mistake must keep a value of that type:
    /// moving a call or `print` to a statement leaves the function without
    /// its tail value (E1107), so the help names a statement plus a tail
    /// expression or explicit return of the declared type.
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
    /// position so the help can say how to satisfy it.
    OperandCut {
        wanted: Option<HType>,
        /// The other operand's type when this cut records an operand of
        /// `==` or `!=` and the sibling was already checked; `None` for
        /// other operators and for a sibling whose type is not yet known.
        peer: Option<HType>,
        /// Whether that sibling call sits directly inside parentheses, so a
        /// help that moves it to a statement also names the unwrapping.
        peer_wrapped: bool,
        /// The type the surrounding operator itself produces, which the
        /// position rejects.
        result: HType,
        /// The type the inner expression produces when its own operands are
        /// valid: the type a repaired operand or unit sibling must be
        /// replaced with, which is not the surrounding operator's result
        /// when the inner operator produces another type.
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
    /// with.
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
    /// for its returns and reachable tail.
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
    /// statement can also say to drop the parentheses.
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
                        // so their help names the binding's value.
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
            // empty condition behind. A parenthesised print in
            // a condition is rejected the same way, naming the parentheses.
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
        // the precedence.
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
                // parentheses.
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
    /// a statement also names the value that keeps the binding.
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
        // binding edit instead of making the help fail again.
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
    /// must keep the function's required value.
    fn expected_tail(
        &mut self,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<hir::Expr, Diagnostic> {
        // A unit-returning function (including `main`) keeps the ordinary
        // unit-tail rules: `print` may be the tail and a parenthesised group
        // is transparent. Only a non-unit return type needs the tail-aware
        // help that keeps the required value.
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
    /// sibling's type.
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
    /// its other operand repaired.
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
                    // rejected as a value.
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
                // told the position's need too.
                // When the operator sits inside an operand whose surrounding
                // position rejects an outer result, the operand carries that
                // outer mismatch through as well.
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
                        // chain cost exponential time.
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
                        // type" as if it could be matched.
                        let rhs_context =
                            comparison_operand_context(self.context, Some(lhs.ty), lhs_wrapped);
                        let rhs = self.value_in(rhs, rhs_context)?;
                        (lhs, rhs)
                    }
                    _ => {
                        // Every non-equality operator names one operand type,
                        // read from the shared `HType` rule so this check and
                        // the parser cannot disagree.
                        let wanted = HType::binary_operand(*op);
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
                // at the operator inside it.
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
/// expression.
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
/// removes.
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
/// type (REQ-033), so it does not make a return-type change invalid.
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
    // consumed values.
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
    // not a consumed result; only the function body's own tail is used.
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

/// Joins a leading clause and a trailing step clause into one sentence: an
/// empty step adds nothing, and a base ending in `, then` keeps its
/// connective, so no `, .` is left behind.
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

/// The second half of a help for a name inside an operator operand whose
/// result cannot satisfy the surrounding position: how to make the position
/// valid as well as the operand.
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
        // so no clause is appended instead of restating the same type.
        _ if needed == result => String::new(),
        _ => format!(
            "and make the expression produce `{}` instead of `{}`",
            needed.name(),
            result.name()
        ),
    }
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
