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

    fn rewrite_block(
        &mut self,
        block: &mut ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<(), Diagnostic> {
        let local = env.pushed();
        for stmt in &mut block.statements {
            self.rewrite_stmt(stmt, &local, return_ty, tp, deferred)?;
        }
        if let Some(tail) = &mut block.tail {
            self.rewrite_expr(tail, &local, return_ty, tp, deferred)?;
        }
        Ok(())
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
                self.rewrite_expr(init, env, return_ty, tp, deferred)?;
                let inferred = match ty {
                    Some(t) => Some(*t),
                    None => self.unannotated_init_type_from_state(
                        self.expr_state(init, env, return_ty, tp),
                    ),
                };
                env.insert_last(name.clone(), BindingInfo::typed(inferred, *mutable));
            }
            Stmt::Assign { value, .. } => self.rewrite_expr(value, env, return_ty, tp, deferred)?,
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

    fn rewrite_expr(
        &mut self,
        expr: &mut Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        deferred: &mut Vec<super::DeferredGenericCall>,
    ) -> Result<(), Diagnostic> {
        match &mut expr.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
            ExprKind::Paren(inner) | ExprKind::Unary { operand: inner, .. } => {
                self.rewrite_expr(inner, env, return_ty, tp, deferred)?;
            }
            ExprKind::Field { base, .. } => {
                self.rewrite_expr(base, env, return_ty, tp, deferred)?
            }
            ExprKind::Propagate { operand, .. } => {
                self.rewrite_expr(operand, env, return_ty, tp, deferred)?
            }
            ExprKind::Case { value: Some(v), .. } => {
                self.rewrite_expr(v, env, return_ty, tp, deferred)?
            }
            ExprKind::Case { .. } => {}
            ExprKind::Binary { lhs, rhs, .. } => {
                self.rewrite_expr(lhs, env, return_ty, tp, deferred)?;
                self.rewrite_expr(rhs, env, return_ty, tp, deferred)?;
            }
            ExprKind::Print { args, .. } => {
                for a in args {
                    self.rewrite_expr(a, env, return_ty, tp, deferred)?;
                }
            }
            ExprKind::Construct { fields, .. } => {
                for f in fields {
                    self.rewrite_expr(&mut f.value, env, return_ty, tp, deferred)?;
                }
            }
            ExprKind::Call { .. } => {
                self.rewrite_call(expr, env, return_ty, tp, deferred)?;
            }
            ExprKind::If {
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
            ExprKind::Block(b) => {
                self.rewrite_block(b, env, return_ty, tp, deferred)?;
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.rewrite_expr(scrutinee, env, return_ty, tp, deferred)?;
                let sty = self.expr_type(scrutinee, env, return_ty, tp);
                for arm in arms {
                    let binding =
                        arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
                    let arm_env = env_with_arm_binding(env, binding);
                    self.rewrite_block(&mut arm.body, &arm_env, return_ty, tp, deferred)?;
                }
            }
        }
        Ok(())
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
        let (concrete, fallback) = if arity_error.is_some() {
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
        let Some(concrete) = concrete else {
            let sentinel = self.next_deferred_sentinel();
            self.deferred_sentinels.insert(sentinel.clone());
            deferred.push(super::DeferredGenericCall {
                sentinel: sentinel.clone(),
                args: std::mem::take(args),
                template_name: name.clone(),
                param_name: tname.to_string(),
                arity_error,
                fallback,
            });
            let cl = *callee_loc;
            expr.kind = ExprKind::Var {
                name: sentinel,
                name_loc: cl,
            };
            return Ok(());
        };
        let inst_idx = self.ensure_instance(template_idx, concrete, *callee_loc)?;
        let new_name = self.instances[inst_idx].3.clone();
        let new_args = std::mem::take(args);
        let cl = *callee_loc;
        let cls = *close_loc;
        expr.kind = ExprKind::Call {
            name: new_name,
            callee_loc: cl,
            args: new_args,
            close_loc: cls,
        };
        Ok(())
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
