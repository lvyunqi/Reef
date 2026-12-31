//! Expression-level precheck walk for generic templates.
//!
//! Recursively checks concrete subexpressions of template bodies with the
//! ordinary checker's position `Context` and shared diagnostic builders
//! (`concrete.rs`, `results.rs`, `operator_diagnostic.rs`), while leaving
//! `T`-bound rules to `bound.rs`. Split out of `bound.rs` so the definition
//! site bound rules and the expression walker evolve separately.

use super::super::diagnostic::is_parenthesised;
use super::super::diagnostic::string_outside_print;
use super::super::flow::block_completes;
use super::super::operand_context::required_type;
use super::bound::{bound_body_op, bound_concrete_mismatch, check_types_agree_on_param};
use super::*;

#[derive(Clone, Copy)]
struct IfBodyPos {
    branch_ty: Option<HType>,
    origin: Context,
    statement_like: bool,
}

#[derive(Clone, Copy)]
struct PrintSite<'e> {
    args: &'e [Expr],
    kw_loc: Location,
    ctx: Context,
    parenthesised: bool,
}

fn is_statement_like_ctx(ctx: Context) -> bool {
    matches!(
        ctx,
        Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
    )
}

impl<'a> Specializer<'a> {
    pub(super) fn check_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        // Mirrors `infer_with_use` resetting `parenthesised` at entry and
        // `infer_parenthesised` setting it only for the direct inner chain.
        let parenthesised = self.expr_parenthesised.replace(false);
        match &expr.kind {
            ExprKind::Var { name, name_loc } => {
                self.check_var_reference_bound(name, name_loc, env)?;
            }
            ExprKind::Str(_) => {
                return Err(string_outside_print(expr.location, ctx));
            }
            ExprKind::Int(_) | ExprKind::Bool(_) => {}
            ExprKind::Paren(inner) => {
                self.expr_parenthesised.set(true);
                self.check_expr_bound(inner, env, return_ty, tp, loop_depth, ctx)?
            }
            ExprKind::Unary { .. } => {
                self.check_unary_bound(expr, env, return_ty, tp, ctx, loop_depth)?;
            }
            ExprKind::Binary {
                lhs,
                rhs,
                op_loc,
                op,
            } => {
                let (lctx, rctx) = self.binary_child_contexts(expr, ctx, env, return_ty, tp);
                self.check_expr_bound(lhs, env, return_ty, tp, loop_depth, lctx)?;
                self.check_expr_bound(rhs, env, return_ty, tp, loop_depth, rctx)?;
                if self.mentions(lhs, env, return_ty, tp) || self.mentions(rhs, env, return_ty, tp)
                {
                    let label = format!("operator `{}` on `T`", op.symbol());
                    return Err(bound_body_op(op_loc, &label));
                }
                self.check_concrete_binary(expr, env, return_ty, tp, ctx)?;
            }
            ExprKind::Print { args, kw_loc } => {
                self.check_print_bound(
                    PrintSite {
                        args,
                        kw_loc: *kw_loc,
                        ctx,
                        parenthesised,
                    },
                    env,
                    return_ty,
                    tp,
                    loop_depth,
                )?;
            }
            ExprKind::Propagate { .. } => {
                self.check_propagate_expr_bound(expr, env, return_ty, tp, loop_depth)?;
            }
            ExprKind::Field {
                base,
                name,
                name_loc,
            } => {
                self.check_expr_bound(base, env, return_ty, tp, loop_depth, Context::Value)?;
                if self.mentions(base, env, return_ty, tp) {
                    return Err(bound_body_op(name_loc, "field access on `T`"));
                }
                self.check_concrete_field(base, name, name_loc, env, return_ty, tp)?;
            }
            ExprKind::Case { .. } => {
                self.check_case_bound(expr, env, return_ty, tp, loop_depth, ctx)?;
            }
            ExprKind::Construct { .. } | ExprKind::Call { .. } => {
                self.check_construct_or_call_bound(expr, env, return_ty, tp, loop_depth)?;
            }
            ExprKind::If { .. } | ExprKind::Block(_) | ExprKind::Match { .. } => {
                self.check_branch_expr_bound(expr, env, return_ty, tp, loop_depth, ctx)?;
            }
        }
        self.check_result_exit_bound(expr, ctx, env, return_ty, tp)
    }

    fn check_unary_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        ctx: Context,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Unary {
            operand,
            op_loc,
            op,
        } = &expr.kind
        else {
            return Ok(());
        };
        let wanted = HType::unary_operand(*op);
        let result = HType::unary_result(*op);
        let child_ctx = unary_operand_context(ctx, *op, wanted, result);
        self.check_expr_bound(operand, env, return_ty, tp, loop_depth, child_ctx)?;
        if self.mentions(operand, env, return_ty, tp) {
            return Err(bound_body_op(op_loc, "a unary operator on `T`"));
        }
        self.check_concrete_unary(expr, env, return_ty, tp, ctx)
    }

    fn check_propagate_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Propagate { operand, q_loc } = &expr.kind else {
            return Ok(());
        };
        self.check_expr_bound(
            operand,
            env,
            return_ty,
            tp,
            loop_depth,
            Context::PropagateResult,
        )?;
        if self.mentions(operand, env, return_ty, tp) {
            return Err(bound_body_op(q_loc, "postfix `?` on `T`"));
        }
        self.check_propagate_bound(operand, q_loc, env, return_ty, tp)
    }

    fn check_print_bound(
        &self,
        site: PrintSite<'_>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        for a in site.args {
            if self.is_direct_str(a) {
                continue;
            }
            self.check_expr_bound(a, env, return_ty, tp, loop_depth, Context::Value)?;
            if self.mentions(a, env, return_ty, tp) {
                return Err(bound_body_op(&site.kw_loc, "`print` of a `T` value"));
            }
            self.check_concrete_print_arg(a, env, return_ty, tp)?;
        }
        if !is_statement_like_ctx(site.ctx) {
            return Err(super::super::diagnostic::print_where_value_in(
                &site.kw_loc,
                site.ctx,
                site.parenthesised,
            ));
        }
        Ok(())
    }

    fn concrete_expr_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        let ty = self.expr_type(expr, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        resolve_type_pos(ty, self.records, self.functions, Edition::M2, false).ok()
    }

    fn binary_child_contexts(
        &self,
        expr: &Expr,
        ctx: Context,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> (Context, Context) {
        let ExprKind::Binary { lhs, rhs, op, .. } = &expr.kind else {
            return (ctx, ctx);
        };
        let (lhs, rhs, op) = (lhs.as_ref(), rhs.as_ref(), *op);
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let peer = self.concrete_expr_htype(rhs, env, return_ty, tp);
            let lctx =
                comparison_operand_context(ctx, peer, peer.is_some() && is_parenthesised(rhs));
            let rpeer = self.concrete_expr_htype(lhs, env, return_ty, tp);
            let rctx =
                comparison_operand_context(ctx, rpeer, rpeer.is_some() && is_parenthesised(lhs));
            return (lctx, rctx);
        }
        let result = HType::binary_result(op);
        let wanted = HType::binary_operand_rule(op)
            .exact_type()
            .unwrap_or(HType::Int);
        let child = operand_context(ctx, op, wanted, result);
        (child, child)
    }

    fn check_case_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Case {
            qualifier,
            case,
            value,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        if qualifier.as_deref() == Some("Option") {
            self.check_option_case_bound(expr, env, return_ty, tp, ctx, loop_depth)?;
            return Ok(());
        }
        let pty = self.case_payload_target(qualifier.as_deref(), case, tp);
        if let Some(v) = value {
            let vctx = pty.map_or(Context::Value, |pt| {
                self.expected_pos_context(pt, tp, false)
            });
            self.check_expr_bound(v, env, return_ty, tp, loop_depth, vctx)?;
        }
        self.check_concrete_case_bound(expr)?;
        self.check_result_case_if_qualifier(expr, env, return_ty, tp, ctx)?;
        let Some(v) = value else {
            return Ok(());
        };
        let Some(pty) = pty else {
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

    fn check_result_case_if_qualifier(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Case { qualifier, .. } = &expr.kind else {
            return Ok(());
        };
        if qualifier.as_deref() == Some("Result") {
            return self.check_result_case_bound(expr, env, return_ty, tp, ctx);
        }
        Ok(())
    }

    /// Runs the ordinary match planner on a template `match` whose
    /// scrutinee type resolves to an `HType` layout without mentioning the
    /// enclosing template's `T`. `Option<T>` scrutinees use `Option`'s
    /// `None`/`Some` shape via a placeholder inner layout only when the
    /// patterns themselves do not rely on inner payload types.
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
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::If { .. } => {
                self.check_if_expr_bound(expr, env, return_ty, tp, loop_depth, ctx)
            }
            ExprKind::Block(b) => {
                let mode = if is_statement_like_ctx(ctx) {
                    BlockTail::Discard
                } else {
                    BlockTail::Value(block_value_tail_context(ctx))
                };
                self.check_body_bound(b, env, return_ty, tp, mode, loop_depth)
            }
            ExprKind::Match { .. } => {
                self.check_match_expr_bound(expr, env, return_ty, tp, loop_depth, ctx)
            }
            _ => Ok(()),
        }
    }

    fn check_if_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::If {
            branches,
            else_block,
        } = &expr.kind
        else {
            return Ok(());
        };
        let statement_like = is_statement_like_ctx(ctx);
        for (cond, _) in branches {
            self.check_cond_bound(cond, env, return_ty, tp, "if", loop_depth)?;
        }
        let mut branch_ty = if statement_like {
            None
        } else {
            initial_branch_ty(ctx)
        };
        for (_, body) in branches {
            let pos = IfBodyPos {
                branch_ty,
                origin: ctx,
                statement_like,
            };
            self.check_if_body_bound(body, pos, env, return_ty, tp, loop_depth)?;
            if !statement_like && branch_ty.is_none() && block_completes(body) {
                branch_ty = self.block_tail_htype(body, env, return_ty, tp);
            }
        }
        if let Some(eb) = else_block {
            let pos = IfBodyPos {
                branch_ty,
                origin: ctx,
                statement_like,
            };
            self.check_if_body_bound(eb, pos, env, return_ty, tp, loop_depth)?;
        }
        let mut tys = Vec::new();
        for (_, body) in branches {
            self.push_completing_tail_type(body, env, return_ty, tp, &mut tys);
        }
        if let Some(eb) = else_block {
            self.push_completing_tail_type(eb, env, return_ty, tp, &mut tys);
        }
        check_types_agree_on_param(&tys, tp)
    }

    fn check_if_body_bound(
        &self,
        body: &ast::Block,
        pos: IfBodyPos,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let mode = if pos.statement_like || !block_completes(body) {
            BlockTail::Discard
        } else {
            let tail_ctx = match pos.branch_ty {
                Some(ht) if is_result_type(ht) => {
                    if matches!(pos.origin, Context::Return(_) | Context::Tail(_)) {
                        Context::Tail(ht)
                    } else {
                        Context::Expected(ht)
                    }
                }
                Some(ht) => tail_pos_from_origin(pos.origin, ht),
                None => Context::Value,
            };
            BlockTail::Value(tail_ctx)
        };
        self.check_body_bound(body, env, return_ty, tp, mode, loop_depth)
    }

    fn block_tail_htype(
        &self,
        body: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        let ty = self.block_tail_type(body, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        resolve_type_pos(ty, self.records, self.functions, Edition::M2, true).ok()
    }

    fn push_completing_tail_type(
        &self,
        b: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        out: &mut Vec<(Type, Location)>,
    ) {
        if block_completes(b)
            && let (Some(t), Some(vt)) = (&b.tail, self.block_tail_type(b, env, return_ty, tp))
        {
            out.push((vt, t.location));
        }
    }

    fn check_match_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Match {
            scrutinee,
            arms,
            kw_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        let sty = self.expr_type(scrutinee, env, return_ty, tp);
        if sty.is_some_and(|t| matches!(t, Type::Record(name, _) if name == tp)) {
            return Err(bound_body_op(kw_loc, "a `match` scrutinee of type `T`"));
        }
        self.check_expr_bound(
            scrutinee,
            env,
            return_ty,
            tp,
            loop_depth,
            Context::ConsumeResult,
        )?;
        self.check_template_match_patterns(scrutinee, sty, arms, kw_loc, tp)?;
        let statement_like = is_statement_like_ctx(ctx);
        let mut arm_ty = if statement_like {
            None
        } else {
            initial_branch_ty(ctx)
        };
        let mut arm_types = Vec::new();
        for arm in arms {
            let binding = arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
            let arm_env = env_with_arm_binding(env, binding);
            let pos = IfBodyPos {
                branch_ty: arm_ty,
                origin: ctx,
                statement_like,
            };
            self.check_if_body_bound(&arm.body, pos, &arm_env, return_ty, tp, loop_depth)?;
            if !statement_like && arm_ty.is_none() && block_completes(&arm.body) {
                arm_ty = self.block_tail_htype(&arm.body, &arm_env, return_ty, tp);
            }
            self.push_completing_tail_type(&arm.body, &arm_env, return_ty, tp, &mut arm_types);
        }
        check_types_agree_on_param(&arm_types, tp)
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
                    let fctx = self
                        .records
                        .get(name)
                        .and_then(|rt| rt.fields.iter().find(|field| field.name == f.name.as_str()))
                        .map(|field| Context::Expected(field.ty))
                        .unwrap_or(Context::Value);
                    self.check_expr_bound(&f.value, env, return_ty, tp, loop_depth, fctx)?;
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
                for (i, a) in args.iter().enumerate() {
                    self.check_expr_bound(
                        a,
                        env,
                        return_ty,
                        tp,
                        loop_depth,
                        self.call_arg_context(name, i, tp),
                    )?;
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

    fn call_arg_context(&self, name: &str, i: usize, outer_tp: &str) -> Context {
        let callee = self
            .templates
            .get(name)
            .or_else(|| self.functions.get(name));
        let Some(&idx) = callee else {
            return Context::ConsumeResult;
        };
        let f = &self.program.functions[idx];
        let callee_tp = f.type_param.as_ref().map(|t| t.name.as_str()).unwrap_or("");
        let Some(param) = f.params.get(i) else {
            return Context::ConsumeResult;
        };
        if (!callee_tp.is_empty() && type_mentions_param(param.ty, callee_tp))
            || (!outer_tp.is_empty() && type_mentions_param(param.ty, outer_tp))
        {
            return Context::ConsumeResult;
        }
        self.expected_pos_context(param.ty, outer_tp, false)
    }
}

fn initial_branch_ty(ctx: Context) -> Option<HType> {
    required_type(ctx)
}

fn tail_pos_from_origin(origin: Context, expected: HType) -> Context {
    match origin {
        Context::Return(_) | Context::Tail(_) => Context::Tail(expected),
        _ => Context::Expected(expected),
    }
}

fn block_value_tail_context(ctx: Context) -> Context {
    match required_type(ctx) {
        Some(ht) => tail_pos_from_origin(ctx, ht),
        None => Context::Value,
    }
}
