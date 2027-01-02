//! Explicit value-type state for generic template precheck.
//!
//! Replaces the conflated `Option<Type>` + `Int` fallback encodings that
//! previously mixed five distinct states:
//!
//! - [`TypeState::Concrete`]: a known concrete AST type independent of `T`.
//! - [`TypeState::Symbolic`]: a type mentioning the template parameter `T`.
//! - [`TypeState::Unit`]: unit value (a unit-returning call, `print` or a
//!   normally completing block without a tail expression). Never spelled `Int`.
//! - [`TypeState::Never`]: a value position that never completes normally
//!   because the block itself always exits, or an `if`/`match` has no
//!   normally completing branch — the exact positions where the ordinary
//!   checker's `infer_block`/`infer_if`/`check_match` take their value-type
//!   fallback from the enclosing context.
//! - [`TypeState::Pending`]: a type not yet determined without context
//!   (currently `Option::None`, whose element type comes from context).
//!
//! Mirrors `Checker::infer`: an expression such as `{ return 1; } + 2` whose
//! outer syntax fixes an operator result type keeps its operator type, and
//! `if { return 1; } { true } else { false }` keeps its completing branch
//! type (`Bool`), exactly like `Checker`.

use std::hash::{Hash, Hasher};

use crate::ast::{self, Expr, ExprKind, Type};
use crate::diag::Location;
use crate::hir::HType;
use crate::intern;

use super::super::flow::block_completes;
use super::subst::{type_mentions_param, value_htype_to_ast};
use super::{Env, Specializer, arm_pattern_binding, env_with_arm_binding};

/// Structural AST type for cache keys: equality and hashing ignore the
/// source `Location` carried inside `Type`, matching `same_type`.
#[derive(Clone, Copy, Debug)]
pub(super) struct StateTypeKey(pub(super) Type);

impl PartialEq for StateTypeKey {
    fn eq(&self, other: &Self) -> bool {
        match (self.0, other.0) {
            (Type::Int, Type::Int) | (Type::Bool, Type::Bool) => true,
            (Type::Record(a, _), Type::Record(b, _)) => a == b,
            (Type::Option(a, _), Type::Option(b, _)) => StateTypeKey(*a) == StateTypeKey(*b),
            (Type::Result(a1, b1, _), Type::Result(a2, b2, _)) => {
                StateTypeKey(*a1) == StateTypeKey(*a2) && StateTypeKey(*b1) == StateTypeKey(*b2)
            }
            _ => false,
        }
    }
}

impl Eq for StateTypeKey {}

impl Hash for StateTypeKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self.0 {
            Type::Int => 0u8.hash(state),
            Type::Bool => 1u8.hash(state),
            Type::Record(name, _) => {
                2u8.hash(state);
                name.hash(state);
            }
            Type::Option(inner, _) => {
                3u8.hash(state);
                StateTypeKey(*inner).hash(state);
            }
            Type::Result(ok, err, _) => {
                4u8.hash(state);
                StateTypeKey(*ok).hash(state);
                StateTypeKey(*err).hash(state);
            }
        }
    }
}

/// Structural cache key for precheck `expr_state` memoization.
///
/// `frame_versions` holds the immutable content-addressed version id of each
/// lexical scope frame from outermost to innermost. Identical versions imply
/// identical frame bindings, so distinct temporary frames with the same
/// bindings still share cache entries with zero string serialization.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct ExprStateCacheKey {
    pub(super) expr_addr: usize,
    pub(super) frame_versions: Vec<u64>,
    pub(super) return_ty: Option<StateTypeKey>,
    pub(super) tp: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TypeState {
    Concrete(Type),
    Symbolic(Type),
    Unit,
    Never,
    Pending,
}

impl TypeState {
    pub(super) fn from_ast(ty: Type, tp: &str) -> Self {
        if !tp.is_empty() && type_mentions_param(ty, tp) {
            TypeState::Symbolic(ty)
        } else {
            TypeState::Concrete(ty)
        }
    }

    /// AST `Type` for concrete or symbolic states; `None` for unit, never and
    /// pending states (which have no written AST `Type` independent of context).
    pub(super) fn ast_type(self) -> Option<Type> {
        match self {
            TypeState::Concrete(t) | TypeState::Symbolic(t) => Some(t),
            TypeState::Unit | TypeState::Never | TypeState::Pending => None,
        }
    }
}

#[cfg(test)]
std::thread_local! {
    static TYPE_STATE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_type_state_visits() {
    TYPE_STATE_VISITS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn type_state_visits() -> usize {
    TYPE_STATE_VISITS.with(|c| c.get())
}

#[cfg(test)]
std::thread_local! {
    static TYPE_STATE_KEY_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static TYPE_STATE_KEY_FRAME_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_type_state_key_work() {
    TYPE_STATE_KEY_CALLS.with(|c| c.set(0));
    TYPE_STATE_KEY_FRAME_VISITS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn type_state_key_work() -> usize {
    TYPE_STATE_KEY_CALLS.with(|c| c.get())
}

#[cfg(test)]
pub(crate) fn type_state_key_frame_work() -> usize {
    TYPE_STATE_KEY_FRAME_VISITS.with(|c| c.get())
}

impl<'a> Specializer<'a> {
    /// Classifies the value type state of `expr` without emitting diagnostics.
    ///
    /// During template precheck (`expr_state_cache` enabled) results are
    /// memoized per `(expression address, scope frame version ids, return_ty,
    /// tp)`: precheck positions routinely ask for the type of the same nested
    /// initializer block from several walkers (`check_let_bound`,
    /// `check_let_unit_init`, `check_branch_pos` and `walk_stmt_types`), which
    /// without memoization re-scans the whole subtree at every nesting level
    /// (`O(depth^2)` visits). Memoized calls never bump `TYPE_STATE_VISITS`,
    /// so the counter measures distinct `expr_state` computations.
    pub(super) fn expr_state(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        if self.expr_state_cache.borrow().is_some() {
            let key = self.expr_state_cache_key(expr, env, return_ty, tp);
            if let Some(state) = self
                .expr_state_cache
                .borrow()
                .as_ref()
                .and_then(|c| c.get(&key).copied())
            {
                return state;
            }
            let state = self.compute_expr_state(expr, env, return_ty, tp);
            if let Some(cache) = self.expr_state_cache.borrow_mut().as_mut() {
                cache.insert(key, state);
            }
            return state;
        }
        self.compute_expr_state(expr, env, return_ty, tp)
    }

    fn expr_state_cache_key(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> ExprStateCacheKey {
        #[cfg(test)]
        TYPE_STATE_KEY_CALLS.with(|c| c.set(c.get() + 1));
        #[cfg(test)]
        let mut key_work = 0usize;
        #[cfg(not(test))]
        let mut key_work = 0usize;
        let mut frame_versions = Vec::with_capacity(env.frames().len());
        for frame in env.frames() {
            frame_versions.push(frame.version_id(&mut key_work));
        }
        #[cfg(test)]
        TYPE_STATE_KEY_FRAME_VISITS.with(|c| c.set(c.get() + key_work));
        ExprStateCacheKey {
            expr_addr: expr as *const Expr as usize,
            frame_versions,
            return_ty: return_ty.map(StateTypeKey),
            tp: tp.to_string(),
        }
    }

    fn compute_expr_state(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        #[cfg(test)]
        TYPE_STATE_VISITS.with(|c| c.set(c.get() + 1));
        match &expr.kind {
            ExprKind::Int(_) => TypeState::Concrete(Type::Int),
            ExprKind::Bool(_) => TypeState::Concrete(Type::Bool),
            ExprKind::Str(_) => TypeState::Pending,
            ExprKind::Var { name, .. } => self.var_type_state(env, name, tp),
            ExprKind::Paren(inner) => self.expr_state(inner, env, return_ty, tp),
            ExprKind::Call { name, args, .. } => {
                self.call_type_state(name, args, env, return_ty, tp)
            }
            ExprKind::Print { .. } => TypeState::Unit,
            ExprKind::Construct { name, .. } => self.construct_type_state(name, expr.location),
            ExprKind::Field { base, name, .. } => {
                self.field_type_state(base, name, expr.location, env, return_ty, tp)
            }
            ExprKind::Case { .. } => self.case_type_state(expr, env, return_ty, tp),
            ExprKind::Unary { op, .. } => {
                self.value_htype_state(HType::unary_result(*op), expr.location)
            }
            ExprKind::Binary { op, .. } => {
                self.value_htype_state(HType::binary_result(*op), expr.location)
            }
            ExprKind::Propagate { operand, .. } => {
                self.propagate_type_state(operand, env, return_ty, tp)
            }
            ExprKind::Block(block) => self.block_value_state(block, env, return_ty, tp),
            ExprKind::If {
                branches,
                else_block,
            } => self.if_type_state(branches, else_block.as_deref(), env, return_ty, tp),
            ExprKind::Match {
                scrutinee, arms, ..
            } => self.match_type_state(scrutinee, arms, env, return_ty, tp),
        }
    }

    fn var_type_state(&self, env: &Env, name: &str, tp: &str) -> TypeState {
        env.get(name)
            .and_then(|b| b.ty)
            .map(|t| TypeState::from_ast(t, tp))
            .unwrap_or(TypeState::Pending)
    }

    fn construct_type_state(&self, name: &str, loc: Location) -> TypeState {
        self.records
            .get(name)
            .map(|r| TypeState::Concrete(Type::Record(r.name, loc)))
            .unwrap_or(TypeState::Pending)
    }

    fn field_type_state(
        &self,
        base: &Expr,
        name: &str,
        loc: Location,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        let base_state = self.expr_state(base, env, return_ty, tp);
        self.field_state_from(base_state, name, loc)
    }

    pub(super) fn field_state_from(
        &self,
        base_state: TypeState,
        name: &str,
        loc: Location,
    ) -> TypeState {
        let Some(Type::Record(rname, _)) = base_state.ast_type() else {
            return TypeState::Pending;
        };
        let Some(r) = self.records.get(rname) else {
            return TypeState::Pending;
        };
        let Some(field) = r.fields.iter().find(|f| f.name == name) else {
            return TypeState::Pending;
        };
        self.value_htype_state(field.ty, loc)
    }

    fn case_type_state(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        let ExprKind::Case {
            qualifier,
            case,
            value,
            ..
        } = &expr.kind
        else {
            return TypeState::Pending;
        };
        let q = qualifier.as_deref().unwrap_or("Option");
        let inner_state = if q == "Option" && case != "None" {
            value
                .as_ref()
                .map(|v| self.expr_state(v, env, return_ty, tp))
                .unwrap_or(TypeState::Pending)
        } else {
            TypeState::Pending
        };
        self.case_state_from(
            qualifier.as_deref(),
            case,
            inner_state,
            return_ty,
            tp,
            expr.location,
        )
    }

    fn propagate_type_state(
        &self,
        operand: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        let inner_state = self.expr_state(operand, env, return_ty, tp);
        self.propagate_state_from(inner_state, tp)
    }

    fn if_type_state(
        &self,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        // Mirrors `Checker::infer_if`: only branches whose bodies complete
        // normally join; the first completing branch fixes the type.
        for (_, b) in branches {
            if block_completes(b) {
                return self.block_value_state(b, env, return_ty, tp);
            }
        }
        if let Some(eb) = else_block
            && block_completes(eb)
        {
            return self.block_value_state(eb, env, return_ty, tp);
        }
        TypeState::Never
    }

    fn match_type_state(
        &self,
        scrutinee: &Expr,
        arms: &[ast::MatchArm],
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        // Mirrors `Checker::check_match`: only completing arm bodies join.
        let sty = self.expr_state(scrutinee, env, return_ty, tp).ast_type();
        for a in arms {
            if !block_completes(&a.body) {
                continue;
            }
            let binding = arm_pattern_binding(&a.pattern, sty, self.records, self.functions);
            let arm_env = env_with_arm_binding(env, binding);
            return self.block_value_state(&a.body, &arm_env, return_ty, tp);
        }
        TypeState::Never
    }

    fn call_type_state(
        &self,
        name: &str,
        args: &[Expr],
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        if let Some(&idx) = self.templates.get(name) {
            if self.program.functions[idx].return_type.is_none() {
                return TypeState::Unit;
            }
            return self
                .infer_template_return_type(idx, args, env, return_ty, tp)
                .map(|t| TypeState::from_ast(t, tp))
                .unwrap_or(TypeState::Pending);
        }
        if let Some(rt) = self.return_type_of(name) {
            return TypeState::from_ast(rt, tp);
        }
        // A monomorphized instance call already rewritten by `rewrite_call`
        // (e.g. `gu(1)` -> `gu__mono_0(1)`) whose template declares no return
        // type is a unit value, not a context-pending (`Pending`) expression.
        if let Some(inst) = self
            .instances
            .iter()
            .find(|(_, _, _, mangled)| mangled == name)
            && self.program.functions[inst.0].return_type.is_none()
        {
            return TypeState::Unit;
        }
        if self
            .functions
            .get(name)
            .is_some_and(|&i| self.program.functions[i].return_type.is_none())
        {
            return TypeState::Unit;
        }
        TypeState::Pending
    }

    fn block_value_state(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        if !block_completes(block) {
            return TypeState::Never;
        }
        let Some(tail) = &block.tail else {
            return TypeState::Unit;
        };
        let local = self.env_for_block_statements(block, env, return_ty, tp);
        self.expr_state(tail, &local, return_ty, tp)
    }

    /// Pure `Option`/`Result`/variant constructor combination rule shared by
    /// `case_type_state` and bottom-up rewrite type-state computation.
    pub(super) fn case_state_from(
        &self,
        qualifier: Option<&str>,
        case: &str,
        inner_state: TypeState,
        return_ty: Option<Type>,
        tp: &str,
        loc: Location,
    ) -> TypeState {
        let q = qualifier.unwrap_or("Option");
        if q == "Option" {
            if case == "None" || matches!(inner_state, TypeState::Pending) {
                return TypeState::Pending;
            }
            return match inner_state {
                TypeState::Concrete(inner) => {
                    TypeState::Concrete(Type::Option(intern::intern_ast_type(inner), loc))
                }
                TypeState::Symbolic(inner) => {
                    TypeState::Symbolic(Type::Option(intern::intern_ast_type(inner), loc))
                }
                _ => TypeState::Pending,
            };
        }
        if q == "Result" {
            return return_ty
                .filter(|rt| matches!(rt, Type::Result(..)))
                .map(|t| TypeState::from_ast(t, tp))
                .unwrap_or(TypeState::Pending);
        }
        TypeState::Concrete(Type::Record(intern::intern(q), loc))
    }

    /// Pure `?` combination rule shared by `propagate_type_state` and
    /// bottom-up rewrite type-state computation.
    pub(super) fn propagate_state_from(&self, inner_state: TypeState, tp: &str) -> TypeState {
        match inner_state {
            TypeState::Concrete(Type::Result(ok, _, _))
            | TypeState::Symbolic(Type::Result(ok, _, _)) => TypeState::from_ast(*ok, tp),
            _ => TypeState::Pending,
        }
    }

    /// Computes `TypeState` of an already-state-classified non-block,
    /// non-branch expression without re-walking any rewritten subtree.
    /// Used by `rewrite_expr` after recursively rewriting children so
    /// unannotated `let` initializers never re-run `expr_state` over nested
    /// initializer blocks.
    pub(super) fn leaf_state_after_rewrite(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> TypeState {
        self.expr_state(expr, env, return_ty, tp)
    }

    fn value_htype_state(&self, ht: HType, loc: Location) -> TypeState {
        match value_htype_to_ast(ht, loc) {
            Some(ty) => TypeState::from_ast(ty, ""),
            None => TypeState::Unit,
        }
    }
}
