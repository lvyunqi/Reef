//! AST monomorphization rewriting and internal instance-name isolation.
//!
//! Rewrites generic calls to concrete instance functions and rejects any
//! source-level calls to compiler-generated instance names. Split from
//! `generic.rs` to separate AST expansion from precheck and unification.

use super::*;

impl<'a> Specializer<'a> {
    /// Builds the concrete AST for `program` with generic calls rewritten.
    pub(super) fn run(&mut self) -> Result<ast::Program, Diagnostic> {
        self.check_templates()?;

        // Rewrite non-generic functions first (their discovery order determines
        // initial instance creation order deterministically).
        let mut plain = Vec::new();
        for f in &self.program.functions {
            if f.type_param.is_none() || f.name == "main" {
                let mut cloned = f.clone();
                cloned.type_param = None;
                let mut env = Self::param_env(&cloned.params);
                let rt = cloned.return_type;
                self.rewrite_block(&mut cloned.body, &mut env, rt, "")?;
                plain.push(cloned);
            }
        }

        let mut expanded = Vec::new();
        while let Some(idx) = self.queue.pop_front() {
            let (template_idx, type_id, mangled) = self.instances[idx].clone();
            let concrete = type_id.htype();
            let concrete_ast = htype_to_type(concrete, Location::start());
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
            let mut env = Self::param_env(&f.params);
            let rt = f.return_type;
            self.rewrite_block(&mut f.body, &mut env, rt, "")?;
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
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let mut local = env.clone();
        local.push(HashMap::new());
        for stmt in &mut block.statements {
            self.rewrite_stmt(stmt, &mut local, return_ty, tp)?;
        }
        if let Some(tail) = &mut block.tail {
            self.rewrite_expr(tail, &mut local, return_ty, tp)?;
        }
        Ok(())
    }

    fn rewrite_stmt(
        &mut self,
        stmt: &mut Stmt,
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let { name, ty, init, .. } => {
                self.rewrite_expr(init, env, return_ty, tp)?;
                let inferred = ty.or_else(|| self.expr_type(init, env, return_ty, tp));
                if let Some(t) = inferred
                    && let Some(top) = env.last_mut()
                {
                    top.insert(name.clone(), BindingInfo::local(t, false));
                }
            }
            Stmt::Assign { value, .. } => self.rewrite_expr(value, env, return_ty, tp)?,
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    self.rewrite_expr(cond, env, return_ty, tp)?;
                    self.rewrite_block(b, env, return_ty, tp)?;
                }
                if let Some(b) = else_block {
                    self.rewrite_block(b, env, return_ty, tp)?;
                }
            }
            Stmt::While { cond, body } => {
                self.rewrite_expr(cond, env, return_ty, tp)?;
                self.rewrite_block(body, env, return_ty, tp)?;
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                self.rewrite_block(body, env, return_ty, tp)?;
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.rewrite_expr(v, env, return_ty, tp)?;
                }
            }
            Stmt::Discard { expr, .. } | Stmt::Expr { expr } => {
                self.rewrite_expr(expr, env, return_ty, tp)?;
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
        Ok(())
    }

    fn rewrite_expr(
        &mut self,
        expr: &mut Expr,
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match &mut expr.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
            ExprKind::Paren(inner) | ExprKind::Unary { operand: inner, .. } => {
                self.rewrite_expr(inner, env, return_ty, tp)?;
            }
            ExprKind::Field { base, .. } => self.rewrite_expr(base, env, return_ty, tp)?,
            ExprKind::Propagate { operand, .. } => {
                self.rewrite_expr(operand, env, return_ty, tp)?
            }
            ExprKind::Case { value: Some(v), .. } => self.rewrite_expr(v, env, return_ty, tp)?,
            ExprKind::Case { .. } => {}
            ExprKind::Binary { lhs, rhs, .. } => {
                self.rewrite_expr(lhs, env, return_ty, tp)?;
                self.rewrite_expr(rhs, env, return_ty, tp)?;
            }
            ExprKind::Print { args, .. } => {
                for a in args {
                    self.rewrite_expr(a, env, return_ty, tp)?;
                }
            }
            ExprKind::Construct { fields, .. } => {
                for f in fields {
                    self.rewrite_expr(&mut f.value, env, return_ty, tp)?;
                }
            }
            ExprKind::Call { .. } => {
                self.rewrite_call(expr, env, return_ty, tp)?;
            }
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    self.rewrite_expr(cond, env, return_ty, tp)?;
                    self.rewrite_block(b, env, return_ty, tp)?;
                }
                if let Some(b) = else_block {
                    self.rewrite_block(b, env, return_ty, tp)?;
                }
            }
            ExprKind::Block(b) => {
                self.rewrite_block(b, env, return_ty, tp)?;
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                self.rewrite_expr(scrutinee, env, return_ty, tp)?;
                let sty = self.expr_type(scrutinee, env, return_ty, tp);
                for arm in arms {
                    let binding =
                        arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
                    let mut arm_env = env_with_arm_binding(env, binding);
                    self.rewrite_block(&mut arm.body, &mut arm_env, return_ty, tp)?;
                }
            }
        }
        Ok(())
    }

    fn rewrite_call(
        &mut self,
        expr: &mut Expr,
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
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
        for a in args.iter_mut() {
            self.rewrite_expr(a, env, return_ty, tp)?;
        }
        if self.templates.contains_key(name.as_str()) {
            let template_idx = self.templates[name.as_str()];
            let tname = self.program.functions[template_idx]
                .type_param
                .as_ref()
                .map(|p| p.name.as_str())
                .unwrap_or("");
            let inf =
                self.infer_template_call(template_idx, *callee_loc, args, env, return_ty, tp)?;
            let Some(concrete) = inf.concrete else {
                return Err(cannot_infer(&expr.location, name, tname));
            };
            let inst_idx = self.ensure_instance(template_idx, concrete, *callee_loc)?;
            let new_name = self.instances[inst_idx].2.clone();
            let new_args = std::mem::take(args);
            let cl = *callee_loc;
            let cls = *close_loc;
            expr.kind = ExprKind::Call {
                name: new_name,
                callee_loc: cl,
                args: new_args,
                close_loc: cls,
            };
        }
        Ok(())
    }
}

pub(super) fn reject_internal_instance_calls(
    program: &ast::Program,
    names: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    for f in &program.functions {
        reject_internal_calls_in_block(&f.body, names)?;
    }
    Ok(())
}

fn reject_internal_calls_in_block(
    block: &ast::Block,
    names: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    for stmt in &block.statements {
        reject_internal_calls_in_stmt(stmt, names)?;
    }
    if let Some(tail) = &block.tail {
        reject_internal_calls_in_expr(tail, names)?;
    }
    Ok(())
}

fn reject_internal_calls_in_stmt(
    stmt: &Stmt,
    names: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    match stmt {
        Stmt::Let { init, .. }
        | Stmt::Assign { value: init, .. }
        | Stmt::Discard { expr: init, .. }
        | Stmt::Expr { expr: init } => reject_internal_calls_in_expr(init, names)?,
        Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, b) in branches {
                reject_internal_calls_in_expr(cond, names)?;
                reject_internal_calls_in_block(b, names)?;
            }
            if let Some(b) = else_block {
                reject_internal_calls_in_block(b, names)?;
            }
        }
        Stmt::While { cond, body } => {
            reject_internal_calls_in_expr(cond, names)?;
            reject_internal_calls_in_block(body, names)?;
        }
        Stmt::Loop { body } | Stmt::Block(body) => reject_internal_calls_in_block(body, names)?,
        Stmt::Return { value, .. } => {
            if let Some(v) = value {
                reject_internal_calls_in_expr(v, names)?;
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
    Ok(())
}

fn reject_internal_calls_in_expr(
    expr: &Expr,
    names: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    match &expr.kind {
        ExprKind::Call {
            name,
            args,
            callee_loc,
            ..
        } => {
            for a in args {
                reject_internal_calls_in_expr(a, names)?;
            }
            if !names.contains_key(name.as_str()) && name.contains("__mono_") {
                return Err(unknown_callee(callee_loc, name, Context::Value));
            }
        }
        ExprKind::Paren(inner)
        | ExprKind::Unary { operand: inner, .. }
        | ExprKind::Propagate { operand: inner, .. } => {
            reject_internal_calls_in_expr(inner, names)?;
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            reject_internal_calls_in_expr(lhs, names)?;
            reject_internal_calls_in_expr(rhs, names)?;
        }
        ExprKind::Print { args, .. } => {
            for a in args {
                reject_internal_calls_in_expr(a, names)?;
            }
        }
        ExprKind::Construct { fields, .. } => {
            for field in fields {
                reject_internal_calls_in_expr(&field.value, names)?;
            }
        }
        ExprKind::Case { value, .. } => {
            if let Some(v) = value {
                reject_internal_calls_in_expr(v, names)?;
            }
        }
        ExprKind::Field { base, .. } => reject_internal_calls_in_expr(base, names)?,
        ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, b) in branches {
                reject_internal_calls_in_expr(cond, names)?;
                reject_internal_calls_in_block(b, names)?;
            }
            if let Some(b) = else_block {
                reject_internal_calls_in_block(b, names)?;
            }
        }
        ExprKind::Block(b) => reject_internal_calls_in_block(b, names)?,
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            reject_internal_calls_in_expr(scrutinee, names)?;
            for arm in arms {
                reject_internal_calls_in_block(&arm.body, names)?;
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
    }
    Ok(())
}
