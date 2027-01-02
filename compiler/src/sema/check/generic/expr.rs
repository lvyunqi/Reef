//! Expression-level precheck walk for generic templates.
//!
//! Recursively checks concrete subexpressions of template bodies with the
//! ordinary checker's position `Context` and shared diagnostic builders
//! (`concrete.rs`, `results.rs`, `operator_diagnostic.rs`), while leaving
//! `T`-bound rules to `bound.rs`. Split out of `bound.rs` so the definition
//! site bound rules and the expression walker evolve separately.

use super::super::checker::result_mode_for_context as result_mode_for_ctx;
use super::super::diagnostic::is_parenthesised;
use super::super::diagnostic::string_outside_print;
use super::super::record_diagnostic::missing_fields;
use super::bound::{bound_body_op, bound_concrete_mismatch};
use super::branch::PosSpec;
use super::subst::value_htype_to_ast;
use super::*;

#[derive(Clone, Copy)]
pub(super) struct PrintSite<'e> {
    pub(super) args: &'e [Expr],
    pub(super) kw_loc: Location,
    pub(super) ctx: Context,
    pub(super) parenthesised: bool,
}

type BoundPos = ((Context, Option<ResultUse>), Option<OptInnerCtx>);

fn is_statement_like_ctx(ctx: Context) -> bool {
    matches!(
        ctx,
        Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
    )
}

fn defer_symbolic_arg_to_inference(
    code: &str,
    param_ty: Type,
    callee_tp: &str,
    can_defer: bool,
) -> bool {
    if !can_defer {
        return false;
    }
    if code == codes::E1021 {
        return true;
    }
    type_mentions_param(param_ty, callee_tp)
        && matches!(
            code,
            codes::E1105 | codes::E1111 | codes::E1130 | codes::E1131 | codes::E1135
        )
}

#[cfg(test)]
std::thread_local! {
    static GENERIC_EXPR_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_generic_expr_visits() {
    GENERIC_EXPR_VISITS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn generic_expr_visits() -> usize {
    GENERIC_EXPR_VISITS.with(|c| c.get())
}

/// Counts semantic expression-walk entries during template precheck. A
/// linear check visits each call node once per nested level; exponential
/// re-walking shows up as `2^depth` visits.
#[cfg(test)]
fn note_generic_expr_visit() {
    GENERIC_EXPR_VISITS.with(|c| c.set(c.get() + 1));
}

#[cfg(not(test))]
fn note_generic_expr_visit() {}

/// RAII guard marking a post-inference argument constraint recheck walk.
/// Restores the previous flag value on every exit path (including `?`).
struct PostInferenceRecheckGuard<'a> {
    flag: &'a std::cell::Cell<bool>,
    prev: bool,
}

impl Drop for PostInferenceRecheckGuard<'_> {
    fn drop(&mut self) {
        self.flag.set(self.prev);
    }
}

impl<'a> Specializer<'a> {
    fn enter_post_inference_recheck(&self) -> PostInferenceRecheckGuard<'_> {
        let flag = &self.in_post_inference_recheck;
        let prev = flag.replace(true);
        PostInferenceRecheckGuard { flag, prev }
    }

    pub(super) fn check_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound_rmode_opt(expr, env, return_ty, tp, loop_depth, ((ctx, None), None))
    }

    pub(super) fn check_expr_bound_opt(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        pos: (Context, Option<OptInnerCtx>),
    ) -> Result<(), Diagnostic> {
        let (ctx, opt_inner) = pos;
        self.check_expr_bound_rmode_opt(
            expr,
            env,
            return_ty,
            tp,
            loop_depth,
            ((ctx, None), opt_inner),
        )
    }

    pub(super) fn check_expr_bound_rmode(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        pos: (Context, Option<ResultUse>),
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound_rmode_opt(expr, env, return_ty, tp, loop_depth, (pos, None))
    }

    pub(super) fn check_expr_bound_rmode_opt(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        pos: BoundPos,
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound_at_outer(expr, env, return_ty, tp, loop_depth, (pos, expr.location))
    }

    /// Walks `expr` with an explicit `outer_loc` (the outermost result-producing
    /// position's start location) for `Result` exit diagnostics (`E1130`/`E1131`).
    /// Mirrors `Checker::infer_with_use`: position boundaries pass `expr.location`,
    /// while transparent forwarders (parentheses and continuing branch tails)
    /// pass the enclosing `outer_loc` down unchanged.
    pub(super) fn check_expr_bound_at_outer(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        pos: (BoundPos, Location),
    ) -> Result<(), Diagnostic> {
        let ((ctx, rmode_override), opt_inner) = pos.0;
        let outer_loc = pos.1;
        if let Some(ht) = self.bridge_expr_rmode(
            expr,
            env,
            return_ty,
            tp,
            (loop_depth, ctx, rmode_override, opt_inner),
            outer_loc,
        )? {
            let _ = ht;
            return Ok(());
        }

        let bctx = BoundExprCtx {
            ctx,
            parenthesised: false,
            rmode: rmode_override.unwrap_or_else(|| result_mode_for_ctx(ctx)),
            opt_inner,
            outer_loc,
        };
        self.check_expr_inner(expr, env, return_ty, tp, loop_depth, bctx)
    }

    fn check_expr_inner(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        mut bctx: BoundExprCtx,
    ) -> Result<(), Diagnostic> {
        note_generic_expr_visit();
        let ctx = bctx.ctx;
        let parenthesised = bctx.parenthesised;
        bctx.parenthesised = false;
        match &expr.kind {
            ExprKind::Var { name, name_loc } => {
                self.check_var_reference_bound(name, name_loc, env, (ctx, parenthesised))?;
            }
            ExprKind::Str(_) => {
                return Err(string_outside_print(expr.location, ctx));
            }
            ExprKind::Int(_) | ExprKind::Bool(_) => {}
            ExprKind::Paren(inner) => {
                let inner_bctx = BoundExprCtx {
                    parenthesised: true,
                    ..bctx
                };
                self.check_expr_inner(inner, env, return_ty, tp, loop_depth, inner_bctx)?
            }
            ExprKind::Unary { .. } => {
                self.check_unary_bound(expr, env, return_ty, tp, ctx, loop_depth)?;
            }
            ExprKind::Binary { .. } => {
                self.check_binary_bound(expr, env, return_ty, tp, loop_depth, ctx)?;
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
                self.check_field_bound(base, name, name_loc, (env, return_ty, tp, loop_depth))?;
            }
            ExprKind::Case { .. } => {
                self.check_case_bound(expr, env, return_ty, tp, loop_depth, bctx)?;
            }
            ExprKind::Construct { .. } | ExprKind::Call { .. } => {
                self.check_construct_or_call_bound(
                    expr,
                    env,
                    return_ty,
                    tp,
                    (loop_depth, ctx, parenthesised),
                )?;
            }
            ExprKind::If { .. } | ExprKind::Block(_) | ExprKind::Match { .. } => {
                self.check_branch_pos(
                    expr,
                    PosSpec::from_context(ctx, bctx.outer_loc).with_opt_inner(bctx.opt_inner),
                    env,
                    return_ty,
                    tp,
                    loop_depth,
                )?;
                return Ok(());
            }
        }
        self.check_result_exit_bound(expr, env, return_ty, tp, bctx)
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
        let oht = self.check_operand_htype(operand, env, return_ty, tp, (loop_depth, child_ctx))?;
        if self.mentions(operand, env, return_ty, tp) {
            return Err(bound_body_op(op_loc, "a unary operator on `T`"));
        }
        if let Some(oht) = oht {
            self.check_concrete_unary_htype(expr, oht, ctx)?;
        }
        Ok(())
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
        let operand_ht = self.check_operand_htype(
            operand,
            env,
            return_ty,
            tp,
            (loop_depth, Context::PropagateResult),
        )?;
        if self.mentions(operand, env, return_ty, tp) {
            return Err(bound_body_op(q_loc, "postfix `?` on `T`"));
        }
        self.check_propagate_htype(operand_ht, *q_loc, return_ty, tp)
    }

    fn check_print_bound(
        &self,
        site: PrintSite<'_>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        self.check_print_args_bound(site, (env, return_ty, tp, loop_depth))?;
        if !is_statement_like_ctx(site.ctx) {
            return Err(super::super::diagnostic::print_where_value_in(
                site.kw_loc,
                site.ctx,
                site.parenthesised,
            ));
        }
        Ok(())
    }

    /// Checks `print` arguments in order. When `site.ctx` is `Context::Condition`,
    /// argument errors are wrapped with the shared `print_condition_arg_error`
    /// step, mirroring `Checker::condition` and `Checker::print_arguments`.
    pub(super) fn check_print_args_bound(
        &self,
        site: PrintSite<'_>,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        for a in site.args {
            let r = self.check_one_print_arg(a, site.kw_loc, (env, return_ty, tp, loop_depth));
            if let Err(d) = r {
                if site.ctx == Context::Condition {
                    return Err(super::super::diagnostic::print_condition_arg_error(
                        d,
                        site.parenthesised,
                    ));
                }
                return Err(d);
            }
        }
        Ok(())
    }

    fn check_one_print_arg(
        &self,
        a: &Expr,
        kw_loc: Location,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        if self.is_direct_str(a) {
            return Ok(());
        }
        self.check_print_result_arg(a, env, return_ty, tp)?;
        let aht = self.check_operand_htype(a, env, return_ty, tp, (loop_depth, Context::Value))?;
        if self.mentions(a, env, return_ty, tp) {
            return Err(bound_body_op(&kw_loc, "`print` of a `T` value"));
        }
        if let Some(aht) = aht {
            self.check_concrete_print_arg_htype(a, aht)?;
        }
        Ok(())
    }

    fn check_binary_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
        ctx: Context,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Binary {
            lhs,
            rhs,
            op_loc,
            op,
        } = &expr.kind
        else {
            return Ok(());
        };
        let result = HType::binary_result(*op);
        let wanted = HType::binary_operand_rule(*op).exact_type();
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let rpeer = self.sibling_probe_htype(rhs, env, return_ty, tp, ctx);
            let lctx =
                comparison_operand_context(ctx, rpeer, rpeer.is_some() && is_parenthesised(rhs));
            let lht = self.check_operand_htype(lhs, env, return_ty, tp, (loop_depth, lctx))?;
            // `Checker` uses the left operand's checked `HType` (`lhs.ty`) as
            // the right comparison peer (never `None` for branch operands).
            let r_ctx_peer = lht.or(rpeer);
            let rctx = comparison_operand_context(
                ctx,
                r_ctx_peer,
                r_ctx_peer.is_some() && is_parenthesised(lhs),
            );
            let rht = self.check_operand_htype(rhs, env, return_ty, tp, (loop_depth, rctx))?;
            if self.mentions(lhs, env, return_ty, tp) || self.mentions(rhs, env, return_ty, tp) {
                let label = format!("operator `{}` on `T`", op.symbol());
                return Err(bound_body_op(op_loc, &label));
            }
            if let (Some(lht), Some(rht)) = (lht, rht) {
                self.check_concrete_binary_htype(expr, lht, rht, ctx)?;
            }
            return Ok(());
        }
        let wanted_ht = wanted.unwrap_or(HType::Int);
        let child = operand_context(ctx, *op, wanted_ht, result);
        let lht = match self.check_operand_htype(lhs, env, return_ty, tp, (loop_depth, child)) {
            Ok(ht) => ht,
            Err(mut d) => {
                super::super::operand_context::name_wrong_sibling(
                    &mut d,
                    wanted_ht,
                    self.sibling_probe_htype(rhs, env, return_ty, tp, ctx),
                );
                return Err(d);
            }
        };
        let rht = match self.check_operand_htype(rhs, env, return_ty, tp, (loop_depth, child)) {
            Ok(ht) => ht,
            Err(mut d) => {
                super::super::operand_context::name_wrong_sibling(&mut d, wanted_ht, lht);
                return Err(d);
            }
        };
        if self.mentions(lhs, env, return_ty, tp) || self.mentions(rhs, env, return_ty, tp) {
            let label = format!("operator `{}` on `T`", op.symbol());
            return Err(bound_body_op(op_loc, &label));
        }
        if let (Some(lht), Some(rht)) = (lht, rht) {
            self.check_concrete_binary_htype(expr, lht, rht, ctx)?;
        }
        Ok(())
    }

    /// Syntactic peer type for sibling comparison/operand help. Delegates to
    /// `Checker::probe_type` via `PlainBridge` (`probe_type` never lowers or
    /// checks operand values, returns `None` for `placeholder_ty` locals via
    /// `known_type()` and for type-parameter return types via `type_hint`,
    /// and never substitutes a placeholder `Int` layout). A generic template
    /// call or bare template name with a concrete (non-`T`) declared return
    /// type is resolved from the template signature directly because template
    /// names do not live in `PlainBridge`'s `names` table. Branch expressions
    /// naturally yield `None`.
    fn sibling_probe_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        ctx: Context,
    ) -> Option<HType> {
        if let Some(ht) = self.template_callable_probe_htype(expr, env) {
            return Some(ht);
        }
        let mut bridge = self.plain_bridge(env, return_ty, tp, 0)?;
        bridge.probe_type_in(expr, ctx)
    }

    /// Return `HType` of a bare template name or direct call to a generic
    /// template when its declared return type does not mention that
    /// template's own type parameter; `None` otherwise.
    fn template_callable_probe_htype(&self, expr: &Expr, env: &Env) -> Option<HType> {
        match &expr.kind {
            ExprKind::Paren(inner) => self.template_callable_probe_htype(inner, env),
            ExprKind::Call { name, .. } => self
                .templates
                .get(name.as_str())
                .and_then(|&idx| self.template_declared_ret_htype(idx)),
            ExprKind::Var { name, .. } if !Self::env_has(env, name) => self
                .templates
                .get(name.as_str())
                .and_then(|&idx| self.template_declared_ret_htype(idx)),
            _ => None,
        }
    }

    fn template_declared_ret_htype(&self, idx: usize) -> Option<HType> {
        let f = &self.program.functions[idx];
        let ctp = f.type_param.as_ref().map(|t| t.name.as_str());
        match f.return_type {
            None => Some(HType::Unit),
            Some(rt) => super::super::type_hint(rt, self.records, ctp),
        }
    }
    /// Mirrors `Checker::check_construct` field-by-field order: constructor
    /// name resolution first, then for each field in written order its
    /// existence / duplication / declaration order, then that field's value,
    /// and finally `missing_fields` at the closing `)`.
    fn check_construct_bound(
        &self,
        name: &str,
        fields: &[ast::FieldInit],
        locs: (Location, Location, Context),
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (name_loc, close_loc, ctx) = locs;
        let (env, return_ty, tp, loop_depth) = scope;
        let record = self.check_construct_callee((name, fields, &name_loc, ctx), (env, tp))?;
        let Some(rt) = record else {
            return Ok(());
        };
        for (index, f) in fields.iter().enumerate() {
            super::super::checker::check_construct_field_shape(rt, fields, index)?;
            let declared = rt
                .fields
                .iter()
                .find(|declared| declared.name == f.name.as_str())
                .expect("field shape verified above");
            self.check_construct_field_value(f, declared.ty, (env, return_ty, tp, loop_depth))?;
        }
        if fields.len() < rt.fields.len() {
            return Err(missing_fields(&close_loc, rt, &rt.fields[fields.len()..]));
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
        bctx: BoundExprCtx,
    ) -> Result<(), Diagnostic> {
        let ctx = bctx.ctx;
        let opt_inner = bctx.opt_inner;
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
            self.check_option_case_bound(expr, env, return_ty, tp, loop_depth, (ctx, opt_inner))?;
            return Ok(());
        }
        // Mirror `Checker::check_case` / `check_result_case`: case name,
        // enclosing `Result` context (`E1135`) and payload presence shape
        // (`E1017`) run before the payload expression itself.
        self.check_concrete_case_bound(expr)?;
        let pty = if qualifier.as_deref() == Some("Result") {
            let ht = self.check_result_case_header_bound(expr, ctx)?;
            self.check_result_payload_shape_bound(expr, ctx)?;
            ht
        } else {
            qualifier
                .as_deref()
                .and_then(|q| self.records.variant(q))
                .and_then(|variant| variant.case(case))
                .and_then(|decl| decl.payload)
        };
        let Some(v) = value.as_deref() else {
            return Ok(());
        };
        let Some(pht) = pty else {
            if let Some(v) = value.as_deref() {
                self.check_expr_bound(v, env, return_ty, tp, loop_depth, Context::Value)?;
            }
            return Ok(());
        };
        self.check_case_payload_value(v, pht, (env, return_ty, tp, loop_depth))
    }

    /// Checks one non-`Option` case payload value against its declared
    /// concrete `HType` in `Context::Expected(pht)` (`ResultUse::Store`),
    /// mirroring `Checker::expected`: inner errors first, then unit in a
    /// value position (`E1105`), then concrete type mismatch (`E1101`).
    /// Branch payloads have their join and position checks run inside
    /// `check_branch_pos` so branch mismatch codes (`E1114`, `E1115`) stay
    /// identical to `Checker`.
    pub(super) fn check_case_payload_value(
        &self,
        v: &Expr,
        pht: HType,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        let vctx = Context::Expected(pht);
        self.check_expr_bound(v, env, return_ty, tp, loop_depth, vctx)?;
        if super::branch::is_branch_expr(v) {
            return Ok(());
        }
        if self.mentions(v, env, return_ty, tp) {
            if let Some(pt) = value_htype_to_ast(pht, v.location) {
                return Err(bound_concrete_mismatch(&v.location, pt, tp));
            }
            return Ok(());
        }
        let found = self.tail_concrete_htype(v, env, return_ty, tp).or_else(|| {
            self.expr_type(v, env, return_ty, tp).and_then(|t| {
                resolve_type_pos(t, self.records, self.functions, Edition::M2, true).ok()
            })
        });
        let Some(found) = found else {
            return Ok(());
        };
        if found == pht {
            return Ok(());
        }
        Err(super::super::checker::stmts::expected_value_mismatch(
            v.location,
            pht,
            found,
            vctx,
            v,
            || None,
        ))
    }

    fn check_construct_or_call_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        pos: (usize, Context, bool),
    ) -> Result<(), Diagnostic> {
        let (loop_depth, ctx, parenthesised) = pos;
        match &expr.kind {
            ExprKind::Construct {
                fields,
                name,
                name_loc,
                close_loc,
            } => {
                self.check_construct_bound(
                    name,
                    fields,
                    (*name_loc, *close_loc, ctx),
                    (env, return_ty, tp, loop_depth),
                )?;
            }
            ExprKind::Call { .. } => {
                self.check_call_bound(expr, (env, return_ty, tp, loop_depth, ctx), parenthesised)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Definition-site precheck of a `Call` expression in the same order as
    /// `Checker::check_call`: resolve the callee and check its arity first,
    /// then check each argument in source order (inner errors first, then
    /// parameter-type fit) in the argument's real position `Context`.
    fn check_call_bound(
        &self,
        expr: &Expr,
        scope: (&Env, Option<Type>, &str, usize, Context),
        parenthesised: bool,
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth, ctx) = scope;
        let ExprKind::Call {
            name,
            args,
            callee_loc,
            ..
        } = &expr.kind
        else {
            return Ok(());
        };
        let is_template = self.templates.contains_key(name.as_str());
        let fn_index = if is_template {
            self.templates.get(name.as_str()).copied()
        } else {
            self.functions.get(name.as_str()).copied()
        };
        let Some(idx) = fn_index else {
            self.check_plain_call_concrete(expr, (ctx, env, tp))?;
            for a in args {
                self.check_expr_bound(a, env, return_ty, tp, loop_depth, Context::Value)?;
            }
            return Ok(());
        };
        if is_template && self.in_post_inference_recheck.get() {
            // Nested template calls inside an argument subtree were already
            // checked and had their own `T` inferred (only from their own
            // arguments, never from the outer expected type) during the first
            // argument pass. A caller's post-inference argument recheck only
            // needs to validate this call's value type against the now-known
            // expected type (done by the caller via `tail_concrete_htype` /
            // `check_single_param_concrete_fit`), not re-infer and re-recheck
            // its arguments — which otherwise compounds per nesting level
            // into exponential `2^depth` re-walks.
            return Ok(());
        }
        let declared = &self.program.functions[idx];
        if is_template {
            self.check_template_arity(declared, args.len(), (*callee_loc, ctx, parenthesised))?;
        } else if let Some(d) = super::super::checker::check_plain_call_arity(
            declared,
            args.len(),
            callee_loc,
            ctx,
            parenthesised,
            Edition::M2,
            self.records,
        ) {
            return Err(d);
        }
        let callee_tp = declared
            .type_param
            .as_ref()
            .map(|t| t.name.as_str())
            .unwrap_or("");
        // A bare `Option::None` in a non-`Option` template parameter position
        // has no `Option` container context (`E1021`), but if `T` of the callee
        // also cannot be inferred from any argument, `cannot_infer` (`E1138`)
        // takes precedence (`id_g(Option::None)`). Defer argument `E1021` until
        // after `check_template_call_bound` runs, and keep checking remaining
        // arguments so a real inner argument error still wins over `E1138`.
        let deferred_args = self.check_call_bound_args(
            name,
            declared,
            args,
            (env, return_ty, tp, loop_depth),
            (callee_tp, ctx, *callee_loc, parenthesised),
            is_template,
        )?;
        let mut inferred_call = None;
        if is_template {
            inferred_call =
                self.check_template_call_bound(expr, (env, return_ty, tp), (ctx, parenthesised))?;
        }
        self.finish_call_bound(
            (name, declared, args),
            (callee_tp, &deferred_args, inferred_call),
            (env, return_ty, tp, loop_depth, ctx),
        )
    }

    fn finish_call_bound(
        &self,
        call: (&str, &ast::Function, &[Expr]),
        state: (&str, &[(usize, Diagnostic)], Option<TemplateCallInference>),
        scope: (&Env, Option<Type>, &str, usize, Context),
    ) -> Result<(), Diagnostic> {
        let (name, declared, args) = call;
        let (callee_tp, deferred_args, inferred_call) = state;
        let (env, return_ty, tp, loop_depth, ctx) = scope;
        if !deferred_args.is_empty() {
            // Inspect every deferred argument in source order. An `E1021`
            // deferral is re-examined against the substituted parameter
            // type and dropped only when it now passes under that type; if
            // it still fails (or no type was inferred to resolve it), it
            // remains the earliest pending error. A non-`E1021` deferral
            // came from a position rule that does not disappear with
            // substitution and is reported in source order.
            let rep = inferred_call
                .as_ref()
                .and_then(|inf| inf.concrete.or(inf.symbolic));
            for (idx, d) in deferred_args {
                if d.code == codes::E1021
                    && let Some(rep) = rep
                    && self.recheck_deferred_none_arg(
                        (name, declared),
                        (args, *idx, callee_tp, rep),
                        (env, return_ty, tp, loop_depth, ctx),
                    )?
                {
                    continue;
                }
                return Err(d.clone());
            }
            // Every deferred error resolved under the inferred type: do NOT
            // return early here, since non-deferred sibling arguments whose
            // fit depended on `U` still need verification.
        }
        if let Some(inf) = &inferred_call
            && let Some(rep) = inf.concrete.or(inf.symbolic)
        {
            // Only on this post-inference completion path (no unresolved
            // deferred errors remain) have all nested calls in every argument
            // already passed. `earlier_concrete_arg_error` keeps full inner
            // call checks for error-priority adjudication.
            let _recheck_guard = self.enter_post_inference_recheck();
            self.recheck_inferred_args(
                (name, declared),
                args,
                (callee_tp, rep, args.len(), true),
                (env, return_ty, tp, loop_depth, ctx),
            )?;
        }
        Ok(())
    }

    /// Post-inference parameter verification for inferred substitution `rep`.
    /// Concrete parameter types use the ordinary bridge / walker path.
    /// When `check_symbolic` is set, parameter types that still mention the
    /// enclosing template's `tp` (after substituting `callee_tp`) are also
    /// verified against their symbolic parameter shape; otherwise they keep
    /// their original symbolic handling (used by `earlier_concrete_arg_error`).
    fn recheck_inferred_args(
        &self,
        call: (&str, &ast::Function),
        args: &[Expr],
        target: (&str, Type, usize, bool),
        scope: (&Env, Option<Type>, &str, usize, Context),
    ) -> Result<(), Diagnostic> {
        let (name, declared) = call;
        let (callee_tp, rep, limit, check_symbolic) = target;
        let (env, return_ty, tp, loop_depth, outer_ctx) = scope;
        if callee_tp.is_empty() {
            return Ok(());
        }
        let callee_ret_ht = declared.return_type.and_then(|rt| {
            let sub = subst_type(rt, callee_tp, rep);
            if type_mentions_param(sub, tp) || type_mentions_param(sub, callee_tp) {
                None
            } else {
                resolve_type_pos(sub, self.records, self.functions, Edition::M2, true).ok()
            }
        });
        for (idx, arg) in args.iter().take(limit).enumerate() {
            let raw_pty = declared.params[idx].ty;
            if !type_mentions_param(raw_pty, callee_tp) {
                continue;
            }
            let pty = subst_type(raw_pty, callee_tp, rep);
            let symbolic_pty = type_mentions_param(pty, tp);
            if symbolic_pty && !check_symbolic {
                continue;
            }
            let checked = if symbolic_pty {
                self.check_symbolic_inferred_arg(arg, pty, (env, return_ty, tp, loop_depth))
            } else {
                self.check_concrete_inferred_arg(arg, pty, (env, return_ty, tp, loop_depth))
            };
            if let Err(d) = checked {
                let d = self.wrap_call_arg_error(
                    d,
                    name,
                    pty,
                    outer_ctx,
                    (callee_ret_ht, callee_tp, tp),
                );
                return Err(d);
            }
        }
        Ok(())
    }

    /// Checks one argument against a concrete post-inference parameter type.
    fn check_concrete_inferred_arg(
        &self,
        arg: &Expr,
        pty: Type,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        if self.plain_expr_ok(arg, env, return_ty, tp) {
            let Ok(pht) = resolve_type_pos(pty, self.records, self.functions, Edition::M2, false)
            else {
                return Ok(());
            };
            let Some(mut bridge) = self.plain_bridge(env, return_ty, tp, loop_depth) else {
                return Ok(());
            };
            return bridge.expected(arg, pht).map(|_| ());
        }
        if self.can_skip_recheck_walk(arg, env, return_ty, tp, pty) {
            return Ok(());
        }
        let pctx = self.expected_pos_context(pty, tp, false);
        let param_opt_inner = match pty {
            Type::Option(inner, _) => Some(OptInnerCtx {
                ty: *inner,
                belongs_to_outer_tp: false,
            }),
            _ => None,
        };
        self.check_expr_bound_opt(arg, env, return_ty, tp, loop_depth, (pctx, param_opt_inner))
            .and_then(|()| self.check_single_param_concrete_fit(arg, pty, (env, return_ty, tp)))
    }

    /// Checks one argument against a symbolic post-inference parameter type
    /// `pty` (containing the enclosing template's `tp`). Context-pending or
    /// branch arguments receive the substituted `Option` element context so
    /// branch-tail agreement checks compare completing branches under `pty`;
    /// valued expressions with a known type are compared with `pty`.
    fn check_symbolic_inferred_arg(
        &self,
        arg: &Expr,
        pty: Type,
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Result<(), Diagnostic> {
        let (env, return_ty, tp, loop_depth) = scope;
        if matches!(
            self.expr_state(arg, env, return_ty, tp),
            super::type_state::TypeState::Pending
        ) || super::branch::is_branch_expr(arg)
        {
            let opt_inner = match pty {
                Type::Option(inner, _) => Some(OptInnerCtx {
                    ty: *inner,
                    belongs_to_outer_tp: true,
                }),
                _ => None,
            };
            let pctx = Context::SymbolicParam(ResultUse::Store);
            return self.check_expr_bound_opt(
                arg,
                env,
                return_ty,
                tp,
                loop_depth,
                (pctx, opt_inner),
            );
        }
        if let Some(vt) = self.expr_type(arg, env, return_ty, tp)
            && !same_type(pty, vt)
            && (type_mentions_param(vt, tp) || type_mentions_param(pty, tp))
        {
            return Err(bound_concrete_mismatch(&arg.location, pty, &vt.display()));
        }
        Ok(())
    }

    /// Whether the post-inference recheck walk over `arg` can be skipped.
    /// When the argument's already-computed `expr_state` is a concrete type
    /// (not symbolic `T`, `Pending`, `Unit` or `Never`) that matches the
    /// substituted parameter type, the initial argument check already
    /// validated every inner expression and the value fit; `Context`-dependent
    /// revalidation is only needed for arguments whose type or fit depended on
    /// the previously unknown callee type parameter (for example `Pending`
    /// `Option::None` branches). Without this, nested generic calls such as
    /// `id(id(id(id(1))))` re-walk the same subtree twice per level (`2^d`).
    /// Arguments that still mention the caller's `T` keep their symbolic
    /// recheck regardless of the coarse `Concrete` state.
    fn can_skip_recheck_walk(
        &self,
        arg: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        pty: Type,
    ) -> bool {
        if self.mentions(arg, env, return_ty, tp) {
            return false;
        }
        if !self.recheck_skip_safe(arg, env, tp) {
            return false;
        }
        let Some(aty) = self.expr_state(arg, env, return_ty, tp).ast_type() else {
            return false;
        };
        if !tp.is_empty() && type_mentions_param(aty, tp) {
            return false;
        }
        let (Ok(aht), Ok(pht)) = (
            resolve_type_pos(aty, self.records, self.functions, Edition::M2, false),
            resolve_type_pos(pty, self.records, self.functions, Edition::M2, false),
        ) else {
            return false;
        };
        aht == pht && aht != HType::Unit && !is_result_type(aht)
    }

    /// Conservative shape filter for skipping a post-inference recheck walk.
    /// Only literals, non-`T` variables and generic template calls whose
    /// arguments are equally skip-safe are eligible. Context-sensitive forms
    /// (blocks, branches, `Option`/`Result` constructors, `print`, operators,
    /// fields and constructions) always keep their full recheck so deferred
    /// argument errors and context-dependent mismatches are never lost.
    fn recheck_skip_safe(&self, expr: &Expr, env: &Env, tp: &str) -> bool {
        match &expr.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) => true,
            ExprKind::Var { name, .. } => {
                !Self::env_has(env, name)
                    || Self::env_get(env, name).is_some_and(|t| !type_mentions_param(t, tp))
            }
            ExprKind::Paren(inner) => self.recheck_skip_safe(inner, env, tp),
            ExprKind::Call { name, args, .. } if self.templates.contains_key(name.as_str()) => {
                args.iter().all(|a| self.recheck_skip_safe(a, env, tp))
            }
            _ => false,
        }
    }

    fn recheck_concrete_inferred_args(
        &self,
        call: (&str, &ast::Function),
        args: &[Expr],
        target: (&str, Type, usize),
        scope: (&Env, Option<Type>, &str, usize, Context),
    ) -> Result<(), Diagnostic> {
        let (callee_tp, rep, limit) = target;
        self.recheck_inferred_args(call, args, (callee_tp, rep, limit, false), scope)
    }

    fn check_call_bound_arg_at(
        &self,
        call: (&str, &ast::Function, &[Expr], &Expr, usize),
        scope: (&Env, Option<Type>, &str, usize),
        ctxs: (&str, Context, (Option<HType>, &str, &str), Location, bool),
        defer_none_err: bool,
        deferred: &mut Vec<(usize, Diagnostic)>,
    ) -> Result<(), Diagnostic> {
        let (name, declared, args, a, i) = call;
        let (env, return_ty, tp, loop_depth) = scope;
        let (callee_tp, ctx, call_info, callee_loc, parenthesised) = ctxs;
        let pty = declared.params[i].ty;
        let param_ctx = self.call_arg_context(name, i, tp);
        // Only an `Option<...>` parameter gives `Option::None` an `Option`
        // container context. A bare type-parameter parameter (`U`) expects
        // a `U` value, not an `Option` (except where `U` itself is `Option`,
        // which precheck treats as a structural mismatch like `-> T`).
        // Callee parameter type: its Option element belongs to callee_tp,
        // so tag `belongs_to_outer_tp: false` rather than caller `tp`.
        let param_opt_inner = match pty {
            Type::Option(inner, _) => Some(OptInnerCtx {
                ty: *inner,
                belongs_to_outer_tp: false,
            }),
            _ => None,
        };
        let arg_check = self.check_expr_bound_opt(
            a,
            env,
            return_ty,
            tp,
            loop_depth,
            (param_ctx, param_opt_inner),
        );
        if let Err(d) = arg_check {
            // Leave `Option::None` (`E1021`) and unit/`Result`/`print` position
            // errors on symbolic type-parameter parameters (`U` / `Option<U>`)
            // to `infer_template_call` / Copy substitution checking first, so
            // template-bodied callers report the same `E1137`/`E1138`/`E1139`
            // as plain callers (`main` / non-generic functions). Inner
            // expression errors (e.g. `E1001`/`E1002`/`E1119`) are never deferred.
            // Context-dependent `E1021` on a type-parameter slot is deferred
            // across all arguments (recording each index for post-inference
            // recheck) because two bare `Option::None` arguments with no other
            // inference source must report `E1138` like plain callers, not a
            // premature `E1021` on the second `Option::None`. Non-`E1021`
            // deferrable errors are deferred on every matching argument as well:
            // `infer_deferred_generic` ignores all of them when it reports an
            // inference fallback (`E1137`/`E1138`/`E1139`), so letting a second
            // deferrable error return early would preempt that inference
            // diagnostic. Every deferred diagnostic is retained in source
            // order so `finish_call_bound` can re-examine each `E1021` against
            // the inferred type and surface a later deferred error that is
            // still valid once earlier `E1021` deferrals resolve.
            let is_deferrable_none =
                defer_none_err && d.code == codes::E1021 && type_mentions_param(pty, callee_tp);
            if is_deferrable_none
                || defer_symbolic_arg_to_inference(d.code, pty, callee_tp, defer_none_err)
            {
                deferred.push((i, self.wrap_call_arg_error(d, name, pty, ctx, call_info)));
                return Ok(());
            }
            // A later non-deferrable argument error must not preempt an
            // earlier argument's error when this call will be rewritten to a
            // concrete monomorphized call checked left to right, or when the
            // call's inference succeeds with a purely symbolic substitution
            // and the earlier deferrable error remains valid under symbolic
            // `T` (for example `gopt(gun_u(to), gpick(b, tv, Result::Ok(1)))`
            // where `E1135` sits before a later `E1101`/`E1131`).
            if let Some(earlier) = self.earlier_arg_error(
                (name, declared, args),
                (i, callee_tp, ctx),
                (callee_loc, parenthesised),
                (env, return_ty, tp, loop_depth),
                deferred.first().map(|(_, d)| d),
            ) {
                return Err(earlier);
            }
            // Only wrap with the call's outer position (`ctx`), not the
            // argument's own `param_ctx`: `Checker::check_call` wraps
            // errors raised inside `self.expected(arg, param_ty)` using
            // `self.context` (the context surrounding the call itself).
            return Err(self.wrap_call_arg_error(d, name, pty, ctx, call_info));
        }
        if self.mentions(a, env, return_ty, tp) {
            if !type_mentions_param(pty, callee_tp) {
                return Err(bound_concrete_mismatch(&a.location, pty, tp));
            }
        } else if let Err(d) = self.check_single_param_concrete_fit(a, pty, (env, return_ty, tp)) {
            return Err(self.wrap_call_arg_error(d, name, pty, ctx, call_info));
        }
        Ok(())
    }

    fn check_call_bound_args(
        &self,
        name: &str,
        declared: &ast::Function,
        args: &[Expr],
        scope: (&Env, Option<Type>, &str, usize),
        ctxs: (&str, Context, Location, bool),
        defer_none_err: bool,
    ) -> Result<Vec<(usize, Diagnostic)>, Diagnostic> {
        let tp = scope.2;
        let (callee_tp, ctx, callee_loc, parenthesised) = ctxs;
        let callee_ret_ht: Option<HType> = match declared.return_type {
            None => Some(HType::Unit),
            Some(rt) if !type_mentions_param(rt, callee_tp) && !type_mentions_param(rt, tp) => {
                resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok()
            }
            Some(_) => None,
        };
        // Mirrors `Checker::check_call`'s argument error wrapping: when both
        // the parameter type and callee return type are concrete (no `T`/`U`
        // placeholder involved), append the unit-function value hint and
        // enclosing position step using the exact shared helper.
        let call_info = (callee_ret_ht, callee_tp, tp);
        let mut deferred: Vec<(usize, Diagnostic)> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            self.check_call_bound_arg_at(
                (name, declared, args, a, i),
                scope,
                (callee_tp, ctx, call_info, callee_loc, parenthesised),
                defer_none_err,
                &mut deferred,
            )?;
        }
        Ok(deferred)
    }

    fn wrap_call_arg_error(
        &self,
        d: Diagnostic,
        name: &str,
        pty: Type,
        pctx: Context,
        info: (Option<HType>, &str, &str),
    ) -> Diagnostic {
        let (callee_ret_ht, callee_tp, tp) = info;
        let Some(cret) = callee_ret_ht else {
            return d;
        };
        let param_ht = if type_mentions_param(pty, callee_tp) || type_mentions_param(pty, tp) {
            None
        } else {
            resolve_type_pos(pty, self.records, self.functions, Edition::M2, false).ok()
        };
        super::super::operand_context::call_argument_error(d, name, param_ht, pctx, cret)
    }

    /// Rechecks one deferred `E1021` argument against its parameter type
    /// after substituting the call's inferred type argument `rep` for
    /// `callee_tp`. Returns `Ok(true)` when the argument now passes under
    /// `pty` (so its `E1021` deferral can be dropped), `Ok(false)` when it
    /// still reports `E1021` (its original deferral must be reported), and
    /// `Err` when it fails with another diagnostic under `pty` (e.g. a
    /// branch type mismatch that only became concrete after substitution).
    fn recheck_deferred_none_arg(
        &self,
        call: (&str, &ast::Function),
        arg_info: (&[Expr], usize, &str, Type),
        scope: (&Env, Option<Type>, &str, usize, Context),
    ) -> Result<bool, Diagnostic> {
        let (name, declared) = call;
        let (args, idx, callee_tp, rep) = arg_info;
        let (env, return_ty, tp, loop_depth, outer_ctx) = scope;
        let pty = subst_type(declared.params[idx].ty, callee_tp, rep);
        let opt_inner = outer_opt_inner_ctx(match pty {
            Type::Option(inner, _) => Some(*inner),
            _ => None,
        });
        let pctx = if type_mentions_param(pty, tp) {
            Context::SymbolicParam(ResultUse::Store)
        } else {
            self.expected_pos_context(pty, tp, false)
        };
        let arg = &args[idx];
        let checked = self
            .check_expr_bound_opt(arg, env, return_ty, tp, loop_depth, (pctx, opt_inner))
            .and_then(|()| {
                if !type_mentions_param(pty, tp) {
                    self.check_single_param_concrete_fit(arg, pty, (env, return_ty, tp))
                } else {
                    Ok(())
                }
            });
        match checked {
            Ok(()) => Ok(true),
            Err(d) if d.code == codes::E1021 => Ok(false),
            Err(d) => Err(self.wrap_call_arg_error(d, name, pty, outer_ctx, (None, callee_tp, tp))),
        }
    }

    /// Returns the first ordinary-checker error among arguments before
    /// `limit` when the callee's type parameter is inferred to a concrete
    /// `Copy` substitution from the full argument list. `rewrite_call`
    /// rewrites such calls to monomorphized ordinary calls that
    /// `Checker::check_call` checks strictly left to right, so an earlier
    /// deferrable argument failure (`E1021`, `E1105`, `E1111`, `E1130`,
    /// `E1131`, `E1135`) must beat a later non-deferrable argument error.
    /// Returns `None` when inference fails, stays symbolic, disagrees with a
    /// concrete substitution, or chooses a non-`Copy` type, preserving the
    /// deferred-call `E1137`/`E1138`/`E1139` contracts.
    fn earlier_concrete_arg_error(
        &self,
        call: (&str, &ast::Function, &[Expr]),
        target: (usize, &str, Context),
        site: (Location, bool),
        scope: (&Env, Option<Type>, &str, usize),
    ) -> Option<Diagnostic> {
        let (name, declared, args) = call;
        let (limit, callee_tp, outer_ctx) = target;
        let (callee_loc, parenthesised) = site;
        let (env, return_ty, tp, loop_depth) = scope;
        let template_idx = *self.templates.get(name)?;
        let inf = self
            .infer_template_call(
                template_idx,
                args,
                (env, return_ty, tp),
                (callee_loc, outer_ctx, parenthesised),
            )
            .ok()?;
        let rep = inf.concrete?;
        if !is_copy_substitution(rep, self.records, self.functions) {
            return None;
        }
        if inf.symbolic.is_some_and(|sym| !same_type(sym, rep)) {
            return None;
        }
        self.recheck_concrete_inferred_args(
            (name, declared),
            args,
            (callee_tp, rep, limit),
            (env, return_ty, tp, loop_depth, outer_ctx),
        )
        .err()
    }

    /// Returns the earlier argument diagnostic that must beat a later
    /// non-deferrable argument error: first a concrete `Copy` recheck
    /// (`earlier_concrete_arg_error`), then the retained earlier deferred
    /// diagnostic when the full call infers a purely symbolic substitution
    /// (`concrete.is_none()` and `symbolic.is_some()`). `E1021` is omitted
    /// here because `finish_call_bound` rechecks deferred `Option::None`
    /// arguments against the substituted `Option` container first.
    fn earlier_arg_error(
        &self,
        call: (&str, &ast::Function, &[Expr]),
        target: (usize, &str, Context),
        site: (Location, bool),
        scope: (&Env, Option<Type>, &str, usize),
        deferred: Option<&Diagnostic>,
    ) -> Option<Diagnostic> {
        let (name, declared, args) = call;
        let (limit, callee_tp, outer_ctx) = target;
        let (callee_loc, parenthesised) = site;
        let (env, return_ty, tp, loop_depth) = scope;
        if let Some(earlier) = self.earlier_concrete_arg_error(
            (name, declared, args),
            (limit, callee_tp, outer_ctx),
            (callee_loc, parenthesised),
            (env, return_ty, tp, loop_depth),
        ) {
            return Some(earlier);
        }
        let d = deferred?;
        if d.code == codes::E1021 {
            return None;
        }
        let inf = self
            .infer_template_call(
                *self.templates.get(name)?,
                args,
                (env, return_ty, tp),
                (callee_loc, outer_ctx, parenthesised),
            )
            .ok()?;
        if inf.concrete.is_some() || inf.symbolic.is_none() {
            return None;
        }
        Some(d.clone())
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
            return Context::SymbolicParam(ResultUse::Store);
        }
        self.expected_pos_context(param.ty, outer_tp, false)
    }
}
