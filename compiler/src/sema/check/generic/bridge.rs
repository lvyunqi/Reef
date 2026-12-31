//! Bridge from template precheck positions to the ordinary `Checker`.
//!
//! A position or expression is delegated to `PlainBridge` only when its
//! evaluation never depends on the symbolic `T` (no reference to a local whose
//! written/inferred type mentions `T`, and no call to a generic template).
//! Symbolic bindings remain visible in the bridge's scopes with a placeholder
//! layout solely to preserve parameter identity and shadowing rules (`E1009`);
//! plain-safe expressions never read them. Outer type expectations that involve
//! `T` (`Context::SymbolicParam`) never impose an `Int` placeholder on the
//! expression's own type — `T` agreement is checked symbolically or after
//! monomorphization.

use super::super::checker::plain_bridge::{BridgeContext, BridgeLocal, PlainBridge};
use super::*;

impl<'a> Specializer<'a> {
    fn plain_bridge<'s>(
        &'s self,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Option<std::cell::RefMut<'s, PlainBridge<'a>>> {
        let idx = self.current_template_idx.get()?;
        let function = &self.program.functions[idx];
        // The inner checker only ever sees subexpressions/statements that do
        // not execute `return` when `return_type` is a placeholder (guarded
        // by `plain_expr_ok`), so an `HType::Int` placeholder never leaks
        // into a return verdict.
        let return_type = match return_ty {
            None => HType::Unit,
            Some(rt) if !type_mentions_param(rt, tp) => {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()?
            }
            Some(_) => HType::Int,
        };
        let mut slot = self.cached_plain_bridge.borrow_mut();
        let needs_new = match slot.as_ref() {
            Some(cached) => cached.template_idx != idx || cached.return_type != return_type,
            None => true,
        };
        if needs_new {
            let summary = self.current_template_body.borrow().unwrap_or_else(|| {
                super::super::flow::body_summary(&function.body, &function.name)
            });
            let ctx = BridgeContext {
                program: self.program,
                names: self.functions,
                records: self.records,
                function,
                return_type,
                body_summary: summary,
            };
            *slot = Some(super::CachedPlainBridge {
                template_idx: idx,
                return_type,
                bridge: PlainBridge::new(ctx, &[], loop_depth),
            });
        }
        let cached = slot.as_mut().expect("cached plain bridge set");
        cached
            .bridge
            .begin_scope_sync(env.len(), loop_depth, return_type);
        for (scope_idx, scope) in env.iter().enumerate() {
            for (name, b) in scope {
                let ty = if type_mentions_param(b.ty, tp) {
                    // Keep symbolic bindings in scope with their real
                    // `parameter`/`mutable` flags so `let` shadowing (`E1009`)
                    // and binding existence rules see them; plain-safe
                    // expressions never read their values.
                    HType::Int
                } else {
                    match resolve_type_pos(b.ty, self.records, self.functions, Edition::M2, false) {
                        Ok(ht) if ht != HType::Unit && !is_result_type(ht) => ht,
                        _ => HType::Int,
                    }
                };
                cached.bridge.push_synced_local(
                    scope_idx,
                    name,
                    BridgeLocal {
                        ty,
                        mutable: b.mutable,
                        parameter: b.parameter,
                    },
                );
            }
        }
        Some(std::cell::RefMut::map(slot, |c| {
            &mut c.as_mut().expect("cached plain bridge").bridge
        }))
    }

    /// Whether `expr` can be handed verbatim to `PlainBridge`: no generic
    /// template call, no reference to a visible `T`-typed local, and no `let`
    /// binding annotated or inferred with `T` in its interior.
    fn expr_plain_safe(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> bool {
        match &expr.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => true,
            ExprKind::Var { name, .. } => {
                if self.templates.contains_key(name.as_str()) {
                    return false;
                }
                !Self::env_get(env, name).is_some_and(|t| type_mentions_param(t, tp))
            }
            ExprKind::Paren(inner)
            | ExprKind::Unary { operand: inner, .. }
            | ExprKind::Propagate { operand: inner, .. } => {
                self.expr_plain_safe(inner, env, return_ty, tp)
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.expr_plain_safe(lhs, env, return_ty, tp)
                    && self.expr_plain_safe(rhs, env, return_ty, tp)
            }
            ExprKind::Print { args, .. } | ExprKind::Call { args, .. } => {
                if let ExprKind::Call { name, .. } = &expr.kind
                    && self.templates.contains_key(name.as_str())
                {
                    return false;
                }
                args.iter()
                    .all(|a| self.expr_plain_safe(a, env, return_ty, tp))
            }
            ExprKind::Field { base, .. } => self.expr_plain_safe(base, env, return_ty, tp),
            ExprKind::Case { value, .. } => value
                .as_ref()
                .is_none_or(|v| self.expr_plain_safe(v, env, return_ty, tp)),
            ExprKind::Construct { fields, .. } => fields
                .iter()
                .all(|f| self.expr_plain_safe(&f.value, env, return_ty, tp)),
            ExprKind::If {
                branches,
                else_block,
            } => {
                branches.iter().all(|(cond, b)| {
                    self.expr_plain_safe(cond, env, return_ty, tp)
                        && self.block_plain_safe(b, env, return_ty, tp)
                }) && else_block
                    .as_ref()
                    .is_none_or(|b| self.block_plain_safe(b, env, return_ty, tp))
            }
            ExprKind::Block(b) => self.block_plain_safe(b, env, return_ty, tp),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.expr_plain_safe(scrutinee, env, return_ty, tp)
                    && arms
                        .iter()
                        .all(|a| self.block_plain_safe(&a.body, env, return_ty, tp))
            }
        }
    }

    fn block_plain_safe(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> bool {
        let mut local = env.clone();
        for stmt in &block.statements {
            match stmt {
                Stmt::Let {
                    name,
                    ty,
                    init,
                    mutable,
                    ..
                } => {
                    if !self.expr_plain_safe(init, &local, return_ty, tp) {
                        return false;
                    }
                    if ty.is_some_and(|t| type_mentions_param(t, tp)) {
                        return false;
                    }
                    let it = ty.or_else(|| self.expr_type(init, &local, return_ty, tp));
                    let bound_ty = it.unwrap_or(Type::Int);
                    local.last_mut().unwrap().insert(
                        name.clone(),
                        BindingInfo {
                            ty: bound_ty,
                            mutable: *mutable,
                            parameter: false,
                        },
                    );
                    if type_mentions_param(bound_ty, tp) {
                        return false;
                    }
                }
                Stmt::Assign { value, .. }
                | Stmt::Discard { expr: value, .. }
                | Stmt::Expr { expr: value } => {
                    if !self.expr_plain_safe(value, &local, return_ty, tp) {
                        return false;
                    }
                }
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    for (cond, b) in branches {
                        if !self.expr_plain_safe(cond, &local, return_ty, tp)
                            || !self.block_plain_safe(b, &local, return_ty, tp)
                        {
                            return false;
                        }
                    }
                    if let Some(b) = else_block
                        && !self.block_plain_safe(b, &local, return_ty, tp)
                    {
                        return false;
                    }
                }
                Stmt::While { cond, body } => {
                    if !self.expr_plain_safe(cond, &local, return_ty, tp)
                        || !self.block_plain_safe(body, &local, return_ty, tp)
                    {
                        return false;
                    }
                }
                Stmt::Loop { body } | Stmt::Block(body) => {
                    if !self.block_plain_safe(body, &local, return_ty, tp) {
                        return false;
                    }
                }
                Stmt::Return { value, .. } => {
                    if let Some(v) = value
                        && !self.expr_plain_safe(v, &local, return_ty, tp)
                    {
                        return false;
                    }
                }
                Stmt::Break { .. } | Stmt::Continue { .. } => {}
            }
        }
        block
            .tail
            .as_ref()
            .is_none_or(|t| self.expr_plain_safe(t, &local, return_ty, tp))
    }

    fn plain_expr_ok(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> bool {
        if tp.is_empty() || !self.expr_plain_safe(expr, env, return_ty, tp) {
            return false;
        }
        // When the enclosing return type involves `T`, the bridge's
        // `return_type` is a placeholder `Int`: inner `return` operands or
        // `?` propagation inside blocks must not be checked against that
        // placeholder. Leave those expressions to the symbolic walker.
        if return_ty.is_some_and(|rt| type_mentions_param(rt, tp))
            && Self::expr_uses_return_or_propagate(expr)
        {
            return false;
        }
        true
    }

    fn expr_uses_return_or_propagate(expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Propagate { .. } => true,
            ExprKind::Paren(inner) | ExprKind::Unary { operand: inner, .. } => {
                Self::expr_uses_return_or_propagate(inner)
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                Self::expr_uses_return_or_propagate(lhs) || Self::expr_uses_return_or_propagate(rhs)
            }
            ExprKind::Print { args, .. } | ExprKind::Call { args, .. } => {
                args.iter().any(Self::expr_uses_return_or_propagate)
            }
            ExprKind::Field { base, .. } => Self::expr_uses_return_or_propagate(base),
            ExprKind::Case { value, .. } => value
                .as_deref()
                .is_some_and(Self::expr_uses_return_or_propagate),
            ExprKind::Construct { fields, .. } => fields
                .iter()
                .any(|f| Self::expr_uses_return_or_propagate(&f.value)),
            ExprKind::If {
                branches,
                else_block,
            } => {
                branches.iter().any(|(c, b)| {
                    Self::expr_uses_return_or_propagate(c)
                        || Self::block_uses_return_or_propagate(b)
                }) || else_block
                    .as_ref()
                    .is_some_and(|b| Self::block_uses_return_or_propagate(b))
            }
            ExprKind::Block(b) => Self::block_uses_return_or_propagate(b),
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                Self::expr_uses_return_or_propagate(scrutinee)
                    || arms
                        .iter()
                        .any(|a| Self::block_uses_return_or_propagate(&a.body))
            }
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => false,
        }
    }

    fn block_uses_return_or_propagate(block: &ast::Block) -> bool {
        block.statements.iter().any(|s| match s {
            Stmt::Return { .. } => true,
            Stmt::Let { init, .. }
            | Stmt::Assign { value: init, .. }
            | Stmt::Discard { expr: init, .. }
            | Stmt::Expr { expr: init } => Self::expr_uses_return_or_propagate(init),
            Stmt::If {
                branches,
                else_block,
            } => {
                branches.iter().any(|(c, b)| {
                    Self::expr_uses_return_or_propagate(c)
                        || Self::block_uses_return_or_propagate(b)
                }) || else_block
                    .as_ref()
                    .is_some_and(|b| Self::block_uses_return_or_propagate(b))
            }
            Stmt::While { cond, body } => {
                Self::expr_uses_return_or_propagate(cond)
                    || Self::block_uses_return_or_propagate(body)
            }
            Stmt::Loop { body } | Stmt::Block(body) => Self::block_uses_return_or_propagate(body),
            Stmt::Break { .. } | Stmt::Continue { .. } => false,
        }) || block
            .tail
            .as_ref()
            .is_some_and(Self::expr_uses_return_or_propagate)
    }

    /// Delegates `(expr, ctx, rmode)` to the ordinary checker when the position
    /// expectation and the expression itself are independent of `T`.
    pub(super) fn bridge_expr_rmode(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        pos: (usize, Context, Option<ResultUse>),
    ) -> Result<Option<HType>, Diagnostic> {
        let (loop_depth, ctx, rmode) = pos;
        if !self.plain_expr_ok(expr, env, return_ty, tp) {
            return Ok(None);
        }
        if matches!(ctx, Context::SymbolicParam(_)) {
            self.bridge_symbolic_value(expr, env, return_ty, tp, loop_depth)?;
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        if rmode.is_none() {
            match ctx {
                Context::Expected(ht) if ht != HType::Unit => {
                    return bridge.expected(expr, ht).map(Some);
                }
                Context::Tail(ht) if ht != HType::Unit => {
                    return bridge.expected_tail(expr, ht).map(Some);
                }
                Context::Return(_) => {
                    return bridge.return_value(expr).map(Some);
                }
                _ => {}
            }
        }
        let rm = rmode.unwrap_or_else(|| super::super::checker::result_mode_for_context(ctx));
        bridge
            .infer_with_use(expr, ctx, rm, expr.location)
            .map(Some)
    }

    pub(super) fn bridge_let_init(
        &self,
        name: &str,
        init: &Expr,
        want: Type,
        pos: (&Env, Option<Type>, &str, usize),
    ) -> Result<bool, Diagnostic> {
        let (env, return_ty, tp, loop_depth) = pos;
        if type_mentions_param(want, tp) || !self.plain_expr_ok(init, env, return_ty, tp) {
            return Ok(false);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(false);
        };
        let want_ht = super::super::resolve_type(want, self.records, self.functions, Edition::M2)?;
        bridge.expected_let_init(name, init, want_ht)?;
        Ok(true)
    }

    /// Delegates a statement whose right-hand side / condition / operand and
    /// binding target do not depend on `T` to the ordinary `statement` method.
    pub(super) fn bridge_stmt(
        &self,
        stmt: &Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<Type>, Diagnostic> {
        if tp.is_empty() {
            return Ok(None);
        }
        let safe = match stmt {
            Stmt::Let { ty, init, .. } => {
                !ty.is_some_and(|t| type_mentions_param(t, tp))
                    && self.plain_expr_ok(init, env, return_ty, tp)
            }
            Stmt::Assign { name, value, .. } => {
                Self::env_get(env, name).is_none_or(|t| !type_mentions_param(t, tp))
                    && self.plain_expr_ok(value, env, return_ty, tp)
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                branches.iter().all(|(c, b)| {
                    self.plain_expr_ok(c, env, return_ty, tp)
                        && self.block_plain_safe(b, env, return_ty, tp)
                }) && else_block
                    .as_ref()
                    .is_none_or(|b| self.block_plain_safe(b, env, return_ty, tp))
            }
            Stmt::While { cond, body } => {
                self.plain_expr_ok(cond, env, return_ty, tp)
                    && self.block_plain_safe(body, env, return_ty, tp)
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                self.block_plain_safe(body, env, return_ty, tp)
            }
            Stmt::Discard { expr, .. } | Stmt::Expr { expr } => {
                self.plain_expr_ok(expr, env, return_ty, tp)
            }
            Stmt::Return { value, .. } => value
                .as_ref()
                .is_none_or(|v| self.plain_expr_ok(v, env, return_ty, tp)),
            Stmt::Break { .. } | Stmt::Continue { .. } => return Ok(None),
        };
        if !safe {
            return Ok(None);
        }
        // Return statements and loop bodies containing break/continue are
        // handled by the precheck statement walker so `loop_depth` flow and
        // `check_template_return_completeness` facts stay intact.
        if matches!(stmt, Stmt::Return { .. }) {
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        bridge.statement(stmt)?;
        if let Stmt::Let { ty, init, .. } = stmt {
            let t = ty.or_else(|| self.expr_type(init, env, return_ty, tp));
            return Ok(Some(t.unwrap_or(Type::Int)));
        }
        Ok(Some(Type::Int))
    }

    /// Delegates a non-symbolic function `return` value or function tail to
    /// the ordinary `return_value` / `expected_tail` entry. When the function's
    /// return type involves `T`, checks the return operand in
    /// `Context::SymbolicParam` so concrete inner errors (`E1001`, `E1111`,
    /// `E1132`..`E1135`) still run while the outer `T` type match is handled
    /// by `check_return_value_bound`.
    pub(super) fn bridge_return_or_tail(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        is_tail: bool,
    ) -> Result<bool, Diagnostic> {
        if !self.plain_expr_ok(expr, env, return_ty, tp) {
            return Ok(false);
        }
        if return_ty.is_some_and(|rt| type_mentions_param(rt, tp)) {
            if matches!(
                expr.kind,
                ExprKind::Case { .. }
                    | ExprKind::If { .. }
                    | ExprKind::Match { .. }
                    | ExprKind::Block(_)
            ) {
                return Ok(false);
            }
            return self.bridge_symbolic_value(expr, env, return_ty, tp, loop_depth);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(false);
        };
        if is_tail {
            let ret_ht = self.bridge_return_ht(return_ty);
            bridge.expected_tail(expr, ret_ht)?;
        } else {
            bridge.return_value(expr)?;
        }
        Ok(true)
    }
    /// Checks inner concrete errors of a non-`T` expression in a symbolic
    /// `T` position without imposing an `Int` placeholder on its type. Unit
    /// values are always rejected (`E1105`); other concrete values (`Bool`,
    /// records, variants, nested generic calls) pass inner validation and are
    /// compared symbolically with `T` by `check_return_value_bound` (returns
    /// `true` so the caller runs that check) or by instantiation.
    fn bridge_symbolic_value(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<bool, Diagnostic> {
        if !self.plain_expr_ok(expr, env, return_ty, tp)
            || matches!(expr.kind, ExprKind::Case { .. })
            || self.expr_has_result_case(expr)
        {
            return Ok(false);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(false);
        };
        let checked =
            bridge.infer_with_use(expr, Context::Value, ResultUse::Consume, expr.location)?;
        if checked == HType::Unit
            || self.tail_concrete_htype(expr, env, return_ty, tp) == Some(HType::Unit)
        {
            return Err(super::super::diagnostic::unit_where_value(expr.location));
        }
        Ok(true)
    }

    fn expr_has_result_case(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Case { qualifier, .. } => qualifier.as_deref() == Some("Result"),
            ExprKind::Paren(inner) | ExprKind::Unary { operand: inner, .. } => {
                self.expr_has_result_case(inner)
            }
            ExprKind::Propagate { operand, .. } => self.expr_has_result_case(operand),
            _ => false,
        }
    }

    pub(super) fn bridge_block_discard_tail(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<HType>, Diagnostic> {
        if !self.plain_expr_ok(tail, env, return_ty, tp) {
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        bridge.discarded(tail).map(Some)
    }

    pub(super) fn bridge_condition(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        keyword: &str,
    ) -> Result<Option<HType>, Diagnostic> {
        if !self.plain_expr_ok(cond, env, return_ty, tp) {
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        bridge.condition(cond, keyword).map(Some)
    }

    pub(super) fn bridge_explicit_discard(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<HType>, Diagnostic> {
        if !self.plain_expr_ok(expr, env, return_ty, tp) {
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        bridge.discard_expression(expr).map(Some)
    }

    pub(super) fn bridge_discarded_expr(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<bool, Diagnostic> {
        if !self.plain_expr_ok(expr, env, return_ty, tp) {
            return Ok(false);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(false);
        };
        bridge.discarded(expr)?;
        Ok(true)
    }

    fn bridge_return_ht(&self, return_ty: Option<Type>) -> HType {
        return_ty
            .and_then(|rt| {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
            })
            .unwrap_or(HType::Unit)
    }
}
