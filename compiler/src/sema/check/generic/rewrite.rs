//! AST monomorphization rewriting and internal instance-name isolation.
//!
//! Rewrites generic calls to concrete instance functions. Compiler-minted
//! `__mono_` names avoid every identifier mentioned in source function bodies
//! (`used_names`), so source-level calls to internal instance names survive
//! expansion as unknown callees and are reported by `Checker` (`E1002`) in
//! their own source position and expression context.

use super::*;

impl<'a> Specializer<'a> {
    /// Builds the concrete AST for `program` with generic calls rewritten,
    /// together with deferred uninferable-template-call records for
    /// `Checker` to resolve in source/evaluation order after expansion.
    pub(super) fn run(
        &mut self,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<ast::Program, Diagnostic> {
        self.check_templates()?;

        // Rewrite non-generic functions first (their discovery order determines
        // initial instance creation order deterministically).
        let mut plain = Vec::new();
        for f in &self.program.functions {
            if f.type_param.is_none() || f.name == "main" {
                let mut cloned = f.clone();
                cloned.type_param = None;
                let env = Self::param_env(&cloned.params);
                let rt = cloned.return_type;
                self.rewrite_block(&mut cloned.body, &env, rt, "", deferred)?;
                plain.push(cloned);
            }
        }

        let mut expanded = Vec::new();
        while let Some(idx) = self.queue.pop_front() {
            let (template_idx, _, concrete_ast, mangled) = self.instances[idx].clone();
            let template = &self.program.functions[template_idx];
            let tp_name = template
                .type_param
                .as_ref()
                .map(|tp| tp.name.as_str())
                .unwrap_or("");
            let mut f = template.clone();
            f.name = mangled;
            f.type_param = None;
            for param in &mut f.params {
                param.ty = subst_type(param.ty, tp_name, concrete_ast);
            }
            if let Some(rt) = f.return_type {
                f.return_type = Some(subst_type(rt, tp_name, concrete_ast));
            }
            subst_let_types_in_block(&mut f.body, tp_name, concrete_ast);
            let env = Self::param_env(&f.params);
            let rt = f.return_type;
            self.rewrite_block(&mut f.body, &env, rt, "", deferred)?;
            expanded.push(f);
        }

        let mut functions = plain;
        functions.extend(expanded);
        Ok(ast::Program {
            records: self.program.records.clone(),
            variants: self.program.variants.clone(),
            functions,
        })
    }

    /// Rewrites `block` in place and returns its `TypeState` computed over
    /// the same statements and bindings that rewriting visited. Computing
    /// child states bottom-up once means an enclosing unannotated `let`
    /// initializer never re-runs `expr_state` over nested initializer blocks.
    ///
    /// Every statement and the tail are always rewritten before consulting
    /// `block_completes`: a never-completing block (for example one whose tail
    /// is `if c { return 1; } else { return first(t, 2); }`) still needs every
    /// inner generic call rewritten to its monomorphized instance.
    fn rewrite_block(
        &mut self,
        block: &mut ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<super::type_state::TypeState, Diagnostic> {
        use super::type_state::TypeState;
        let local = env.pushed();
        for stmt in &mut block.statements {
            self.rewrite_stmt(stmt, &local, return_ty, tp, deferred)?;
        }
        let tail_state = match &mut block.tail {
            Some(tail) => self.rewrite_expr(tail, &local, return_ty, tp, deferred)?,
            None => TypeState::Unit,
        };
        Ok(if super::super::flow::block_completes(block) {
            tail_state
        } else {
            TypeState::Never
        })
    }

    fn rewrite_stmt(
        &mut self,
        stmt: &mut Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                mutable,
                ..
            } => {
                let init_state = self.rewrite_expr(init, env, return_ty, tp, deferred)?;
                let inferred = match ty {
                    Some(t) => Some(*t),
                    None => self.unannotated_init_type_from_state(init_state),
                };
                env.insert_last(name.clone(), BindingInfo::typed(inferred, *mutable));
            }
            Stmt::Assign { value, .. } => {
                self.rewrite_expr(value, env, return_ty, tp, deferred)?;
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    self.rewrite_expr(cond, env, return_ty, tp, deferred)?;
                    self.rewrite_block(b, env, return_ty, tp, deferred)?;
                }
                if let Some(b) = else_block {
                    self.rewrite_block(b, env, return_ty, tp, deferred)?;
                }
            }
            Stmt::While { cond, body } => {
                self.rewrite_expr(cond, env, return_ty, tp, deferred)?;
                self.rewrite_block(body, env, return_ty, tp, deferred)?;
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                self.rewrite_block(body, env, return_ty, tp, deferred)?;
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.rewrite_expr(v, env, return_ty, tp, deferred)?;
                }
            }
            Stmt::Discard { expr, .. } | Stmt::Expr { expr } => {
                self.rewrite_expr(expr, env, return_ty, tp, deferred)?;
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
        Ok(())
    }

    /// Rewrites `expr` in place and returns its `TypeState`, reusing child
    /// states for `Paren`, `Block`, `If`, `Match`, `Field`, `Propagate` and
    /// `Option` constructors so nested initializer blocks are never scanned
    /// again by an enclosing unannotated `let`.
    fn rewrite_expr(
        &mut self,
        expr: &mut Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<super::type_state::TypeState, Diagnostic> {
        use super::type_state::TypeState;
        let loc = expr.location;
        let state = match &mut expr.kind {
            ExprKind::Paren(inner) => self.rewrite_expr(inner, env, return_ty, tp, deferred)?,
            ExprKind::Block(b) => self.rewrite_block(b, env, return_ty, tp, deferred)?,
            ExprKind::Propagate { operand, .. } => {
                let inner = self.rewrite_expr(operand, env, return_ty, tp, deferred)?;
                self.propagate_state_from(inner, tp)
            }
            ExprKind::Field { base, name, .. } => {
                let base_state = self.rewrite_expr(base, env, return_ty, tp, deferred)?;
                self.field_state_from(base_state, name, loc)
            }
            ExprKind::Case {
                qualifier,
                case,
                value,
                ..
            } => {
                let value_state = match value.as_deref_mut() {
                    Some(v) => self.rewrite_expr(v, env, return_ty, tp, deferred)?,
                    None => TypeState::Pending,
                };
                self.case_state_from(qualifier.as_deref(), case, value_state, return_ty, tp, loc)
            }
            ExprKind::If {
                branches,
                else_block,
            } => {
                let mut first_completing = None;
                for (cond, b) in branches.iter_mut() {
                    self.rewrite_expr(cond, env, return_ty, tp, deferred)?;
                    let b_state = self.rewrite_block(b, env, return_ty, tp, deferred)?;
                    if first_completing.is_none() && super::super::flow::block_completes(b) {
                        first_completing = Some(b_state);
                    }
                }
                if let Some(eb) = else_block.as_deref_mut() {
                    let eb_state = self.rewrite_block(eb, env, return_ty, tp, deferred)?;
                    if first_completing.is_none() && super::super::flow::block_completes(eb) {
                        first_completing = Some(eb_state);
                    }
                }
                first_completing.unwrap_or(TypeState::Never)
            }
            ExprKind::Match { .. } => {
                self.rewrite_match_expr(expr, env, return_ty, tp, deferred)?
            }
            ExprKind::Unary { operand, .. } => {
                self.rewrite_expr(operand, env, return_ty, tp, deferred)?;
                self.leaf_state_after_rewrite(expr, env, return_ty, tp)
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.rewrite_expr(lhs, env, return_ty, tp, deferred)?;
                self.rewrite_expr(rhs, env, return_ty, tp, deferred)?;
                self.leaf_state_after_rewrite(expr, env, return_ty, tp)
            }
            ExprKind::Print { args, .. } => {
                for a in args {
                    self.rewrite_expr(a, env, return_ty, tp, deferred)?;
                }
                TypeState::Unit
            }
            ExprKind::Construct { fields, .. } => {
                for f in fields {
                    self.rewrite_expr(&mut f.value, env, return_ty, tp, deferred)?;
                }
                self.leaf_state_after_rewrite(expr, env, return_ty, tp)
            }
            ExprKind::Call { .. } => {
                self.rewrite_call(expr, env, return_ty, tp, deferred)?;
                self.leaf_state_after_rewrite(expr, env, return_ty, tp)
            }
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {
                self.leaf_state_after_rewrite(expr, env, return_ty, tp)
            }
        };
        Ok(state)
    }

    fn rewrite_match_expr(
        &mut self,
        expr: &mut Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<super::type_state::TypeState, Diagnostic> {
        use super::type_state::TypeState;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = &mut expr.kind
        else {
            return Ok(TypeState::Pending);
        };
        let scrut_state = self.rewrite_expr(scrutinee, env, return_ty, tp, deferred)?;
        let sty = scrut_state.ast_type();
        let mut first_completing = None;
        for arm in arms.iter_mut() {
            let binding = arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
            let arm_env = env_with_arm_binding(env, binding);
            let arm_state = self.rewrite_block(&mut arm.body, &arm_env, return_ty, tp, deferred)?;
            if first_completing.is_none() && super::super::flow::block_completes(&arm.body) {
                first_completing = Some(arm_state);
            }
        }
        Ok(first_completing.unwrap_or(TypeState::Never))
    }

    fn rewrite_call(
        &mut self,
        expr: &mut Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<(), Diagnostic> {
        let ExprKind::Call {
            name,
            args,
            callee_loc,
            close_loc,
        } = &mut expr.kind
        else {
            return Ok(());
        };
        // Non-template callees (known functions, unknown names, records,
        // local variables) keep their own name and are validated by
        // `Checker::check_call` (callee existence and arity before any
        // argument expression). Their arguments still contain calls to
        // templates (for example `take_int(id(1))`), so rewrite the argument
        // subtrees first and leave the outer callee untouched.
        if !self.templates.contains_key(name.as_str()) {
            for a in args.iter_mut() {
                self.rewrite_expr(a, env, return_ty, tp, deferred)?;
            }
            return Ok(());
        }
        let template_idx = self.templates[name.as_str()];
        let tname = self.program.functions[template_idx]
            .type_param
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("");
        // Template arity and argument-inference results are evaluated here so
        // monomorphized instances exist, but any diagnostic from them is held
        // in a deferred record instead of being raised during AST rewriting.
        // `Checker` then checks enclosing callees, enclosing arity, and
        // argument expressions in source order under real `Context`, loop
        // depth and template symbols before emitting any deferred error.
        let arity_error = self
            .check_template_arity(
                &self.program.functions[template_idx],
                args.len(),
                (*callee_loc, Context::Value, false),
            )
            .err();
        for a in args.iter_mut() {
            self.rewrite_expr(a, env, return_ty, tp, deferred)?;
        }
        let (concrete, mut fallback) = if arity_error.is_some() {
            (None, None)
        } else {
            match self.infer_template_call(
                template_idx,
                args,
                (env, return_ty, tp),
                (*callee_loc, Context::Value, false),
            ) {
                Ok(inf) => (inf.concrete, None),
                Err(d) => (None, Some(d)),
            }
        };
        // Instance materialization failures (`E1137` non-`Copy`, unresolved type,
        // `E1140` instance limit) join the same deferred path as inference and
        // arity failures, so `Checker` reports enclosing unknown callees
        // (`E1002`), arity (`E1103`) and earlier source-order argument errors
        // before the instance-bound error (`docs/spec/diagnostics.md`).
        if let Some(c) = concrete {
            match self.ensure_instance(template_idx, c, *callee_loc) {
                Ok(inst_idx) => {
                    let new_name = self.instances[inst_idx].3.clone();
                    let new_args = std::mem::take(args);
                    expr.kind = ExprKind::Call {
                        name: new_name,
                        callee_loc: *callee_loc,
                        args: new_args,
                        close_loc: *close_loc,
                    };
                    return Ok(());
                }
                Err(d) => fallback = Some(d),
            }
        }
        let cl = *callee_loc;
        let sentinel = self.defer_call(
            deferred,
            args,
            (name.as_str(), tname),
            (arity_error, fallback),
        );
        expr.kind = ExprKind::Var {
            name: sentinel,
            name_loc: cl,
        };
        Ok(())
    }

    fn defer_call(
        &mut self,
        deferred: &mut Vec<super::DeferredGenericCall>,
        args: &mut Vec<Expr>,
        names: (&str, &str),
        errors: (Option<Diagnostic>, Option<Diagnostic>),
    ) -> String {
        let (template_name, param_name) = names;
        let (arity_error, fallback) = errors;
        let sentinel = self.next_deferred_sentinel();
        self.deferred_sentinels.insert(sentinel.clone());
        deferred.push(super::DeferredGenericCall {
            sentinel: sentinel.clone(),
            args: std::mem::take(args),
            template_name: template_name.to_string(),
            param_name: param_name.to_string(),
            arity_error,
            fallback,
        });
        sentinel
    }

    /// Returns a fresh variable name never mentioned anywhere in the source
    /// program (functions, records, parameters, locals or callees) and never
    /// reused across deferred calls, so it can never collide with a real
    /// binding and resolves to a unique `DeferredGenericCall` entry.
    fn next_deferred_sentinel(&mut self) -> String {
        loop {
            let n = self.next_counter;
            self.next_counter += 1;
            let candidate = format!("__reef_defer_infer_{n}");
            if self.used_names.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}
