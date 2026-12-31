//! Definition-site `Copy`-bound checks for generic template bodies.
//!
//! Split from `generic.rs` so template precheck rules stay in one focused
//! module. Shares `Specializer::infer_template_call` for calls to other
//! generic templates so symbolic `T` consistency matches instantiation.

use super::super::diagnostic::{loop_control_outside_loop, non_bool_condition};
use super::super::flow::body_summary;
use super::super::operand_context::required_type;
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
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Call {
            name,
            args,
            callee_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        let Some(&template_idx) = self.templates.get(name.as_str()) else {
            return Ok(());
        };
        let inf = self.infer_template_call(template_idx, *callee_loc, args, env, return_ty, tp)?;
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
        if inf.concrete.is_none() && inf.symbolic.is_none() {
            return Err(cannot_infer(&expr.location, name, tname));
        }
        Ok(())
    }

    /// Checks one generic body against only the declared `Copy` bound.
    pub(super) fn check_body_bound(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        tail_mode: BlockTail,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let mut local = env.clone();
        local.push(HashMap::new());
        for stmt in &block.statements {
            self.check_stmt_bound(stmt, &mut local, return_ty, tp, loop_depth)?;
        }
        if let Some(tail) = &block.tail {
            let tail_ctx = match tail_mode {
                BlockTail::Function => {
                    template_tail_context(self.records, self.functions, return_ty, tp)
                }
                BlockTail::Value(ctx) => ctx,
                BlockTail::Discard => Context::Discarded,
            };
            let res = if matches!(tail_mode, BlockTail::Value(c) if required_type(c).is_none()) {
                self.check_expr_bound(tail, &local, return_ty, tp, loop_depth, tail_ctx)
                    .map_err(Diagnostic::without_repairs)
            } else {
                self.check_expr_bound(tail, &local, return_ty, tp, loop_depth, tail_ctx)
            };
            res?;
            if matches!(tail_mode, BlockTail::Discard) {
                self.check_block_tail_discard_rule(tail, &local, return_ty, tp, loop_depth)?;
            }
            if matches!(tail_mode, BlockTail::Function) && body_summary(block, "").reaches_tail {
                self.check_return_value_bound(tail, &local, return_ty, tp)?;
                self.check_function_tail_branches(tail, &local, return_ty, tp, loop_depth)?;
            }
        }
        Ok(())
    }

    /// Checks an implicitly discarded block tail (`BlockTail::Discard`) for
    /// M2 value-discard rules (`E1131`/`E1112`). Multi-branch tails delegate
    /// to `check_discard_value_branches` for per-branch checks; non-branch
    /// tails are checked directly here.
    fn check_block_tail_discard_rule(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        if is_multi_branch_expr(tail) {
            self.check_discard_value_branches(tail, false, env, return_ty, tp, loop_depth)?;
            return Ok(());
        }
        let mut inner = tail;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(inner.kind, ExprKind::Print { .. })
            || self.expr_is_unit(inner, env, return_ty, tp)
        {
            return Ok(());
        }
        if let Some(d) = self.discard_result_diagnostic(inner, env, return_ty, tp) {
            return Err(d);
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

    fn check_stmt_bound(
        &self,
        stmt: &Stmt,
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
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
                if loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "break"));
                }
            }
            Stmt::Continue { kw_loc } => {
                if loop_depth == 0 {
                    return Err(loop_control_outside_loop(kw_loc, "continue"));
                }
            }
        }
        Ok(())
    }

    fn check_let_bound(
        &self,
        stmt: &Stmt,
        env: &mut Env,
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
        self.check_binding_shadowing(env, name, *name_loc)?;
        let init_ctx = self.let_init_context(*ty, tp);
        self.check_expr_bound(init, env, return_ty, tp, loop_depth, init_ctx)?;
        self.check_let_init_branches(init, *ty, env, return_ty, tp, loop_depth)?;
        if ty.is_none() {
            self.check_let_unit_init(init, env, return_ty, tp)?;
        }
        let init_t = self.expr_type(init, env, return_ty, tp);
        if let Some(want) = ty
            && let Some(it) = init_t
            && (type_mentions_param(*want, tp) || type_mentions_param(it, tp))
            && !same_type(*want, it)
        {
            if !type_mentions_param(*want, tp) {
                return Err(bound_concrete_mismatch(name_loc, *want, tp));
            }
            return Err(bound_concrete_mismatch(name_loc, *want, &it.display()));
        }
        if let Some(want) = ty {
            self.check_concrete_let_init(init, *want, env, return_ty, tp)?;
        }
        let bound_ty = *ty.as_ref().or(init_t.as_ref()).unwrap_or(&Type::Int);
        if let Some(top) = env.last_mut() {
            top.insert(name.clone(), BindingInfo::local(bound_ty, *mutable));
        }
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
        if self.mentions(cond, env, return_ty, tp) {
            let label = if keyword == "if" {
                "an `if` condition on `T`"
            } else {
                "a `while` condition on `T`"
            };
            return Err(bound_body_op(&cond.location, label));
        }
        self.check_expr_bound(cond, env, return_ty, tp, loop_depth, Context::Condition)?;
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
        let Some(ct) = self.expr_type(cond, env, return_ty, tp) else {
            return Ok(());
        };
        if type_mentions_param(ct, tp) {
            return Ok(());
        }
        let Ok(ht) = resolve_type_pos(ct, self.records, self.functions, Edition::M2, false) else {
            return Ok(());
        };
        if ht != HType::Bool {
            return Err(non_bool_condition(cond.location, keyword, ht));
        }
        Ok(())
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
        let value_ctx = Self::env_get(env, name)
            .map(|target| self.expected_pos_context(target, tp, false))
            .unwrap_or(Context::Value);
        self.check_expr_bound(value, env, return_ty, tp, loop_depth, value_ctx)?;
        if let Some(target_ty) = Self::env_get(env, name) {
            self.check_assign_value_branches(value, target_ty, env, return_ty, tp, loop_depth)?;
        }
        let Some(binding) = Self::env_binding(env, name) else {
            self.check_assign_non_binding_target(name, name_loc)?;
            return Ok(());
        };
        let target = binding.ty;
        if !binding.mutable {
            self.check_immutable_assign(name, *name_loc, binding.parameter)?;
        }
        if !type_mentions_param(target, tp)
            && expr_has_single_type(value)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && let Some(d) = self.ast_type_mismatch(value.location, target, vt)
        {
            return Err(d);
        }
        if type_mentions_param(target, tp) && !self.mentions(value, env, return_ty, tp) {
            let vt = self
                .expr_type(value, env, return_ty, tp)
                .unwrap_or(Type::Int);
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
        let ret_ctx = match return_ty {
            None => Context::Return(HType::Unit),
            Some(rt) => self.expected_pos_context(rt, tp, true),
        };
        self.check_expr_bound(v, env, return_ty, tp, loop_depth, ret_ctx)?;
        self.check_return_concrete_value(v, env, return_ty, tp)?;
        self.check_return_value_bound(v, env, return_ty, tp)?;
        self.check_return_operand_branches(v, env, return_ty, tp, loop_depth)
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

    pub(super) fn expected_pos_context(&self, ty: Type, tp: &str, return_pos: bool) -> Context {
        if type_mentions_param(ty, tp) {
            return Context::ConsumeResult;
        }
        let Ok(ht) = resolve_type_pos(ty, self.records, self.functions, Edition::M2, return_pos)
        else {
            return Context::ConsumeResult;
        };
        if return_pos {
            Context::Return(ht)
        } else {
            Context::Expected(ht)
        }
    }

    fn let_init_context(&self, ty: Option<Type>, tp: &str) -> Context {
        match ty {
            None => Context::Init,
            Some(want) if !type_mentions_param(want, tp) => {
                match resolve_type_pos(want, self.records, self.functions, Edition::M2, true) {
                    Ok(ht) => Context::ExpectedInit(ht),
                    Err(_) => Context::ConsumeResult,
                }
            }
            Some(_) => Context::ConsumeResult,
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
        let Ok(ht) = resolve_type_pos(sty, self.records, self.functions, Edition::M2, false) else {
            return Ok(());
        };
        super::super::checker::plan_match_coverage(ht, arms, scrutinee.location, kw_loc)?;
        Ok(())
    }
}

fn is_multi_branch_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_) => true,
        ExprKind::Paren(inner) => is_multi_branch_expr(inner),
        _ => false,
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
                Err(_) => Context::ConsumeResult,
            }
        }
        Some(_) => Context::ConsumeResult,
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
