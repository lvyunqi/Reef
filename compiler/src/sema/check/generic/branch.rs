//! Unified branch/block position checks for generic templates.
//!
//! Mirrors the ordinary checker's `infer_with_use`, `if_branch`, `infer_block`
//! and `check_match` position model: each position carries its `Context`,
//! `ResultUse` (`Store`/`Forward`/`Consume`/`Discard`) and `outer_loc` so
//! branch tails forward `rmode` exactly as in `checker.rs` (for example a
//! `Result` branch tail inside a `?` operand is `Consume`, never `E1130`).
//! `expr.rs` delegates `if`/`match`/block expressions here once; `T`-dependent
//! branch checks stay in `check_types_agree_on_param` and instantiation.

use super::super::checker::{branch_tail_plan, result_mode_for_context};
use super::super::diagnostic::{block_unit_value, branch_unit_value, missing_if_value};
use super::super::flow::block_completes;
use super::super::operand_context::required_type;
use super::super::sum_diagnostic::{invalid_match_target, match_branch_type_mismatch};
use super::bound::{bound_body_op, bound_concrete_mismatch, check_types_agree_on_param};
use super::subst::value_htype_to_ast;
use super::*;

/// Maximum AST branching depth followed when recovering symbolic or
/// context-pending branch tail types. Aligned with the parser's own nesting
/// budget (`MAX_NESTING_DEPTH`) so any program the parser accepts is fully
/// traversed without silent truncation; `Paren` and completing `Block` chains
/// are walked iteratively and do not consume this branching budget.
const TAIL_TYPE_DEPTH_BUDGET: usize = crate::parser::MAX_NESTING_DEPTH as usize;

#[derive(Clone, Copy)]
pub(super) struct PosSpec {
    pub(super) ctx: Context,
    pub(super) rmode: ResultUse,
    pub(super) outer_loc: Location,
    pub(super) opt_inner: Option<OptInnerCtx>,
}

impl PosSpec {
    pub(super) fn from_context(ctx: Context, outer_loc: Location) -> Self {
        Self {
            ctx,
            rmode: result_mode_for_context(ctx),
            outer_loc,
            opt_inner: None,
        }
    }

    pub(super) fn with_opt_inner(mut self, opt_inner: Option<OptInnerCtx>) -> Self {
        self.opt_inner = opt_inner;
        self
    }

    pub(super) fn statement_like(self) -> bool {
        super::super::checker::is_statement_like_context(self.ctx)
    }

    fn forwarding_tail(self, expected: HType) -> Self {
        self.with_tail_expected(Some(expected))
    }

    fn untyped_tail(self) -> Self {
        self.with_tail_expected(None)
    }

    fn with_tail_expected(self, expected: Option<HType>) -> Self {
        // In a symbolic `T` position, once an earlier completing branch has
        // fixed the join type to a concrete `HType`, later branches check
        // their tails against that expected type just as the ordinary checker
        // does for later branches of a typed `if`/`match`. This surfaces
        // inner concrete errors (for example an untyped block or `Option::Some`
        // payload mismatch) before the outer join mismatch. Untyped symbolic
        // tails keep `Context::SymbolicParam` so `T` agreement is not forced
        // against a concrete placeholder.
        if let Some(exp) = expected
            && matches!(self.ctx, Context::SymbolicParam(_))
        {
            return Self {
                ctx: Context::Expected(exp),
                rmode: self.rmode,
                outer_loc: self.outer_loc,
                opt_inner: self.opt_inner,
            };
        }
        if expected.is_none() && matches!(self.ctx, Context::SymbolicParam(_)) {
            return Self {
                ctx: self.ctx,
                rmode: self.rmode,
                outer_loc: self.outer_loc,
                opt_inner: self.opt_inner,
            };
        }
        let plan = branch_tail_plan(self.ctx, expected, self.rmode);
        Self {
            ctx: plan.ctx,
            rmode: self.rmode,
            outer_loc: self.outer_loc,
            opt_inner: self.opt_inner,
        }
    }
}

struct JoinState {
    change_others: bool,
    current: Option<HType>,
    is_match: bool,
}

impl JoinState {
    fn new(wanted: Option<HType>, is_match: bool) -> Self {
        Self {
            change_others: wanted.is_none(),
            current: wanted,
            is_match,
        }
    }

    fn accept(&mut self, loc: Location, ht: Option<HType>) -> Result<(), Diagnostic> {
        let Some(ht) = ht else {
            return Ok(());
        };
        super::super::checker::branch_tail_check(
            loc,
            self.current,
            ht,
            self.change_others,
            self.is_match,
        )?;
        if self.current.is_none() {
            self.current = Some(ht);
        }
        Ok(())
    }
}

pub(super) fn is_branch_expr(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_) => true,
        ExprKind::Paren(inner) => is_branch_expr(inner),
        _ => false,
    }
}

pub(super) fn check_value_exit(
    rmode: ResultUse,
    ht: HType,
    loc: Location,
) -> Result<(), Diagnostic> {
    super::super::check_result_exit(Edition::M2, ht, rmode, loc)
}

#[derive(Clone, Copy)]
struct BranchSite<'e> {
    env: &'e Env,
    return_ty: Option<Type>,
    tp: &'e str,
    loop_depth: usize,
}

impl<'a> Specializer<'a> {
    pub(super) fn check_stmt_if_bound(
        &self,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        let site = BranchSite {
            env,
            return_ty,
            tp,
            loop_depth,
        };
        for (cond, body) in branches {
            self.check_cond_bound(cond, env, return_ty, tp, "if", loop_depth)?;
            self.check_discard_block_pos(body, site)?;
        }
        if let Some(b) = else_block {
            self.check_discard_block_pos(b, site)?;
        }
        Ok(())
    }

    pub(super) fn check_discard_block(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<(), Diagnostic> {
        self.check_discard_block_pos(
            block,
            BranchSite {
                env,
                return_ty,
                tp,
                loop_depth,
            },
        )
    }

    /// Walks `if`/`match`/block (through `Paren`) in a position `spec`.
    /// Non-branch expressions return `Ok(None)`.
    pub(super) fn check_branch_pos(
        &self,
        expr: &Expr,
        spec: PosSpec,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_depth: usize,
    ) -> Result<Option<HType>, Diagnostic> {
        let site = BranchSite {
            env,
            return_ty,
            tp,
            loop_depth,
        };
        let out = self.walk_branch(expr, spec, site)?;
        if out.is_none()
            && !spec.statement_like()
            && !matches!(spec.ctx, Context::SymbolicParam(_))
            && matches!(
                self.expr_state(expr, env, return_ty, tp),
                super::type_state::TypeState::Never
            )
        {
            return Ok(Some(super::super::operand_context::fallback_value_type(
                spec.ctx,
            )));
        }
        Ok(out)
    }

    fn walk_branch(
        &self,
        expr: &Expr,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        self.walk_branch_inner(expr, spec, site)
    }

    fn walk_branch_inner(
        &self,
        expr: &Expr,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if let Some(ht) = self.bridge_expr_rmode(
            expr,
            site.env,
            site.return_ty,
            site.tp,
            (site.loop_depth, spec.ctx, Some(spec.rmode), spec.opt_inner),
            spec.outer_loc,
        )? {
            return Ok(if matches!(spec.ctx, Context::SymbolicParam(_)) {
                None
            } else {
                Some(ht)
            });
        }
        match &expr.kind {
            ExprKind::Paren(inner) => self.walk_branch(inner, spec, site),
            ExprKind::Block(b) => self.walk_block(expr.location, b, spec, site),
            ExprKind::If {
                branches,
                else_block,
            } => self.walk_if(expr.location, branches, else_block.as_deref(), spec, site),
            ExprKind::Match {
                scrutinee,
                arms,
                kw_loc,
                ..
            } => self.walk_match(scrutinee, arms, *kw_loc, spec, site),
            _ => Ok(None),
        }
    }

    fn check_discard_block_pos(
        &self,
        block: &ast::Block,
        site: BranchSite<'_>,
    ) -> Result<(), Diagnostic> {
        self.check_body_bound(
            block,
            site.env,
            site.return_ty,
            site.tp,
            BlockTail::Discard,
            site.loop_depth,
        )
    }

    fn walk_block(
        &self,
        location: Location,
        body: &ast::Block,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if spec.statement_like() || !block_completes(body) {
            self.check_discard_block_pos(body, site)?;
            if spec.statement_like() {
                return Ok(Some(HType::Unit));
            }
            // Diverging block: its value type never participates in a join.
            return Ok(None);
        }
        let wanted = super::super::checker::block_value_wanted(spec.ctx);
        let local = self.branch_local_env(body, site)?;
        let tail_env = local;
        let Some(tail) = &body.tail else {
            return Err(block_unit_value(location, wanted));
        };
        let (tail_spec, tail_expected) = match wanted {
            Some(exp) => (spec.forwarding_tail(exp), Some(exp)),
            None => (spec.untyped_tail(), None),
        };
        let tail_site = BranchSite {
            env: &tail_env,
            ..site
        };
        self.check_branch_tail_not_symbolic(tail, tail_expected, &tail_env, spec.ctx, &site)?;
        let ht = self.walk_tail(tail, tail_spec, tail_expected, tail_site)?;
        if let Some(th) = ht {
            super::super::checker::block_tail_mismatch(tail.location, tail_expected, th)?;
        }
        let Some(result_ht) = ht else {
            // Tail type is symbolic (`T` or a type containing `T`), never
            // replaced by `tail_expected` or `fallback_ht`.
            return Ok(None);
        };
        check_value_exit(spec.rmode, result_ht, spec.outer_loc)?;
        Ok(Some(result_ht))
    }

    fn walk_if(
        &self,
        location: Location,
        branches: &[(Expr, ast::Block)],
        else_block: Option<&ast::Block>,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if spec.statement_like() {
            for (cond, body) in branches {
                self.check_cond_bound(
                    cond,
                    site.env,
                    site.return_ty,
                    site.tp,
                    "if",
                    site.loop_depth,
                )?;
                self.check_discard_block_pos(body, site)?;
            }
            if let Some(eb) = else_block {
                self.check_discard_block_pos(eb, site)?;
            }
            return Ok(Some(HType::Unit));
        }
        let wanted = required_type(spec.ctx);
        let mut join = JoinState::new(wanted, false);
        let mut branch_tail_types: Vec<(Type, Location)> = Vec::new();
        let mut branch_opt_inner = spec.opt_inner;
        for (cond, body) in branches {
            self.check_cond_bound(
                cond,
                site.env,
                site.return_ty,
                site.tp,
                "if",
                site.loop_depth,
            )?;
            let branch_spec = PosSpec {
                opt_inner: branch_opt_inner,
                ..spec
            };
            let tail_ht = self.walk_if_branch(body, &mut join, branch_spec, site, (false, None))?;
            if block_completes(body) && join.current.is_none() && tail_ht.is_some() {
                join.current = tail_ht;
            }
            self.push_local_tail_type(
                body,
                site.env,
                site,
                branch_opt_inner,
                &mut branch_tail_types,
            );
            branch_opt_inner = self.prior_option_tail_inner(branch_opt_inner, body, &site);
        }
        let Some(eb) = else_block else {
            return Err(missing_if_value(location, join.current));
        };
        let else_spec = PosSpec {
            opt_inner: branch_opt_inner,
            ..spec
        };
        let tail_ht = self.walk_if_branch(eb, &mut join, else_spec, site, (false, None))?;
        if block_completes(eb) && join.current.is_none() && tail_ht.is_some() {
            join.current = tail_ht;
        }
        self.push_local_tail_type(eb, site.env, site, branch_opt_inner, &mut branch_tail_types);
        check_types_agree_on_param(&branch_tail_types, site.tp)?;
        let Some(ty) = join.current else {
            // Either all branches diverge, or their common type involves `T`.
            // Never substitute `spec.fallback_ht()` for a symbolic `T` type.
            return Ok(None);
        };
        check_value_exit(spec.rmode, ty, spec.outer_loc)?;
        Ok(Some(ty))
    }

    fn check_scrutinee(
        &self,
        scrutinee: &Expr,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        self.check_operand_htype(
            scrutinee,
            site.env,
            site.return_ty,
            site.tp,
            (site.loop_depth, Context::ConsumeResult),
        )
    }

    /// Checks `expr` in position `ctx` and returns its concrete `HType`
    /// (or `None` when its type depends on the template parameter `T`).
    /// Branch expressions go through the shared `PosSpec` walker so value
    /// blocks, diverging blocks and `if`/`match` tails report the same type
    /// as the ordinary checker's `infer_block`/`infer_if`.
    pub(super) fn check_operand_htype(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        loop_and_ctx: (usize, Context),
    ) -> Result<Option<HType>, Diagnostic> {
        let (loop_depth, ctx) = loop_and_ctx;
        let mentions_t = self
            .expr_type(expr, env, return_ty, tp)
            .is_some_and(|t| type_mentions_param(t, tp));
        let ht = if is_branch_expr(expr) {
            self.check_branch_pos(
                expr,
                PosSpec::from_context(ctx, expr.location),
                env,
                return_ty,
                tp,
                loop_depth,
            )?
        } else {
            self.check_expr_bound_rmode(expr, env, return_ty, tp, loop_depth, (ctx, None))?;
            self.tail_concrete_htype(expr, env, return_ty, tp)
        };
        Ok(if mentions_t { None } else { ht })
    }

    fn walk_match(
        &self,
        scrutinee: &Expr,
        arms: &[ast::MatchArm],
        kw_loc: Location,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        let sty = self.expr_type(scrutinee, site.env, site.return_ty, site.tp);
        if sty.is_some_and(|t| matches!(t, Type::Record(n, _) if n == site.tp)) {
            return Err(bound_body_op(&kw_loc, "a `match` scrutinee of type `T`"));
        }
        let scrut_ht = self.check_scrutinee(scrutinee, site)?;
        match scrut_ht {
            Some(ht) => {
                if ht == HType::Unit || matches!(ht, HType::Record(_)) {
                    return Err(invalid_match_target(&scrutinee.location, ht));
                }
                super::super::checker::plan_match_coverage(ht, arms, scrutinee.location, &kw_loc)?;
            }
            None => self.check_template_match_patterns(scrutinee, sty, arms, &kw_loc, site.tp)?,
        }
        // Each arm gets exactly one fresh scope frame holding its pattern
        // payload binding, and the arm body's statements execute in that same
        // frame — mirroring `Checker::match_arm_body`'s single `push_scope`.
        if spec.statement_like() {
            for arm in arms {
                let arm_env = self.arm_env_for(sty, arm, site.env);
                self.check_body_bound_in_scope(
                    &arm_env,
                    &arm.body,
                    site.return_ty,
                    site.tp,
                    BlockTail::Discard,
                    site.loop_depth,
                )?;
            }
            return Ok(Some(HType::Unit));
        }
        let wanted = required_type(spec.ctx);
        let mut join = JoinState::new(wanted, true);
        let mut branch_tail_types: Vec<(Type, Location)> = Vec::new();
        let mut branch_opt_inner = spec.opt_inner;
        for arm in arms {
            let arm_env = self.arm_env_for(sty, arm, site.env);
            let arm_site = BranchSite {
                env: &arm_env,
                ..site
            };
            let arm_spec = PosSpec {
                opt_inner: branch_opt_inner,
                ..spec
            };
            self.walk_if_branch(
                &arm.body,
                &mut join,
                arm_spec,
                arm_site,
                (true, Some(&arm_env)),
            )?;
            if block_completes(&arm.body) && join.current.is_none() {
                join.current = self.branch_tail_htype(&arm.body, &arm_env, site.return_ty, site.tp);
            }
            self.push_local_tail_type(
                &arm.body,
                &arm_env,
                site,
                branch_opt_inner,
                &mut branch_tail_types,
            );
            branch_opt_inner = self.prior_option_tail_inner(branch_opt_inner, &arm.body, &arm_site);
        }
        check_types_agree_on_param(&branch_tail_types, site.tp)?;
        let Some(ty) = join.current else {
            return Ok(None);
        };
        check_value_exit(spec.rmode, ty, spec.outer_loc)?;
        Ok(Some(ty))
    }

    fn arm_env_for(&self, sty: Option<Type>, arm: &ast::MatchArm, env: &Env) -> Env {
        let binding = arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
        env_with_arm_binding(env, binding)
    }

    fn branch_local_env(&self, body: &ast::Block, site: BranchSite<'_>) -> Result<Env, Diagnostic> {
        let local = site.env.pushed();
        self.branch_local_env_in_scope(body, &local, site)
    }

    /// Runs top-level `let`/statement checks into `local` (an already-pushed
    /// fresh scope frame owned by this branch or arm) and returns it.
    fn branch_local_env_in_scope(
        &self,
        body: &ast::Block,
        local: &Env,
        site: BranchSite<'_>,
    ) -> Result<Env, Diagnostic> {
        for stmt in &body.statements {
            self.check_stmt_bound(stmt, local, site.return_ty, site.tp, site.loop_depth)?;
        }
        Ok(local.clone())
    }

    fn walk_if_branch(
        &self,
        body: &ast::Block,
        join: &mut JoinState,
        spec: PosSpec,
        site: BranchSite<'_>,
        scope: (bool, Option<&Env>),
    ) -> Result<Option<HType>, Diagnostic> {
        let (is_match, pre_scope) = scope;
        if !block_completes(body) {
            match pre_scope {
                Some(local) => self.check_body_bound_in_scope(
                    local,
                    body,
                    site.return_ty,
                    site.tp,
                    BlockTail::Discard,
                    site.loop_depth,
                )?,
                None => self.check_discard_block_pos(body, site)?,
            }
            return Ok(None);
        }
        let local = match pre_scope {
            Some(local) => self.branch_local_env_in_scope(body, local, site)?,
            None => self.branch_local_env(body, site)?,
        };
        let branch_site = BranchSite {
            env: &local,
            ..site
        };
        // `join.current` is a concrete `HType` only after an earlier
        // completing branch fixed the join (or the position supplied one);
        // symbolic `T` tails report `None` from `walk_tail`, so a symbolic
        // first branch still leaves `expected` as `None` for later branches.
        let expected = join.current;
        let Some(tail) = &body.tail else {
            return Err(branch_unit_value(body.location, expected.or(join.current)));
        };
        let (tail_spec, tail_expected) = match expected {
            Some(exp) => (spec.forwarding_tail(exp), Some(exp)),
            None => (spec.untyped_tail(), None),
        };
        self.check_branch_tail_not_symbolic(tail, tail_expected, &local, spec.ctx, &branch_site)?;
        let ht = self.walk_tail(tail, tail_spec, tail_expected, branch_site)?;
        if is_match {
            if let Some(ht_val) = ht {
                self.check_match_arm_join(tail.location, ht_val, expected, join)?;
                return Ok(Some(ht_val));
            }
            return Ok(None);
        }
        join.accept(tail.location, ht)?;
        Ok(ht)
    }

    fn check_match_arm_join(
        &self,
        loc: Location,
        ht: HType,
        expected: Option<HType>,
        join: &mut JoinState,
    ) -> Result<(), Diagnostic> {
        if ht == HType::Unit {
            return Err(branch_unit_value(loc, expected));
        }
        // In a `SymbolicParam` position `expected` is `None` so T-typed tails
        // are not forced against a concrete `HType`, but an earlier concrete
        // branch tail already recorded in `join.current` still fixes the join
        // type for later concrete tails (`1` vs `true` in `id(match ...)` must
        // report `E1129` just like `Checker::match_arm_body`).
        if let Some(exp) = expected.or(join.current)
            && exp != ht
        {
            return Err(match_branch_type_mismatch(
                &loc,
                exp,
                ht,
                join.change_others,
            ));
        }
        if join.current.is_none() {
            join.current = Some(ht);
        }
        Ok(())
    }

    /// Preserves symbolic `T` types through branch joins until they are
    /// checked against the position's expectation: a completing branch tail
    /// whose type involves `T` cannot satisfy a concrete expected type
    /// (`E1137`), and is never replaced by `tail_expected` or `fallback_ht`
    /// merely because its concrete `HType` is not yet known. Diverging
    /// branches never reach here, matching the ordinary checker's join.
    fn check_branch_tail_not_symbolic(
        &self,
        tail: &Expr,
        tail_expected: Option<HType>,
        tail_env: &Env,
        pos_ctx: Context,
        site: &BranchSite<'_>,
    ) -> Result<(), Diagnostic> {
        if tail_expected.is_none() || matches!(pos_ctx, Context::SymbolicParam(_)) {
            return Ok(());
        }
        if let Some(vt) = self.tail_symbolic_type(tail, tail_env, site, 0)
            && let Some(exp) = tail_expected
            && let Some(expected_ty) = value_htype_to_ast(exp, tail.location)
        {
            return Err(bound_concrete_mismatch(
                &tail.location,
                expected_ty,
                &vt.display(),
            ));
        }
        Ok(())
    }

    /// Symbolic AST type of a branch tail when its value depends on `T`.
    /// Follows nested blocks and `Paren` directly, and falls back to
    /// `expr_type` (which already walks `if`/`match` arm environments) so
    /// pattern bindings of type `T` are visible.
    fn tail_symbolic_type(
        &self,
        expr: &Expr,
        env: &Env,
        site: &BranchSite<'_>,
        depth: usize,
    ) -> Option<Type> {
        if depth > TAIL_TYPE_DEPTH_BUDGET || site.tp.is_empty() {
            return None;
        }
        let mut cur = expr;
        let mut cur_env = env.clone();
        loop {
            match &cur.kind {
                ExprKind::Paren(inner) => cur = inner,
                ExprKind::Block(b) => {
                    if !block_completes(b) {
                        return None;
                    }
                    cur_env = self.env_for_block_statements(b, &cur_env, site.return_ty, site.tp);
                    cur = b.tail.as_ref()?;
                }
                _ => break,
            }
        }
        self.expr_type(cur, &cur_env, site.return_ty, site.tp)
            .filter(|t| type_mentions_param(*t, site.tp))
    }

    fn walk_tail(
        &self,
        tail: &Expr,
        tail_spec: PosSpec,
        expected: Option<HType>,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        if is_branch_expr(tail) {
            let nested = self.walk_branch(tail, tail_spec, site)?;
            return Ok(nested.or(expected));
        }
        self.walk_expr_with_spec(tail, tail_spec, site)
    }

    /// Runs `check_expr_bound` once on a non-branch tail and computes its
    /// concrete `HType` (if independent of `T`), applying the position's
    /// `ResultUse` exit rule.
    fn walk_expr_with_spec(
        &self,
        tail: &Expr,
        spec: PosSpec,
        site: BranchSite<'_>,
    ) -> Result<Option<HType>, Diagnostic> {
        let res = self.check_expr_bound_at_outer(
            tail,
            site.env,
            site.return_ty,
            site.tp,
            site.loop_depth,
            (
                ((spec.ctx, Some(spec.rmode)), spec.opt_inner),
                spec.outer_loc,
            ),
        );
        if spec.rmode == ResultUse::Store && spec.ctx == Context::Value {
            res.map_err(Diagnostic::without_repairs)?;
        } else {
            res?;
        }
        Ok(self.tail_concrete_htype(tail, site.env, site.return_ty, site.tp))
    }

    pub(super) fn tail_concrete_htype(
        &self,
        tail: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        let mut inner = tail;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(
            inner.kind,
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
        ) {
            return None;
        }
        if matches!(inner.kind, ExprKind::Print { .. }) {
            return Some(HType::Unit);
        }
        if self.expr_mentions_unit_call(inner) {
            return Some(HType::Unit);
        }
        let ty = self.expr_type(inner, env, return_ty, tp)?;
        if type_mentions_param(ty, tp) {
            return None;
        }
        resolve_type_pos(ty, self.records, self.functions, Edition::M2, true).ok()
    }

    pub(super) fn expr_mentions_unit_call(&self, inner: &Expr) -> bool {
        if let ExprKind::Call { name, .. } = &inner.kind {
            if self.templates.contains_key(name.as_str()) {
                return self.program.functions[self.templates[name.as_str()]]
                    .return_type
                    .is_none();
            }
            return self.program.functions.iter().any(|f| {
                f.type_param.is_none() && f.name == name.as_str() && f.return_type.is_none()
            });
        }
        false
    }

    fn branch_tail_htype(
        &self,
        body: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<HType> {
        // Best-effort concrete tail type for join tracking after T-mentions.
        self.expr_type(body.tail.as_ref()?, env, return_ty, tp)
            .filter(|t| !type_mentions_param(*t, tp))
            .and_then(|t| resolve_type_pos(t, self.records, self.functions, Edition::M2, true).ok())
    }

    /// Carries an `Option` container element context from an earlier completing
    /// branch tail (`branch_ty` in `Checker::infer_if`) to subsequent branches
    /// when the surrounding position itself does not fix `opt_inner`. Mirrors
    /// the ordinary checker's left-to-right `branch_ty` propagation: an earlier
    /// branch `Option<T>` supplies container context for a later `Option::None`
    /// tail, while a leading `Option::None` without outer context still reports
    /// `E1021`.
    fn prior_option_tail_inner(
        &self,
        current: Option<OptInnerCtx>,
        body: &ast::Block,
        site: &BranchSite<'_>,
    ) -> Option<OptInnerCtx> {
        if current.is_some() || !block_completes(body) {
            return current;
        }
        let t = body.tail.as_ref()?;
        let local = self.env_for_block_statements(body, site.env, site.return_ty, site.tp);
        let ty = self.expr_type(t, &local, site.return_ty, site.tp)?;
        outer_opt_inner_ctx(self.option_inner_ast(ty, site.tp))
    }

    fn push_local_tail_type(
        &self,
        b: &ast::Block,
        base_env: &Env,
        site: BranchSite<'_>,
        opt_inner: Option<OptInnerCtx>,
        out: &mut Vec<(Type, Location)>,
    ) {
        if !block_completes(b) {
            return;
        }
        let local = self.env_for_block_statements(b, base_env, site.return_ty, site.tp);
        let Some(t) = &b.tail else {
            return;
        };
        if let Some(vt) = self.expr_type(t, &local, site.return_ty, site.tp) {
            out.push((vt, t.location));
            return;
        }
        // An `Option` constructor tail with an inner `Option::None` (bare
        // `Option::None`, or nested `Option::Some(Option::None)` etc.) has
        // `TypeState::Pending` from `expr_state`, which would skip it from
        // `branch_tail_types` and hide its known outer `Option<...>` shape.
        // When the enclosing position supplies an `Option` element context
        // (`opt_inner = Some(inner)`), the expected container type is
        // `Option<inner>`: resolving each `None` against that context
        // recovers the branch tail's full type (`Option<inner>`,
        // `Option<Option<...>>`, ... with `None` fixed to its contextual
        // element type) so `check_types_agree_on_param` compares it against
        // sibling branch tails such as `t` (`T`) or `o` (`Option<T>`).
        if matches!(
            self.expr_state(t, &local, site.return_ty, site.tp),
            super::type_state::TypeState::Pending
        ) && let Some(opt_ctx) = opt_inner
            && opt_ctx.belongs_to_outer_tp
        {
            let expected = Type::Option(crate::intern::intern_ast_type(opt_ctx.ty), t.location);
            if let Some(ty) = self.contextual_option_tail_type(t, expected, &local, site, 0) {
                out.push((ty, t.location));
            }
        }
    }

    /// Resolves the AST type of a branch tail whose innermost value is a
    /// context-pending `Option::None`, given the position's expected
    /// `Option<...>` type (`expected`). Preserves every outer `Option`
    /// layer already fixed by `Some(...)` constructors and resolves each
    /// bare `None` to the `Option<inner>` type demanded by its context.
    fn contextual_option_tail_type(
        &self,
        expr: &Expr,
        expected: Type,
        local: &Env,
        site: BranchSite<'_>,
        depth: usize,
    ) -> Option<Type> {
        if depth > TAIL_TYPE_DEPTH_BUDGET {
            return None;
        }
        let mut cur = expr;
        let mut cur_local = local.clone();
        loop {
            if let Some(vt) = self.expr_type(cur, &cur_local, site.return_ty, site.tp) {
                return Some(vt);
            }
            match &cur.kind {
                ExprKind::Paren(inner) => {
                    cur = inner;
                }
                ExprKind::Block(b) => {
                    if !block_completes(b) {
                        return None;
                    }
                    cur_local =
                        self.env_for_block_statements(b, &cur_local, site.return_ty, site.tp);
                    cur = b.tail.as_ref()?;
                }
                ExprKind::If { .. } => {
                    return self.contextual_if_tail_type(
                        cur,
                        expected,
                        (&cur_local, site, depth + 1),
                    );
                }
                ExprKind::Match { .. } => {
                    return self.contextual_match_tail_type(
                        cur,
                        expected,
                        (&cur_local, site, depth + 1),
                    );
                }
                ExprKind::Case {
                    qualifier,
                    case,
                    value,
                    parenthesised,
                    ..
                } => {
                    return self.contextual_case_tail_type(
                        cur,
                        (
                            qualifier.as_deref(),
                            case.as_str(),
                            value.as_deref(),
                            *parenthesised,
                        ),
                        expected,
                        (&cur_local, site, depth),
                    );
                }
                _ => return None,
            }
        }
    }

    fn contextual_if_tail_type(
        &self,
        expr: &Expr,
        expected: Type,
        scope: (&Env, BranchSite<'_>, usize),
    ) -> Option<Type> {
        let (local, site, depth) = scope;
        let ExprKind::If {
            branches,
            else_block,
        } = &expr.kind
        else {
            return None;
        };
        for (_, b) in branches {
            if let Some(ty) = self.contextual_block_tail_type(b, expected, (local, site, depth)) {
                return Some(ty);
            }
        }
        let eb = else_block.as_deref()?;
        self.contextual_block_tail_type(eb, expected, (local, site, depth))
    }

    fn contextual_match_tail_type(
        &self,
        expr: &Expr,
        expected: Type,
        scope: (&Env, BranchSite<'_>, usize),
    ) -> Option<Type> {
        let (local, site, depth) = scope;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = &expr.kind
        else {
            return None;
        };
        let sty = self.expr_type(scrutinee, local, site.return_ty, site.tp);
        for arm in arms {
            if !block_completes(&arm.body) {
                continue;
            }
            let arm_env = self.arm_env_for(sty, arm, local);
            if let Some(ty) =
                self.contextual_block_tail_type(&arm.body, expected, (&arm_env, site, depth))
            {
                return Some(ty);
            }
        }
        None
    }

    fn contextual_case_tail_type(
        &self,
        expr: &Expr,
        case_parts: (Option<&str>, &str, Option<&Expr>, bool),
        expected: Type,
        scope: (&Env, BranchSite<'_>, usize),
    ) -> Option<Type> {
        let (qualifier, case, value, parenthesised) = case_parts;
        let (local, site, depth) = scope;
        if qualifier.unwrap_or("Option") != "Option" {
            return None;
        }
        let Type::Option(inner_ty, _) = expected else {
            return None;
        };
        if case == "None" {
            if value.is_some() || parenthesised {
                return None;
            }
            return Some(expected);
        }
        if case != "Some" {
            return None;
        }
        let payload = value?;
        let inner_resolved =
            self.contextual_option_tail_type(payload, *inner_ty, local, site, depth + 1)?;
        Some(Type::Option(
            crate::intern::intern_ast_type(inner_resolved),
            expr.location,
        ))
    }

    /// Resolves a completing nested block's tail type through
    /// `contextual_option_tail_type` in the block's statement environment.
    /// Non-completing blocks do not participate in branch type joins.
    fn contextual_block_tail_type(
        &self,
        b: &ast::Block,
        expected: Type,
        scope: (&Env, BranchSite<'_>, usize),
    ) -> Option<Type> {
        let (local, site, depth) = scope;
        if !block_completes(b) || depth > TAIL_TYPE_DEPTH_BUDGET {
            return None;
        }
        let tail = b.tail.as_ref()?;
        let b_local = self.env_for_block_statements(b, local, site.return_ty, site.tp);
        self.contextual_option_tail_type(tail, expected, &b_local, site, depth)
    }

    pub(super) fn unit_in_value_pos(
        &self,
        expr: &Expr,
        ctx: Context,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<Diagnostic> {
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        if matches!(
            inner.kind,
            ExprKind::If { .. }
                | ExprKind::Match { .. }
                | ExprKind::Block(_)
                | ExprKind::Print { .. }
        ) {
            return None;
        }
        let want = required_type(ctx)?;
        if want == HType::Unit || is_result_type(want) {
            return None;
        }
        if self.tail_concrete_htype(inner, env, return_ty, tp) == Some(HType::Unit) {
            return Some(super::super::diagnostic::unit_where_value_parenthesised(
                expr.location,
                ctx,
                expr,
            ));
        }
        None
    }
}
