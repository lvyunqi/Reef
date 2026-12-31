//! Definition-site `Copy`-bound checks for generic template bodies.
//!
//! Split from `generic.rs` so template precheck rules stay in one focused
//! module. Shares `Specializer::infer_template_call` for calls to other
//! generic templates so symbolic `T` consistency matches instantiation.

use super::super::diagnostic::{
    loop_control_outside_loop, non_bool_condition, string_outside_print,
};
use super::super::flow::block_completes;
use super::super::name_diagnostic::undefined_assignment_target;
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

fn bound_concrete_mismatch(location: &Location, expected: Type, found_label: &str) -> Diagnostic {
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
    fn check_template_call_bound(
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
        check_tail: bool,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let mut local = env.clone();
        local.push(HashMap::new());
        for stmt in &block.statements {
            self.check_stmt_bound(stmt, &mut local, return_ty, tp, loop_depth)?;
        }
        if let Some(tail) = &block.tail {
            self.check_expr_bound(tail, &local, return_ty, tp, loop_depth)?;
            if check_tail {
                self.check_return_value_bound(tail, &local, return_ty, tp)?;
                self.check_function_tail_branches(tail, &local, return_ty, tp, loop_depth)?;
            }
        }
        Ok(())
    }

    fn mentions(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> bool {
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
        self.check_expr_bound(init, env, return_ty, tp, loop_depth)?;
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

    fn check_cond_bound(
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
        self.check_expr_bound(cond, env, return_ty, tp, loop_depth)?;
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
        self.check_expr_bound(value, env, return_ty, tp, loop_depth)?;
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
        self.check_expr_bound(v, env, return_ty, tp, loop_depth)?;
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

    pub(super) fn check_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Var { name, name_loc } => {
                self.check_var_reference_bound(name, name_loc, env)?;
            }
            ExprKind::Str(_) => {
                return Err(string_outside_print(expr.location, Context::Value));
            }
            ExprKind::Int(_) | ExprKind::Bool(_) => {}
            ExprKind::Paren(inner) => {
                self.check_expr_bound(inner, env, return_ty, tp, loop_depth)?
            }
            ExprKind::Unary {
                operand, op_loc, ..
            } => {
                self.check_expr_bound(operand, env, return_ty, tp, loop_depth)?;
                if self.mentions(operand, env, return_ty, tp) {
                    return Err(bound_body_op(op_loc, "a unary operator on `T`"));
                }
                self.check_concrete_unary(expr, env, return_ty, tp)?;
            }
            ExprKind::Binary {
                lhs,
                rhs,
                op_loc,
                op,
            } => {
                self.check_expr_bound(lhs, env, return_ty, tp, loop_depth)?;
                self.check_expr_bound(rhs, env, return_ty, tp, loop_depth)?;
                if self.mentions(lhs, env, return_ty, tp) || self.mentions(rhs, env, return_ty, tp)
                {
                    let label = format!("operator `{}` on `T`", op.symbol());
                    return Err(bound_body_op(op_loc, &label));
                }
                self.check_concrete_binary(expr, env, return_ty, tp)?;
            }
            ExprKind::Print { args, kw_loc } => {
                for a in args {
                    if self.is_direct_str(a) {
                        continue;
                    }
                    self.check_expr_bound(a, env, return_ty, tp, loop_depth)?;
                    if self.mentions(a, env, return_ty, tp) {
                        return Err(bound_body_op(kw_loc, "`print` of a `T` value"));
                    }
                    self.check_concrete_print_arg(a, env, return_ty, tp)?;
                }
            }
            ExprKind::Propagate { operand, q_loc } => {
                self.check_expr_bound(operand, env, return_ty, tp, loop_depth)?;
                if self.mentions(operand, env, return_ty, tp) {
                    return Err(bound_body_op(q_loc, "postfix `?` on `T`"));
                }
                self.check_propagate_bound(operand, q_loc, env, return_ty, tp)?;
            }
            ExprKind::Field {
                base,
                name,
                name_loc,
            } => {
                self.check_expr_bound(base, env, return_ty, tp, loop_depth)?;
                if self.mentions(base, env, return_ty, tp) {
                    return Err(bound_body_op(name_loc, "field access on `T`"));
                }
                self.check_concrete_field(base, name, name_loc, env, return_ty, tp)?;
            }
            ExprKind::Case { .. } => self.check_case_bound(expr, env, return_ty, tp, loop_depth)?,
            ExprKind::Construct { .. } | ExprKind::Call { .. } => {
                self.check_construct_or_call_bound(expr, env, return_ty, tp, loop_depth)?;
            }
            ExprKind::If { .. } | ExprKind::Block(_) | ExprKind::Match { .. } => {
                self.check_branch_expr_bound(expr, env, return_ty, tp, loop_depth)?;
            }
        }
        Ok(())
    }

    fn check_case_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Case {
            qualifier,
            qualifier_loc,
            case,
            case_loc,
            value,
            parenthesised,
            open_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        if let Some(v) = value {
            self.check_expr_bound(v, env, return_ty, tp, loop_depth)?;
        }
        self.check_concrete_case_bound(
            expr,
            qualifier.as_deref(),
            case,
            value.as_deref(),
            *parenthesised,
            *open_loc,
            *case_loc,
            *qualifier_loc,
        )?;
        let Some(v) = value else {
            return Ok(());
        };
        let Some(pty) = self.case_payload_target(qualifier.as_deref(), case, tp) else {
            return Ok(());
        };
        if self.mentions(v, env, return_ty, tp) {
            if !type_mentions_param(pty, tp) {
                return Err(bound_concrete_mismatch(&v.location, pty, tp));
            }
            return Ok(());
        }
        if let Some(vt) = self.expr_type(v, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && let Some(d) = self.ast_type_mismatch(v.location, pty, vt)
        {
            return Err(d);
        }
        Ok(())
    }

    /// Runs the ordinary match planner on a template `match` whose
    /// scrutinee type resolves to an `HType` layout without mentioning the
    /// enclosing template's `T`. `Option<T>` scrutinees use `Option`'s
    /// `None`/`Some` shape via a placeholder inner layout only when the
    /// patterns themselves do not rely on inner payload types.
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

    fn case_payload_target(&self, qualifier: Option<&str>, case: &str, tp: &str) -> Option<Type> {
        let q = qualifier?;
        if q == "Option" {
            return (case == "Some").then_some(Type::Record(intern::intern(tp), Location::start()));
        }
        let variant = self.records.variant(q)?;
        let decl = variant.case(case)?;
        decl.payload
            .map(|pty| htype_to_type(pty, Location::start()))
    }

    fn check_branch_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, _) in branches {
                    self.check_cond_bound(cond, env, return_ty, tp, "if", loop_depth)?;
                }
                for (_, b) in branches {
                    self.check_body_bound(b, env, return_ty, tp, false, loop_depth)?;
                }
                if let Some(b) = else_block {
                    self.check_body_bound(b, env, return_ty, tp, false, loop_depth)?;
                }
                let mut tys = Vec::new();
                for (_, b) in branches {
                    if block_completes(b)
                        && let (Some(t), Some(vt)) =
                            (&b.tail, self.block_tail_type(b, env, return_ty, tp))
                    {
                        tys.push((vt, t.location));
                    }
                }
                if let Some(b) = else_block
                    && block_completes(b)
                    && let (Some(t), Some(vt)) =
                        (&b.tail, self.block_tail_type(b, env, return_ty, tp))
                {
                    tys.push((vt, t.location));
                }
                check_types_agree_on_param(&tys, tp)?;
            }
            ExprKind::Block(b) => {
                self.check_body_bound(b, env, return_ty, tp, false, loop_depth)?;
            }
            ExprKind::Match {
                scrutinee,
                arms,
                kw_loc,
                ..
            } => {
                let sty = self.expr_type(scrutinee, env, return_ty, tp);
                if sty.is_some_and(|t| matches!(t, Type::Record(name, _) if name == tp)) {
                    return Err(bound_body_op(kw_loc, "a `match` scrutinee of type `T`"));
                }
                self.check_expr_bound(scrutinee, env, return_ty, tp, loop_depth)?;
                self.check_template_match_patterns(scrutinee, sty, arms, kw_loc, tp)?;
                let mut arm_types = Vec::new();
                for arm in arms {
                    let binding =
                        arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
                    let arm_env = env_with_arm_binding(env, binding);
                    self.check_body_bound(&arm.body, &arm_env, return_ty, tp, false, loop_depth)?;
                    if block_completes(&arm.body)
                        && let (Some(t), Some(vt)) = (
                            &arm.body.tail,
                            self.block_tail_type(&arm.body, &arm_env, return_ty, tp),
                        )
                    {
                        arm_types.push((vt, t.location));
                    }
                }
                check_types_agree_on_param(&arm_types, tp)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn check_construct_or_call_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Construct {
                fields,
                name,
                name_loc,
                ..
            } => {
                for f in fields {
                    self.check_expr_bound(&f.value, env, return_ty, tp, loop_depth)?;
                    if self.mentions(&f.value, env, return_ty, tp)
                        && let Some(rt) = self.records.get(name)
                    {
                        // Field types never contain T; any T value here violates concrete layout.
                        let fty = rt.fields.iter().find(|field| field.name == f.name.as_str());
                        if let Some(field) = fty {
                            let fty = htype_to_type(field.ty, *name_loc);
                            return Err(bound_concrete_mismatch(name_loc, fty, tp));
                        }
                    }
                }
                self.check_concrete_construct(name, fields, name_loc, env, return_ty, tp)?;
            }
            ExprKind::Call { name, args, .. } => {
                for a in args {
                    self.check_expr_bound(a, env, return_ty, tp, loop_depth)?;
                }
                self.check_template_call_bound(expr, env, return_ty, tp)?;
                self.check_plain_call_concrete(expr, env, return_ty, tp)?;
                let callee = self
                    .templates
                    .get(name.as_str())
                    .map(|&idx| (&self.program.functions[idx], true))
                    .or_else(|| {
                        self.functions
                            .get(name.as_str())
                            .map(|&idx| (&self.program.functions[idx], false))
                    });
                if let Some((callee_fn, is_template)) = callee {
                    let callee_tp = if is_template {
                        callee_fn
                            .type_param
                            .as_ref()
                            .map(|t| t.name.as_str())
                            .unwrap_or("")
                    } else {
                        ""
                    };
                    for (i, a) in args.iter().enumerate() {
                        if self.mentions(a, env, return_ty, tp)
                            && let Some(pty) = callee_fn.params.get(i).map(|p| p.ty)
                            && !type_mentions_param(pty, callee_tp)
                        {
                            return Err(bound_concrete_mismatch(&a.location, pty, tp));
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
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
