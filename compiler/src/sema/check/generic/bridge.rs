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
use super::subst::value_htype_to_ast;
use super::*;

impl<'a> Specializer<'a> {
    pub(super) fn plain_bridge<'s>(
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
        let (return_type, symbolic_return_type) = match return_ty {
            None => (HType::Unit, false),
            Some(rt) if !type_mentions_param(rt, tp) => (
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()?,
                false,
            ),
            Some(_) => (HType::Int, true),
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
                symbolic_return_type,
                body_summary: summary,
            };
            *slot = Some(super::CachedPlainBridge {
                template_idx: idx,
                return_type,
                bridge: PlainBridge::new(ctx, &[], loop_depth),
            });
        }
        let cached = slot.as_mut().expect("cached plain bridge set");
        let scope_ids: Vec<u64> = env.frames().iter().map(|f| f.id()).collect();
        cached
            .bridge
            .begin_scope_sync(&scope_ids, loop_depth, return_type);
        for (scope_idx, frame) in env.frames().iter().enumerate() {
            let start = cached.bridge.synced_cursor(scope_idx);
            let log = frame.log();
            let total = log.len();
            for (name, b) in log.iter().skip(start) {
                // Symbolic `T` bindings keep their real flags in scope so
                // shadowing (`E1009`), duplicate (`E1009`) and lookup rules
                // see them. Any binding whose layout is not a known concrete
                // value `HType` (`T` or an unknown type) carries
                // `placeholder_ty: true` so checker probes and `name_use_in`
                // never read its placeholder layout as a real `Int`.
                let (ty, placeholder_ty) = match b.ty {
                    Some(t) if !type_mentions_param(t, tp) => {
                        match resolve_type_pos(t, self.records, self.functions, Edition::M2, false)
                        {
                            Ok(ht) if ht != HType::Unit => (ht, false),
                            _ => (HType::Int, true),
                        }
                    }
                    _ => (HType::Int, true),
                };
                cached.bridge.push_synced_local(
                    scope_idx,
                    name,
                    BridgeLocal {
                        ty,
                        placeholder_ty,
                        mutable: b.mutable,
                        parameter: b.parameter,
                    },
                );
            }
            drop(log);
            cached.bridge.advance_cursor(scope_idx, total);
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
                // Bindings that exist in `env` must have a known concrete
                // non-`T` layout: symbolic `T` and unknown-type locals sit in
                // the bridge scopes with a placeholder layout that must
                // never be read as a value. Names NOT bound in `env` (undefined
                // names, function/record/variant names) are also absent from
                // the bridge's synced scopes, so the ordinary checker reports
                // their exact `E1001`/`E1008`/`E1012`/`E1018` diagnostic and
                // sibling help verbatim — never touching a placeholder.
                if !Self::env_has(env, name) {
                    return true;
                }
                Self::env_get(env, name).is_some_and(|t| !type_mentions_param(t, tp))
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
            ExprKind::Print { args, .. } => args
                .iter()
                .all(|a| self.expr_plain_safe(a, env, return_ty, tp)),
            ExprKind::Call { name, args, .. } => {
                if self.templates.contains_key(name.as_str())
                    || Self::local_wins_over_name(name, env, self.functions, self.records)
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
            ExprKind::Construct { name, fields, .. } => {
                if self.templates.contains_key(name.as_str()) {
                    return false;
                }
                if self.records.get(name).is_none()
                    && Self::local_wins_over_name(name, env, self.functions, self.records)
                {
                    return false;
                }
                fields
                    .iter()
                    .all(|f| self.expr_plain_safe(&f.value, env, return_ty, tp))
            }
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

    /// Whether a visible local variable named `name` changes the resolution
    /// of `name(...)` away from a plain non-generic function call: true when
    /// `name` is bound in `env` and is neither a declared function nor a
    /// record constructor (both win over locals per REQ-024 and `check_construct`).
    fn local_wins_over_name(
        name: &str,
        env: &Env,
        functions: &HashMap<String, usize>,
        records: &RecordTable,
    ) -> bool {
        Self::env_has(env, name) && !functions.contains_key(name) && records.get(name).is_none()
    }

    fn block_plain_safe(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> bool {
        let local = env.pushed();
        for stmt in &block.statements {
            if self.stmt_hits_placeholder_return(stmt, return_ty, tp) {
                return false;
            }
            match stmt {
                Stmt::Let {
                    name,
                    ty,
                    init,
                    mutable,
                    ..
                } => {
                    if !self.plain_expr_ok(init, &local, return_ty, tp) {
                        return false;
                    }
                    if ty.is_some_and(|t| type_mentions_param(t, tp)) {
                        return false;
                    }
                    let bound_ty = match ty {
                        Some(t) => Some(*t),
                        None => self.unannotated_init_type_from_state(
                            self.expr_state(init, &local, return_ty, tp),
                        ),
                    };
                    if bound_ty.is_some_and(|t| type_mentions_param(t, tp)) {
                        return false;
                    }
                    local.insert_last(name.clone(), BindingInfo::typed(bound_ty, *mutable));
                }
                Stmt::Assign { name, value, .. } => {
                    if !Self::env_get(&local, name).is_some_and(|t| !type_mentions_param(t, tp))
                        || !self.plain_expr_ok(value, &local, return_ty, tp)
                    {
                        return false;
                    }
                }
                Stmt::Discard { expr: value, .. } | Stmt::Expr { expr: value } => {
                    if !self.plain_expr_ok(value, &local, return_ty, tp) {
                        return false;
                    }
                }
                Stmt::If {
                    branches,
                    else_block,
                } => {
                    for (cond, b) in branches {
                        if !self.plain_expr_ok(cond, &local, return_ty, tp)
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
                    if !self.plain_expr_ok(cond, &local, return_ty, tp)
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
                        && !self.plain_expr_ok(v, &local, return_ty, tp)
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
            .is_none_or(|t| self.plain_expr_ok(t, &local, return_ty, tp))
    }

    pub(super) fn plain_expr_ok(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> bool {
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
                    .as_deref()
                    .is_some_and(Self::block_uses_return_or_propagate)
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
        block
            .statements
            .iter()
            .any(Self::stmt_uses_return_or_propagate)
            || block
                .tail
                .as_ref()
                .is_some_and(Self::expr_uses_return_or_propagate)
    }

    /// Syntactic check: executing `stmt` can reach a `return` or postfix `?`
    /// anywhere in its subtree (statements or value expressions).
    fn stmt_uses_return_or_propagate(stmt: &Stmt) -> bool {
        match stmt {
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
                    .is_none_or(Self::block_uses_return_or_propagate)
            }
            Stmt::While { cond, body } => {
                Self::expr_uses_return_or_propagate(cond)
                    || Self::block_uses_return_or_propagate(body)
            }
            Stmt::Loop { body } | Stmt::Block(body) => Self::block_uses_return_or_propagate(body),
            Stmt::Break { .. } | Stmt::Continue { .. } => false,
        }
    }

    /// When the template's return type involves `T`, the bridge's `return_type`
    /// is a placeholder `Int` layout. Neither `bridge_stmt` nor
    /// `block_plain_safe` may delegate a statement subtree that can execute
    /// `return` or `?` to `Checker::statement`, which would check it against
    /// that placeholder `Int` (silently accepting `{ return 1; }` in a `-> T`
    /// template or mislabeling a bare `return;`). Such statements always run
    /// through the symbolic precheck walker.
    fn stmt_hits_placeholder_return(&self, stmt: &Stmt, return_ty: Option<Type>, tp: &str) -> bool {
        return_ty.is_some_and(|rt| type_mentions_param(rt, tp))
            && Self::stmt_uses_return_or_propagate(stmt)
    }

    /// Delegates `(expr, ctx, rmode)` to the ordinary checker when the position
    /// expectation and the expression itself are independent of `T`.
    pub(super) fn bridge_expr_rmode(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        pos: (usize, Context, Option<ResultUse>, Option<OptInnerCtx>),
        outer_loc: Location,
    ) -> Result<Option<HType>, Diagnostic> {
        let (loop_depth, ctx, rmode, opt_inner) = pos;
        if !self.plain_expr_ok(expr, env, return_ty, tp) {
            return Ok(None);
        }
        // `PlainBridge` runs the ordinary checker without the precheck's
        // `expected_option_inner` element context (`OptInnerCtx`). When the
        // enclosing template's own `Option` element type mentions `T`, an
        // earlier `Option<T>` branch tail cannot record a concrete `join`
        // `HType`, so later `Option::None` / `Option::Some` leaves reach here
        // with an untyped `ctx`. Keep branch positions and `Option` cases on
        // the symbolic walker in that case so they use `opt_inner`; callee
        // parameter `OptInnerCtx` (`belongs_to_outer_tp == false`) and
        // concrete element types keep bridging to `PlainBridge`.
        let outer_t_opt_inner =
            opt_inner.is_some_and(|c| c.belongs_to_outer_tp && type_mentions_param(c.ty, tp));
        if outer_t_opt_inner
            && (super::branch::is_branch_expr(expr)
                || matches!(
                    &strip_parens(expr).kind,
                    ExprKind::Case { qualifier, .. } if qualifier.as_deref() == Some("Option")
                ))
        {
            return Ok(None);
        }
        if matches!(ctx, Context::SymbolicParam(_)) {
            // Keep value blocks / `if` / `match` in a symbolic `T` position on the
            // symbolic branch walker so `opt_inner` and branch-tail joins are
            // forwarded to every branch tail (a `PlainBridge` run over the whole
            // branch would give bare `Option::None` block tails `Context::Value`
            // and misreport `E1021`). Non-branch tails delegate per-leaf below.
            if !super::branch::is_branch_expr(expr) {
                self.bridge_symbolic_value(expr, env, return_ty, tp, loop_depth)?;
            }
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
        bridge.infer_with_use(expr, ctx, rm, outer_loc).map(Some)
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
    /// Suggests a collision-free mutable local name for `E1106` help using
    /// the ordinary `Checker::fresh_local_name` implementation.
    pub(super) fn fresh_param_local_name(
        &self,
        name: &str,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> String {
        if let Some(bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) {
            return bridge.fresh_local_name(name);
        }
        let mut names: HashSet<String> = self.functions.keys().cloned().collect();
        if let Some(idx) = self.current_template_idx.get()
            && let Some(function) = self.program.functions.get(idx)
        {
            super::super::flow::collect_names(&function.body, &mut names);
        }
        for frame in env.frames() {
            for (n, _) in frame.log().iter() {
                names.insert(n.clone());
            }
        }
        let base = format!("{name}_mut");
        if !names.contains(&base) {
            return base;
        }
        for number in 2u32.. {
            let candidate = format!("{base}{number}");
            if !names.contains(&candidate) {
                return candidate;
            }
        }
        unreachable!("a fresh local name always exists")
    }

    pub(super) fn bridge_stmt(
        &self,
        stmt: &Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<Option<Type>>, Diagnostic> {
        // `Stmt::Return` always runs in the symbolic precheck walker so the
        // enclosing template's real declared return type (never a placeholder)
        // and `loop_depth` facts are used. When the return type mentions `T`,
        // the bridge's `return_type` is a placeholder `Int`, so no statement
        // subtree containing `return` or `?` may be bridged either.
        if tp.is_empty()
            || matches!(stmt, Stmt::Return { .. })
            || self.stmt_hits_placeholder_return(stmt, return_ty, tp)
        {
            return Ok(None);
        }
        let safe = match stmt {
            Stmt::Let { ty, init, .. } => {
                !ty.is_some_and(|t| type_mentions_param(t, tp))
                    && self.plain_expr_ok(init, env, return_ty, tp)
            }
            Stmt::Assign { name, value, .. } => {
                !self.templates.contains_key(name.as_str())
                    && (!Self::env_has(env, name)
                        || Self::env_get(env, name).is_some_and(|t| !type_mentions_param(t, tp)))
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
            Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => return Ok(None),
        };
        if !safe {
            return Ok(None);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(None);
        };
        let inferred = bridge.statement(stmt)?;
        if let Stmt::Let { ty, init, .. } = stmt {
            if let Some(w) = ty {
                return Ok(Some(Some(*w)));
            }
            return Ok(Some(
                inferred.and_then(|ht| value_htype_to_ast(ht, init.location)),
            ));
        }
        Ok(Some(None))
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
            // Grouping is transparent (REQ-011): `(Option::None)` in a
            // `-> Option<T>` template must take the same non-bridge path as
            // bare `Option::None` so its expected `T` element context is kept.
            if super::branch::is_branch_expr(expr)
                || matches!(strip_parens(expr).kind, ExprKind::Case { .. })
            {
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
            || matches!(strip_parens(expr).kind, ExprKind::Case { .. })
            || self.expr_has_result_case(expr)
        {
            return Ok(false);
        }
        let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
            return Ok(false);
        };
        // Preserve the symbolic parameter context (not `Context::Value`) so
        // non-`T` blocks/branches containing bare `Option::None` keep their
        // `Option` container context instead of failing with `E1021`.
        let checked = bridge.infer_with_use(
            expr,
            Context::SymbolicParam(ResultUse::Consume),
            ResultUse::Consume,
            expr.location,
        )?;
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

/// Strips outer grouping parentheses (`ExprKind::Paren`) transparently.
fn strip_parens(mut expr: &Expr) -> &Expr {
    while let ExprKind::Paren(inner) = &expr.kind {
        expr = inner;
    }
    expr
}
