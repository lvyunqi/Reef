//! Binding-use analysis for the semantic checker.
//!
//! Walks a function body to record where a binding's value is read or
//! assigned in a position that forces a type, including positions inside
//! other functions through nested calls.

use super::scope::VisibleScope;
use super::*;

/// One binding-use walk: tracks the tracked name's aliases and shadows as
/// it walks statements and expressions in their positions.
struct Walk<'a> {
    name: &'a str,
    uses: NameUses,
    return_type: Option<HType>,
    tail_position: Position,
    scope: VisibleScope,
    /// Other visible bindings currently holding the tracked binding's
    /// value (`let y = x` or `y = x`), innermost last so a shadowing
    /// binding of an alias name stops the transfer.
    aliases: Vec<(String, Option<HType>)>,
    /// Whether a later binding of the tracked name hides it in the
    /// current block; the aliases created before it stay visible.
    shadowed: bool,
    lookup: UseLookup<'a>,
}

impl Walk<'_> {
    /// Walks a block that declares the binding. `own_block` is true for
    /// the declaring block, where the binding's initializer sits; every
    /// preceding statement there runs before the binding exists, so the
    /// walk starts at the `let` itself.
    fn declaring_block(&mut self, block: &ast::Block, binding_init: &ast::Expr) {
        let mut active = false;
        // A binding name the block declares later shadows the tracked
        // name: reads of it no longer refer to the tracked binding, but
        // aliases created earlier keep holding its value and stay
        // tracked. The shadowed names live on the scope stack so a
        // nested block restores the outer name when it ends.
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
                    // type does not leak into it.
                    self.scope.push(bound.clone(), None);
                }
                continue;
            }
            if let Stmt::Let { name: bound, .. } = statement
                && bound == self.name
            {
                // The shadowing initializer is checked in the scope before
                // the new binding, so it still reads this one (REQ-023).
                self.statement(statement);
                // The new binding hides the tracked name from later uses
                // without hiding the aliases that already hold its value.
                self.shadowed = true;
                continue;
            }
            self.statement(statement);
        }
        if active && let Some(tail) = &block.tail {
            // A function body's tail is the returned value; a nested
            // block's tail is discarded.
            self.expr(tail, self.tail_position);
        }
    }

    fn block(&mut self, block: &ast::Block) {
        self.block_positioned(block, Position::Free);
    }

    /// Walks a block whose tail value sits in `position`: a branch of a value
    /// `if` carries the position the `if` expression itself has.
    fn block_positioned(&mut self, block: &ast::Block, position: Position) {
        let saved = self.scope.len();
        // Alias updates in the block are scoped to it: a shadowing `let`
        // or assignment may remove an outer alias with `retain`, which
        // `truncate` alone could not undo. Keep the outer alias list and
        // restore it when the block ends.
        let saved_aliases = self.aliases.clone();
        let saved_shadowed = self.shadowed;
        for statement in &block.statements {
            if let Stmt::Let { name: bound, .. } = statement
                && bound == self.name
            {
                // The shadowing initializer still reads this binding; a
                // later `self` reference is hidden while aliases stay.
                self.statement(statement);
                self.shadowed = true;
                continue;
            }
            self.statement(statement);
        }
        if let Some(tail) = &block.tail {
            self.expr(tail, position);
        }
        self.scope.truncate(saved);
        self.aliases = saved_aliases;
        self.shadowed = saved_shadowed;
    }

    /// Whether the name refers to the tracked binding itself, as opposed
    /// to one of its aliases; a later binding of the same name hides it
    /// for the rest of the block.
    fn reads_name(&self, name: &str) -> bool {
        name == self.name && !self.shadowed
    }

    /// Whether `expr` reads the tracked binding or one of its current
    /// aliases, so a binding initialized or assigned from it holds the
    /// same value.
    fn reads_tracked(&self, expr: &ast::Expr) -> bool {
        match &expr.kind {
            ExprKind::Paren(inner) => self.reads_tracked(inner),
            ExprKind::Var { name, .. } => {
                self.reads_name(name) || self.aliases.iter().rev().any(|(alias, _)| alias == name)
            }
            ExprKind::Construct { fields, .. } => {
                fields.iter().any(|field| self.reads_tracked(&field.value))
            }
            ExprKind::Field { base, .. } => self.reads_tracked(base),
            _ => false,
        }
    }

    /// Whether `name` is the tracked binding itself or a current alias,
    /// for counting the use of a binding in a position.
    fn reads_value(&self, name: &str) -> bool {
        self.reads_name(name) || self.aliases.iter().any(|(alias, _)| alias == name)
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Let {
                name: bound,
                init,
                ty,
                ..
            } => self.let_statement(bound, init, ty.as_ref()),
            Stmt::Assign { name, value, .. } => self.assign_statement(name, value),
            Stmt::Expr { expr } | Stmt::Discard { expr, .. } => self.expr(expr, Position::Free),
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

    /// Walks a `let` statement: the initializer runs in the annotation's
    /// position, the binding enters the visible scope with its annotated or
    /// inferred type, and an alias initialized from the tracked binding (or
    /// one of its aliases) is recorded.
    fn let_statement(&mut self, bound: &str, init: &ast::Expr, ty: Option<&Type>) {
        let position = match ty {
            Some(Type::Int) => Position::Int,
            Some(Type::Bool) => Position::Bool,
            Some(Type::Record(..) | Type::Option(..) | Type::Result(..)) => Position::Free,
            None => Position::Free,
        };
        self.expr(init, position);
        let binding = ty
            .and_then(|ty| binding_type_hint(*ty, self.lookup.records, self.lookup.type_param))
            .or_else(|| {
                syntactic_type(
                    init,
                    &self.scope,
                    self.lookup.functions,
                    self.lookup.program,
                    self.lookup.records,
                    self.lookup.type_param,
                )
            });
        self.scope.push(bound.to_string(), binding);
        // A binding initialized from the tracked binding (or an
        // alias) reads the same value, so uses of the alias
        // count for the tracked binding too (`let x = main();
        // let y = x; y == true`), until a type fixes the alias
        // or a later binding shadows the name.
        if self.reads_tracked(init) {
            self.aliases.retain(|(alias, _)| alias != bound);
            self.aliases.push((
                bound.to_string(),
                ty.and_then(|ty| {
                    binding_type_hint(*ty, self.lookup.records, self.lookup.type_param)
                }),
            ));
        } else {
            self.aliases.retain(|(alias, _)| alias != bound);
        }
    }

    /// Walks an assignment statement: assigning to the tracked binding reads
    /// the value in a free position and records its type as a write; assigning
    /// to another binding reads the value in the target's position and moves
    /// alias tracking to the target.
    fn assign_statement(&mut self, name: &str, value: &ast::Expr) {
        if self.reads_name(name) {
            // The assigned value must have the binding's type, so
            // the value's own type fixes the binding's type when
            // it is known.
            match syntactic_type(
                value,
                &self.scope,
                self.lookup.functions,
                self.lookup.program,
                self.lookup.records,
                self.lookup.type_param,
            ) {
                Some(HType::Int) => self.uses.int_write = true,
                Some(HType::Bool) => self.uses.bool_write = true,
                _ => {}
            }
            self.expr(value, Position::Free);
        } else {
            // Assigning to another binding requires the value to
            // fit that target's type, so `b = x` reads `x` in
            // `b`'s type even while `x` is being inferred.
            let target = assignment_target_type(&self.scope, name);
            self.expr(value, position_for(target));
            // Assigning a tracked value to another binding makes
            // that binding an alias; any other assigned value
            // stops it being one.
            let from_tracked = self.reads_tracked(value);
            let was_alias = self.aliases.iter().any(|(alias, _)| alias == name);
            if was_alias {
                // An alias was initialized from the tracked value,
                // so its declared type is the tracked binding's
                // type: assigning a value to the alias requires
                // that value to fit it.
                match syntactic_type(
                    value,
                    &self.scope,
                    self.lookup.functions,
                    self.lookup.program,
                    self.lookup.records,
                    self.lookup.type_param,
                ) {
                    Some(HType::Int) => self.uses.int_write = true,
                    Some(HType::Bool) => self.uses.bool_write = true,
                    _ => {}
                }
            }
            self.aliases.retain(|(alias, _)| alias != name);
            if from_tracked {
                self.aliases.push((name.to_string(), target));
            }
        }
    }

    /// Walks a `match` arm body with its payload binding hiding an outer
    /// binding or alias of the same name for the arm only.
    fn match_arm_scope(&mut self, arm: &ast::MatchArm, position: Position) {
        let saved_shadowed = self.shadowed;
        if let PatternKind::Case {
            binding: Some((bname, _)),
            ..
        } = &arm.pattern.kind
        {
            if bname == self.name {
                self.shadowed = true;
            }
            self.scope.push(bname.clone(), None);
        }
        self.block_positioned(&arm.body, position);
        self.shadowed = saved_shadowed;
    }

    fn call_args(&mut self, callee: &str, args: &[ast::Expr]) {
        let params: Option<Vec<Option<HType>>> = self.lookup.functions.get(callee).map(|&index| {
            self.lookup.program.functions[index]
                .params
                .iter()
                .map(|p| type_hint(p.ty, self.lookup.records, self.lookup.type_param))
                .collect()
        });
        for (i, arg) in args.iter().enumerate() {
            let pos = params
                .as_ref()
                .and_then(|v| v.get(i).copied())
                .flatten()
                .map_or(Position::Free, |ty| match ty {
                    HType::Int => Position::Int,
                    HType::Bool => Position::Bool,
                    HType::Unit | HType::Record(_) | HType::Variant(_) => Position::Free,
                });
            self.expr(arg, pos);
        }
    }

    fn expr(&mut self, expr: &ast::Expr, position: Position) {
        match &expr.kind {
            ExprKind::Var { name, .. } if self.reads_value(name) => match position {
                Position::Bool | Position::Condition => self.uses.bool_read = true,
                Position::Int => self.uses.int_read = true,
                Position::Return => match self.return_type {
                    Some(HType::Bool) => self.uses.bool_read = true,
                    Some(HType::Int) => self.uses.int_read = true,
                    Some(HType::Unit | HType::Record(_) | HType::Variant(_)) | None => {}
                },
                Position::Free => {}
            },
            ExprKind::Paren(inner) => self.expr(inner, position),
            ExprKind::Unary { op, operand, .. } => {
                // The operand requirement comes from the shared `HType`
                // rule, so the walk carries no private operator table.
                self.expr(operand, position_for(Some(HType::unary_operand(*op))));
            }
            ExprKind::Binary { op, lhs, rhs, .. } => {
                if matches!(op, BinOp::Eq | BinOp::Ne) {
                    // A comparison operand takes the sibling's type when
                    // it is known from syntax and the visible scope, so
                    // `x == b` with a `Bool` parameter reads `x` as Bool.
                    let rhs_type = syntactic_type(
                        rhs,
                        &self.scope,
                        self.lookup.functions,
                        self.lookup.program,
                        self.lookup.records,
                        self.lookup.type_param,
                    );
                    let lhs_type = syntactic_type(
                        lhs,
                        &self.scope,
                        self.lookup.functions,
                        self.lookup.program,
                        self.lookup.records,
                        self.lookup.type_param,
                    );
                    self.expr(lhs, position_for(rhs_type));
                    self.expr(rhs, position_for(lhs_type));
                } else {
                    let operand = position_for(HType::binary_operand_rule(*op).exact_type());
                    self.expr(lhs, operand);
                    self.expr(rhs, operand);
                }
            }
            ExprKind::Call {
                name: callee, args, ..
            } => {
                self.call_args(callee, args);
            }
            ExprKind::Print { args, .. } => {
                for arg in args {
                    self.expr(arg, Position::Free);
                }
            }
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, body) in branches {
                    self.expr(cond, Position::Condition);
                    self.block_positioned(body, position);
                }
                if let Some(body) = else_block {
                    self.block_positioned(body, position);
                }
            }
            ExprKind::Block(body) => self.block_positioned(body, position),
            ExprKind::Construct { fields, .. } => {
                for field in fields {
                    self.expr(&field.value, Position::Free);
                }
            }
            ExprKind::Field { base, .. } => self.expr(base, Position::Free),
            ExprKind::Case {
                value: Some(value), ..
            } => self.expr(value, Position::Free),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.expr(scrutinee, Position::Free);
                for arm in arms {
                    self.match_arm_scope(arm, position);
                }
            }
            _ => {}
        }
    }
}

/// The position a read of the tracked binding sits in, which fixes the
/// type the use demands.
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

/// Finds the outermost block that directly contains the `let` with this
/// initializer.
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
                for (cond, body) in branches {
                    if let Some(found) = find_declaring_expr(cond, name, binding_init) {
                        return Some(found);
                    }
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
            Stmt::Expr { expr } | Stmt::Discard { expr, .. } => {
                if let Some(found) = find_declaring_expr(expr, name, binding_init) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    if let Some(tail) = &block.tail {
        return find_declaring_expr(tail, name, binding_init);
    }
    None
}

/// Finds the block that directly contains a `let` of `name` whose initializer
/// is `binding_init` inside an expression, such as a branch of an `if`
/// expression or one of its conditions.
fn find_declaring_expr<'a>(
    expr: &'a ast::Expr,
    name: &str,
    binding_init: &ast::Expr,
) -> Option<&'a ast::Block> {
    match &expr.kind {
        ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, body) in branches {
                if let Some(found) = find_declaring_expr(cond, name, binding_init) {
                    return Some(found);
                }
                if let Some(found) = find_declaring(body, name, binding_init) {
                    return Some(found);
                }
            }
            if let Some(body) = else_block {
                return find_declaring(body, name, binding_init);
            }
            None
        }
        ExprKind::Block(body) => find_declaring(body, name, binding_init),
        ExprKind::Paren(inner) => find_declaring_expr(inner, name, binding_init),
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
            find_declaring_expr(operand, name, binding_init)
        }
        ExprKind::Binary { lhs, rhs, .. } => find_declaring_expr(lhs, name, binding_init)
            .or_else(|| find_declaring_expr(rhs, name, binding_init)),
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            for arg in args {
                if let Some(found) = find_declaring_expr(arg, name, binding_init) {
                    return Some(found);
                }
            }
            None
        }
        ExprKind::Construct { fields, .. } => {
            for field in fields {
                if let Some(found) = find_declaring_expr(&field.value, name, binding_init) {
                    return Some(found);
                }
            }
            None
        }
        ExprKind::Field { base, .. } => find_declaring_expr(base, name, binding_init),
        ExprKind::Case { value, .. } => value
            .as_ref()
            .and_then(|value| find_declaring_expr(value, name, binding_init)),
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            if let Some(found) = find_declaring_expr(scrutinee, name, binding_init) {
                return Some(found);
            }
            for arm in arms {
                if let Some(found) = find_declaring(&arm.body, name, binding_init) {
                    return Some(found);
                }
            }
            None
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => None,
    }
}

/// How the binding named `name` is used where the checker can prove it:
/// positions that force a type on a read or on an assigned value. A read
/// fixes the binding's type; an assignment's value can be changed with it.
#[derive(Clone, Copy, Default)]
pub(super) struct NameUses {
    pub(super) bool_read: bool,
    pub(super) int_read: bool,
    pub(super) bool_write: bool,
    pub(super) int_write: bool,
}

/// The declared functions and the program a binding-use walk resolves calls
/// against, grouped so the walk takes one context.
#[derive(Clone, Copy)]
pub(super) struct UseLookup<'a> {
    pub(super) functions: &'a HashMap<String, usize>,
    pub(super) program: &'a ast::Program,
    pub(super) records: &'a RecordTable,
    pub(super) type_param: Option<&'a str>,
}

/// Collects how the binding named `name` introduced by the initializer
/// `binding_init` is used, starting at the block that declares it and
/// following lexical scopes so a later or inner shadowing `let` is not
/// counted.
pub(super) fn name_use_in(
    block: &ast::Block,
    name: &str,
    binding_init: &ast::Expr,
    return_type: Option<HType>,
    tail_is_return: bool,
    scope: &VisibleScope,
    lookup: UseLookup<'_>,
) -> NameUses {
    let mut walk = Walk {
        name,
        uses: NameUses::default(),
        return_type,
        tail_position: Position::Free,
        scope: scope.clone(),
        aliases: Vec::new(),
        shadowed: false,
        lookup,
    };
    if let Some(declaring) = find_declaring(block, name, binding_init) {
        if std::ptr::eq(declaring, block) && tail_is_return {
            walk.tail_position = Position::Return;
        }
        walk.declaring_block(declaring, binding_init);
    }
    walk.uses
}
