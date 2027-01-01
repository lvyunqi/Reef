//! Definition-site `Copy`-bound checks for generic template bodies.
//!
//! Split from `generic.rs` so template precheck rules stay in one focused
//! module. Shares `Specializer::infer_template_call` for calls to other
//! generic templates so symbolic `T` consistency matches instantiation.

use super::branch::{PosSpec, is_branch_expr};
use super::*;

pub(super) fn bound_body_op(location: &Location, operation: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type parameter `T` cannot be used with {operation}"),
        "a `T: Copy` parameter guarantees value copy only, not arithmetic, comparison, printing, boolean conditions, patterns or `?`.",
        "use `T` only to copy or return it, or write a separate concrete function for the specific type.".to_string(),
    )
}

pub(super) fn bound_concrete_mismatch(
    location: &Location,
    expected: Type,
    found_label: &str,
) -> Diagnostic {
    let expected_text = expected.display();
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("value of type `{found_label}` (involving type parameter) is used where `{expected_text}` is required"),
        "a `T: Copy` parameter guarantees value copy only, not arithmetic, comparison, printing, boolean conditions, patterns or `?`.",
        "move this operation to a non-generic caller after the generic call returns, or pass a value of the expected concrete type.".to_string(),
    )
}

impl<'a> Specializer<'a> {
    /// Definition-site validation of a call to another generic template.
    pub(super) fn check_template_call_bound(
        &self,
        expr: &Expr,
        scope: (&Env, Option<Type>, &str),
        call_site: (Context, bool),
    ) -> Result<Option<TemplateCallInference>, Diagnostic> {
        let (env, return_ty, tp) = scope;
        let ExprKind::Call {
            name,
            args,
            callee_loc,
            ..
        } = &expr.kind
        else {
            return Ok(None);
        };
        let Some(&template_idx) = self.templates.get(name.as_str()) else {
            return Ok(None);
        };
        let inf = self.infer_template_call(
            template_idx,
            args,
            (env, return_ty, tp),
            (*callee_loc, call_site.0, call_site.1),
        )?;
        let tname = self.program.functions[template_idx]
            .type_param
            .as_ref()
            .map(|t| t.name.as_str())
            .unwrap_or("T");
        if let (Some(concrete), Some(symbolic)) = (inf.concrete, inf.symbolic) {
            // A position fixed to a concrete type cannot also be the caller's T.
            if !same_type(concrete, symbolic) {
                return Err(type_param_disagree(
                    &expr.location,
                    tname,
                    concrete,
                    symbolic,
                ));
            }
        }
        if let Some(concrete) = inf.concrete
            && !is_copy_substitution(concrete, self.records, self.functions)
        {
            return Err(non_copy_substitution(callee_loc, concrete));
        }
        if inf.concrete.is_none() && inf.symbolic.is_none() {
            return Err(cannot_infer(&expr.location, name, tname));
        }
        Ok(Some(inf))
    }

    /// Checks one generic body against only the declared `Copy` bound in a
    /// fresh child scope pushed above `env`.
    pub(super) fn check_body_bound(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        tail_mode: BlockTail,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let local = env.pushed();
        self.check_body_bound_in_scope(&local, block, return_ty, tp, tail_mode, loop_depth)
    }

    /// Runs `check_body_bound` inside `local`, which must already be a freshly
    /// created innermost scope for `block` (used by `match` arms, where the
    /// pattern payload binding and the arm's top-level `let` statements share
    /// one scope in `Checker::match_arm_body` — a second `pushed()` frame would
    /// wrongly treat `Some(x) => { let x = ... }` as nested shadowing instead
    /// of duplicate binding `E1009`).
    pub(super) fn check_body_bound_in_scope(
        &self,
        local: &Env,
        block: &ast::Block,
        return_ty: Option<Type>,
        tp: &str,
        tail_mode: BlockTail,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        for stmt in &block.statements {
            self.check_stmt_bound(stmt, local, return_ty, tp, loop_depth)?;
        }
        if let Some(tail) = &block.tail {
            let tail_reaches = super::super::flow::body_summary(block, "").reaches_tail;
            if matches!(tail_mode, BlockTail::Function) && tail_reaches {
                if self.bridge_return_or_tail(tail, local, return_ty, tp, loop_depth, true)? {
                    self.check_return_value_bound(tail, local, return_ty, tp)?;
                    return Ok(());
                }
            } else if (matches!(tail_mode, BlockTail::Discard) || !tail_reaches)
                && self
                    .bridge_block_discard_tail(tail, local, return_ty, tp, loop_depth)?
                    .is_some()
            {
                return Ok(());
            }
            let ctx = match tail_mode {
                BlockTail::Function if !tail_reaches => Context::Discarded,
                BlockTail::Function => {
                    template_tail_context(self.records, self.functions, return_ty, tp)
                }
                BlockTail::Discard => Context::Discarded,
            };
            let opt_inner = if matches!(tail_mode, BlockTail::Function) {
                outer_opt_inner_ctx(return_ty.and_then(|rt| self.option_inner_ast(rt, tp)))
            } else {
                None
            };
            if ctx == Context::Discarded {
                return self.check_discarded_expr_bound(tail, local, return_ty, tp, loop_depth);
            }
            let spec = PosSpec::from_context(ctx, tail.location).with_opt_inner(opt_inner);
            if is_branch_expr(tail) {
                self.check_branch_pos(tail, spec, local, return_ty, tp, loop_depth)?;
                if matches!(tail_mode, BlockTail::Function) {
                    self.check_return_value_bound(tail, local, return_ty, tp)?;
                }
                return Ok(());
            }
            self.check_expr_bound_opt(tail, local, return_ty, tp, loop_depth, (ctx, opt_inner))?;
            if matches!(tail_mode, BlockTail::Function) {
                self.check_return_concrete_value(tail, local, return_ty, tp, true)?;
                self.check_return_value_bound(tail, local, return_ty, tp)?;
            }
        }
        Ok(())
    }
    /// Mirrors `Checker::discarded`: transparent to parentheses while moving
    /// implicit-discard (`E1112`) and `Result` discard (`E1131`) diagnostics to
    /// the outermost opening parenthesis, and delegating branches in
    /// `Context::Discarded` (statement-like) to the branch walker.
    pub(super) fn check_discarded_expr_bound(
        &self,
        expr: &Expr,
        local: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if let ExprKind::Paren(inner) = &expr.kind {
            return match self.check_discarded_expr_bound(inner, local, return_ty, tp, loop_depth) {
                Ok(()) => Ok(()),
                Err(mut diagnostic) => {
                    if diagnostic.code == codes::E1112 || diagnostic.code == codes::E1131 {
                        diagnostic.location = expr.location;
                    }
                    Err(diagnostic)
                }
            };
        }
        if is_branch_expr(expr) {
            let spec = PosSpec::from_context(Context::Discarded, expr.location);
            return self
                .check_branch_pos(expr, spec, local, return_ty, tp, loop_depth)
                .map(|_| ());
        }
        self.check_discarded_tail_nonbranch(expr, local, return_ty, tp, loop_depth)
    }

    pub(super) fn check_discarded_tail_nonbranch(
        &self,
        tail: &Expr,
        local: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let mut inner = tail;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if let ExprKind::Print { .. } = &inner.kind {
            return self.check_expr_bound(
                inner,
                local,
                return_ty,
                tp,
                loop_depth,
                Context::Expected(HType::Unit),
            );
        }
        self.check_expr_bound(tail, local, return_ty, tp, loop_depth, Context::Discarded)?;
        if let Some(ht) = self.tail_concrete_htype(tail, local, return_ty, tp)
            && ht != HType::Unit
            && !is_result_type(ht)
        {
            let rt_hint = return_ty
                .filter(|rt| !type_mentions_param(*rt, tp))
                .and_then(|rt| {
                    resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
                });
            return Err(super::super::diagnostic::discarded_value_with_return_hint(
                tail.location,
                ht,
                rt_hint,
            ));
        }
        // Symbolic `T` or `Option<T>` values can never substitute for `()`
        // under `T: Copy`, so discarding them implicitly is always `E1112`.
        // `tail_concrete_htype` returns `None` for them; handle them via the
        // real symbolic type label instead of skipping until instantiation.
        if let Some(itt) = self.expr_type(tail, local, return_ty, tp)
            && type_mentions_param(itt, tp)
        {
            let can_return =
                return_ty.is_some_and(|rt| type_mentions_param(rt, tp) && same_type(rt, itt));
            return Err(super::super::diagnostic::discarded_symbolic_value(
                tail.location,
                &itt.display(),
                can_return,
            ));
        }
        // An `Option::Some(...)` whose payload never completes normally (for
        // example `Option::Some({ return tv; })` or `Option::Some({ loop {} })`)
        // is still a non-unit `Option` value once inner payload checks pass:
        // `expr_state` classifies the never-completing payload as `Pending`, so
        // `expr_type` is `None` above. Mirror `Checker::check_option_case` +
        // `Checker::discarded` by reporting `E1112` on the `Option` container.
        if self.expr_type(tail, local, return_ty, tp).is_none()
            && let ExprKind::Case {
                qualifier,
                case,
                value: Some(_),
                ..
            } = &inner.kind
            && qualifier.as_deref().unwrap_or("Option") == "Option"
            && case == "Some"
        {
            let found = HType::Variant(self.records.option(HType::Int));
            let rt_hint = return_ty
                .filter(|rt| !type_mentions_param(*rt, tp))
                .and_then(|rt| {
                    resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
                });
            return Err(super::super::diagnostic::discarded_value_with_return_hint(
                tail.location,
                found,
                rt_hint,
            ));
        }
        Ok(())
    }

    pub(super) fn mentions(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> bool {
        self.expr_type(expr, env, return_ty, tp)
            .is_some_and(|t| type_mentions_param(t, tp))
    }

    pub(super) fn check_stmt_bound(
        &self,
        stmt: &Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if let Stmt::Let { name, name_loc, .. } = stmt {
            // Shadowing is a name-scope rule independent of types: check it
            // before any bridge delegation so `T`-typed parameters and locals
            // cannot be hidden from the ordinary checker.
            self.check_binding_shadowing(env, name, *name_loc)?;
        }
        if let Some(let_ty) = self.bridge_stmt(stmt, env, return_ty, tp, loop_depth)? {
            if let Stmt::Let { name, mutable, .. } = stmt {
                env.insert_last(name.clone(), BindingInfo::typed(let_ty, *mutable));
            }
            return Ok(());
        }
        match stmt {
            Stmt::Let { .. } => {
                self.check_let_bound(stmt, env, return_ty, tp, loop_depth)?;
            }
            Stmt::Assign { .. } => {
                self.check_assign_bound(stmt, env, return_ty, tp, loop_depth)?;
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                self.check_stmt_if_bound(
                    branches,
                    else_block.as_ref(),
                    env,
                    return_ty,
                    tp,
                    loop_depth,
                )?;
            }
            Stmt::While { cond, body } => {
                self.check_cond_bound(cond, env, return_ty, tp, "while", loop_depth)?;
                self.check_discard_block(body, env, return_ty, tp, loop_depth + 1)?;
            }
            Stmt::Loop { body } => {
                self.check_discard_block(body, env, return_ty, tp, loop_depth + 1)?;
            }
            Stmt::Block(body) => {
                self.check_discard_block(body, env, return_ty, tp, loop_depth)?;
            }
            Stmt::Return { value, kw_loc } => {
                self.check_return_bound(value.as_ref(), kw_loc, env, return_ty, tp, loop_depth)?;
            }
            Stmt::Discard { expr, .. } => {
                self.check_discard_stmt(expr, env, return_ty, tp, loop_depth)?;
            }
            Stmt::Expr { expr } => {
                self.check_implicit_discard_stmt(expr, env, return_ty, tp, loop_depth)?;
            }
            Stmt::Break { kw_loc } => {
                super::super::checker::stmts::check_loop_control(kw_loc, "break", loop_depth > 0)?;
            }
            Stmt::Continue { kw_loc } => {
                super::super::checker::stmts::check_loop_control(
                    kw_loc,
                    "continue",
                    loop_depth > 0,
                )?;
            }
        }
        Ok(())
    }

    fn check_let_bound(
        &self,
        stmt: &Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let Stmt::Let {
            name,
            name_loc,
            mutable,
            ty,
            init,
            ..
        } = stmt
        else {
            return Ok(());
        };
        if let Some(want) = ty {
            // Mirror `Checker::let_statement` ordering (after `E1009` shadow
            // checks, before initializer checks): a `let` annotation is
            // resolved in non-return position (`is_return = false`), so an
            // unknown record (`E1011`), bare `Result`, or `Result<T, E>`
            // stored in `let` (`E1130`) is always reported on the annotation
            // itself — never skipped just because `init` mentions `T`.
            let check_ty = if type_mentions_param(*want, tp) {
                // Replace `T` with a concrete `Int` stand-in purely to check
                // annotation shape; `let` never allows `Result` regardless of
                // `T`, and `Option` never allows a `Result` element.
                subst_type(*want, tp, Type::Int)
            } else {
                *want
            };
            super::super::resolve_type(check_ty, self.records, self.functions, Edition::M2)?;
        }
        if let Some(want) = ty
            && self.bridge_let_init(name, init, *want, (env, return_ty, tp, loop_depth))?
        {
            env.insert_last(name.clone(), BindingInfo::local(*want, *mutable));
            return Ok(());
        }
        let init_ctx = self.let_init_context(*ty, tp);
        let opt_inner = outer_opt_inner_ctx(ty.and_then(|want| self.option_inner_ast(want, tp)));
        self.check_expr_bound_opt(init, env, return_ty, tp, loop_depth, (init_ctx, opt_inner))?;
        self.check_let_unit_init(init, *ty, env, return_ty, tp)?;
        // An annotated `let` keeps its annotation as the bound type and never
        // substitutes a `Never` initializer with `Int` when checking against
        // `T` (a `Never` initializer adapts to the expected type). Still keep
        // the initializer's real inferred type for the annotation fit checks
        // below so `let y: T = 0;` / `let y: Int = x;` are rejected. Unannotated
        // `let` uses `Context::Init` fallback (`Int` for `Never`) for the binding.
        let state = self.expr_state(init, env, return_ty, tp);
        let init_t = state.ast_type();
        let bound_ty = match ty {
            Some(want) => Some(*want),
            None => self.unannotated_init_type_from_state(state),
        };
        if let (Some(want), Some(it)) = (ty, init_t)
            && (type_mentions_param(*want, tp) || type_mentions_param(it, tp))
            && !same_type(*want, it)
        {
            if !type_mentions_param(*want, tp) {
                return Err(bound_concrete_mismatch(name_loc, *want, tp));
            }
            return Err(bound_concrete_mismatch(name_loc, *want, &it.display()));
        }
        if let Some(want) = ty
            && !type_mentions_param(*want, tp)
            && !super::branch::is_branch_expr(init)
            && let Ok(want_ht) =
                resolve_type_pos(*want, self.records, self.functions, Edition::M2, false)
        {
            let found_ht = self
                .tail_concrete_htype(init, env, return_ty, tp)
                .or_else(|| {
                    self.expr_type(init, env, return_ty, tp).and_then(|t| {
                        resolve_type_pos(t, self.records, self.functions, Edition::M2, false).ok()
                    })
                });
            if let Some(found_ht) = found_ht
                && found_ht != HType::Unit
                && !is_result_type(found_ht)
                && found_ht != want_ht
            {
                return Err(self.let_init_mismatch_diagnostic(
                    name, init, want_ht, found_ht, env, return_ty, tp,
                ));
            }
        }
        env.insert_last(name.clone(), BindingInfo::typed(bound_ty, *mutable));
        Ok(())
    }

    pub(super) fn check_cond_bound(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        keyword: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if self
            .bridge_condition(cond, env, return_ty, tp, loop_depth, keyword)?
            .is_some()
        {
            return Ok(());
        }
        // Mirror `Checker::condition` and precheck's own unary/binary/`?`
        // walkers: check the condition expression's own subexpressions first
        // (`E1001`, `E1103`, operand errors), then apply the `Copy`-bound rule
        // forbidding `T` in a condition. Previously `if id_g(t, missing)` or
        // `if t && missing` reported `E1137` before noticing `missing` (`E1001`),
        // hiding inner errors that a plain `t: Bool` function reports first.
        let mut inner_cond = cond;
        let mut wrapped = false;
        while let ExprKind::Paren(next) = &inner_cond.kind {
            wrapped = true;
            inner_cond = next;
        }
        if let ExprKind::Print { kw_loc, args } = &inner_cond.kind {
            self.check_print_args_bound(
                super::expr::PrintSite {
                    args,
                    kw_loc: *kw_loc,
                    ctx: Context::Condition,
                    parenthesised: wrapped,
                },
                (env, return_ty, tp, loop_depth),
            )?;
            return Err(super::super::diagnostic::print_where_value_in(
                *kw_loc,
                Context::Condition,
                wrapped,
            ));
        }
        self.check_expr_bound(cond, env, return_ty, tp, loop_depth, Context::Condition)?;
        if self.mentions(cond, env, return_ty, tp) {
            let label = if keyword == "if" {
                "an `if` condition on `T`"
            } else {
                "a `while` condition on `T`"
            };
            return Err(bound_body_op(&cond.location, label));
        }
        self.check_concrete_cond_type(cond, env, return_ty, tp, keyword)
    }

    fn check_concrete_cond_type(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        keyword: &str,
    ) -> Result<(), Diagnostic> {
        let ht_opt = match self.expr_type(cond, env, return_ty, tp) {
            Some(ct) if !type_mentions_param(ct, tp) => {
                resolve_type_pos(ct, self.records, self.functions, Edition::M2, true).ok()
            }
            _ => self.tail_concrete_htype(cond, env, return_ty, tp),
        };
        let Some(ht) = ht_opt else {
            return Ok(());
        };
        super::super::checker::stmts::check_condition_htype(cond.location, keyword, ht)
    }

    fn check_assign_bound(
        &self,
        stmt: &Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let Stmt::Assign {
            name,
            name_loc,
            value,
        } = stmt
        else {
            return Ok(());
        };
        // Mirror `Checker::assign_statement`: resolve the assignment target
        // and check its mutability before looking at the right-hand side.
        // An immutable parameter reports `E1106` even when `value` mentions
        // `T` or contains its own error, and suggests a collision-free local.
        let Some(binding) = Self::env_binding(env, name) else {
            self.check_assign_non_binding_target(name, name_loc)?;
            return Ok(());
        };
        if !binding.mutable {
            self.check_immutable_assign(name, *name_loc, binding.parameter, || {
                self.fresh_param_local_name(name, env, return_ty, tp, loop_depth)
            })?;
        }
        let target_ty = binding.ty;
        let value_ctx = target_ty
            .map(|target| self.expected_pos_context(target, tp, false))
            .unwrap_or(Context::Value);
        let opt_inner =
            outer_opt_inner_ctx(target_ty.and_then(|target| self.option_inner_ast(target, tp)));
        self.check_expr_bound_opt(
            value,
            env,
            return_ty,
            tp,
            loop_depth,
            (value_ctx, opt_inner),
        )?;
        let unit_ctx = target_ty
            .and_then(|t| {
                resolve_type_pos(t, self.records, self.functions, Edition::M2, false).ok()
            })
            .map_or(Context::Value, Context::Expected);
        if let Some(d) = self.unit_in_value_pos(value, unit_ctx, env, return_ty, tp) {
            return Err(d);
        }
        if self.tail_concrete_htype(value, env, return_ty, tp) == Some(HType::Unit) {
            return Err(super::super::diagnostic::unit_where_value_parenthesised(
                value.location,
                Context::Value,
                value,
            ));
        }
        let Some(target) = target_ty else {
            return Ok(());
        };
        if !type_mentions_param(target, tp)
            && expr_has_single_type(value)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && let Some(d) = self.ast_type_mismatch(value.location, target, vt)
        {
            return Err(d);
        }
        if type_mentions_param(target, tp) && !self.mentions(value, env, return_ty, tp) {
            // Route by explicit type state rather than substituting `Int`:
            // `Never` takes the target type (like `Checker::expected` on a
            // diverging block), `Pending` (`Option::None`) takes the target
            // `Option<...>` element type (and is checked at instantiation),
            // and `Unit` has already been rejected above by `unit_in_value_pos`.
            let vstate = self.expr_state(value, env, return_ty, tp);
            let Some(vt) = vstate.ast_type() else {
                return Ok(());
            };
            return Err(bound_concrete_mismatch(name_loc, target, &vt.display()));
        }
        if !type_mentions_param(target, tp) && self.mentions(value, env, return_ty, tp) {
            return Err(bound_concrete_mismatch(name_loc, target, tp));
        }
        if type_mentions_param(target, tp)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && type_mentions_param(vt, tp)
            && !same_type(target, vt)
        {
            return Err(bound_concrete_mismatch(name_loc, target, &vt.display()));
        }
        Ok(())
    }

    fn check_return_bound(
        &self,
        value: Option<&Expr>,
        kw_loc: &Location,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let Some(v) = value else {
            return self.check_bare_return_bound(kw_loc, return_ty, tp);
        };
        if self.bridge_return_or_tail(v, env, return_ty, tp, loop_depth, false)? {
            self.check_return_value_bound(v, env, return_ty, tp)?;
            return Ok(());
        }
        let ret_ctx = match return_ty {
            None => Context::Return(HType::Unit),
            Some(rt) => self.expected_pos_context(rt, tp, true),
        };
        let opt_inner = outer_opt_inner_ctx(return_ty.and_then(|rt| self.option_inner_ast(rt, tp)));
        if super::branch::is_branch_expr(v) {
            let spec = PosSpec {
                ctx: ret_ctx,
                rmode: super::super::checker::result_mode_for_context(ret_ctx),
                outer_loc: v.location,
                opt_inner,
            };
            let branch_ht = self.check_branch_pos(v, spec, env, return_ty, tp, loop_depth)?;
            self.check_return_value_bound(v, env, return_ty, tp)?;
            if return_ty.is_none()
                && !self.mentions(v, env, return_ty, tp)
                && let Some(ht) = branch_ht
                && ht != HType::Unit
                && !is_result_type(ht)
            {
                return Err(super::super::diagnostic::type_mismatch_in_unit_return(
                    v.location, ht,
                ));
            }
            return Ok(());
        }
        self.check_expr_bound_opt(v, env, return_ty, tp, loop_depth, (ret_ctx, opt_inner))?;
        self.check_return_concrete_value(v, env, return_ty, tp, false)?;
        self.check_return_value_bound(v, env, return_ty, tp)?;
        Ok(())
    }

    fn check_return_value_bound(
        &self,
        value: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if !tp.is_empty() && self.mentions(value, env, return_ty, tp) {
            return match return_ty {
                Some(rt) if !type_mentions_param(rt, tp) => {
                    Err(bound_concrete_mismatch(&value.location, rt, tp))
                }
                None => Err(bound_body_op(
                    &value.location,
                    "a `T` value returned from a function returning no value",
                )),
                Some(rt) => {
                    if let Some(vt) = self.expr_type(value, env, return_ty, tp)
                        && !same_type(vt, rt)
                    {
                        return Err(bound_concrete_mismatch(&value.location, rt, &vt.display()));
                    }
                    Ok(())
                }
            };
        }
        let Some(rt) = return_ty else {
            return Ok(());
        };
        if type_mentions_param(rt, tp)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && !same_type(vt, rt)
        {
            return Err(bound_concrete_mismatch(&value.location, rt, &vt.display()));
        }
        if !type_mentions_param(rt, tp)
            && expr_has_single_type(value)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && let Some(d) = self.ast_type_mismatch(value.location, rt, vt)
        {
            return Err(d);
        }
        Ok(())
    }

    pub(super) fn option_inner_ast(&self, ty: Type, _tp: &str) -> Option<Type> {
        match ty {
            Type::Option(inner, _) => Some(*inner),
            _ => None,
        }
    }

    pub(super) fn expected_pos_context(&self, ty: Type, tp: &str, return_pos: bool) -> Context {
        if type_mentions_param(ty, tp) {
            let rmode = if return_pos {
                ResultUse::Discard
            } else {
                ResultUse::Store
            };
            return Context::SymbolicParam(rmode);
        }
        match resolve_type_pos(ty, self.records, self.functions, Edition::M2, return_pos) {
            Ok(ht) if return_pos => Context::Return(ht),
            Ok(ht) => Context::Expected(ht),
            Err(_) => Context::SymbolicParam(ResultUse::Store),
        }
    }

    /// Builds the `E1101` diagnostic for an annotated `let` initializer whose
    /// concrete type differs from its non-`T` annotation, sharing
    /// `Checker::let_init_use_mismatch` use analysis. `T`-typed or
    /// unknown bindings in `VisibleScope` carry `None` (never a placeholder
    /// `Int`), and a `T`-dependent return type omits `return_hint`.
    #[allow(clippy::too_many_arguments)]
    fn let_init_mismatch_diagnostic(
        &self,
        name: &str,
        init: &Expr,
        want: HType,
        found: HType,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Diagnostic {
        use super::super::binding_use::UseLookup;
        use super::super::checker::let_init::{LetInitMismatchSite, let_init_use_mismatch_for};
        use super::super::diagnostic::type_mismatch;
        use super::super::scope::VisibleScope;
        let mut pairs = Vec::new();
        for frame in env.frames() {
            for (bname, binfo) in frame.log().iter() {
                let ht = binfo
                    .ty
                    .filter(|t| !type_mentions_param(*t, tp))
                    .and_then(|t| {
                        resolve_type_pos(t, self.records, self.functions, Edition::M2, false).ok()
                    })
                    .filter(|h| *h != HType::Unit);
                pairs.push((bname.clone(), ht));
            }
        }
        let scope = VisibleScope::from_bindings(pairs);
        let return_hint = return_ty
            .filter(|rt| !type_mentions_param(*rt, tp))
            .and_then(|rt| {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
            });
        if let Some(idx) = self.current_template_idx.get()
            && let Some(d) = let_init_use_mismatch_for(
                UseLookup {
                    functions: self.functions,
                    program: self.program,
                    records: self.records,
                    type_param: Some(tp),
                },
                &LetInitMismatchSite {
                    body: &self.program.functions[idx].body,
                    scope: &scope,
                    return_hint,
                    name,
                    init,
                    expected: want,
                    found,
                    location: init.location,
                },
            )
        {
            return d;
        }
        type_mismatch(init.location, want, found)
    }

    fn let_init_context(&self, ty: Option<Type>, tp: &str) -> Context {
        match ty {
            None => Context::Init,
            Some(want) if !type_mentions_param(want, tp) => {
                match resolve_type_pos(want, self.records, self.functions, Edition::M2, false) {
                    Ok(ht) => Context::ExpectedInit(ht),
                    Err(_) => Context::Init,
                }
            }
            Some(_) => Context::SymbolicParam(ResultUse::Store),
        }
    }

    pub(super) fn check_template_match_patterns(
        &self,
        scrutinee: &Expr,
        sty: Option<Type>,
        arms: &[ast::MatchArm],
        kw_loc: &Location,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(sty) = sty else {
            return Ok(());
        };
        if type_mentions_param(sty, tp) {
            // Option<T> still has the fixed container tag set None/Some, so
            // pattern tags, shapes and coverage are decidable with an Int
            // inner placeholder (payload bindings inside arm bodies are
            // resolved symbolically through `arm_pattern_binding`).
            if let Type::Option(_, loc) = sty {
                let opt_ty = Type::Option(intern::intern_ast_type(Type::Int), loc);
                if let Ok(ht) =
                    resolve_type_pos(opt_ty, self.records, self.functions, Edition::M2, false)
                {
                    super::super::checker::plan_match_coverage(
                        ht,
                        arms,
                        scrutinee.location,
                        kw_loc,
                    )?;
                }
            }
            return Ok(());
        }
        let Ok(ht) = resolve_type_pos(sty, self.records, self.functions, Edition::M2, true) else {
            return Ok(());
        };
        super::super::checker::plan_match_coverage(ht, arms, scrutinee.location, kw_loc)?;
        Ok(())
    }
}

pub(super) fn template_tail_context(
    records: &RecordTable,
    functions: &HashMap<String, usize>,
    return_ty: Option<Type>,
    tp: &str,
) -> Context {
    match return_ty {
        None => Context::Expected(HType::Unit),
        Some(rt) if !type_mentions_param(rt, tp) => {
            match resolve_type_pos(rt, records, functions, Edition::M2, true) {
                Ok(ht) => Context::Tail(ht),
                Err(_) => Context::SymbolicParam(ResultUse::Discard),
            }
        }
        Some(_) => Context::SymbolicParam(ResultUse::Discard),
    }
}

pub(super) fn check_types_agree_on_param(
    tys: &[(Type, Location)],
    tp: &str,
) -> Result<(), Diagnostic> {
    if tp.is_empty() {
        return Ok(());
    }
    let Some((first, _)) = tys.first() else {
        return Ok(());
    };
    for (vt, loc) in &tys[1..] {
        if same_type(*first, *vt) {
            continue;
        }
        let first_has = type_mentions_param(*first, tp);
        let vt_has = type_mentions_param(*vt, tp);
        if !first_has && !vt_has {
            continue;
        }
        if !first_has {
            return Err(bound_concrete_mismatch(loc, *first, tp));
        }
        if !vt_has {
            return Err(bound_concrete_mismatch(loc, *vt, tp));
        }
        return Err(bound_concrete_mismatch(loc, *first, &vt.display()));
    }
    Ok(())
}

fn expr_has_single_type(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } => false,
        ExprKind::Paren(inner) => expr_has_single_type(inner),
        _ => true,
    }
}
