//! AST monomorphization rewriting and internal instance-name isolation.
//!
//! Rewrites generic calls to concrete instance functions. Compiler-minted
//! `__mono_` names avoid every identifier mentioned in source function bodies
//! (`used_names`), so source-level calls to internal instance names survive
//! expansion as unknown callees and are reported by `Checker` (`E1002`) in
//! their own source position and expression context.

use super::super::checker::plain_bridge::{BridgeContext, BridgeLocal, PlainBridge};
use super::*;

impl<'a> Specializer<'a> {
    /// Builds the concrete AST for `program` with generic calls rewritten.
    pub(super) fn run(&mut self) -> Result<ast::Program, Diagnostic> {
        self.check_templates()?;

        // Rewrite non-generic functions first (their discovery order determines
        // initial instance creation order deterministically).
        let mut plain = Vec::new();
        for (orig_idx, f) in self.program.functions.iter().enumerate() {
            if f.type_param.is_none() || f.name == "main" {
                self.rewrite_host_idx.set(Some(orig_idx));
                let mut cloned = f.clone();
                cloned.type_param = None;
                let env = Self::param_env(&cloned.params);
                let rt = cloned.return_type;
                self.rewrite_block(&mut cloned.body, &env, rt, "")?;
                plain.push(cloned);
            }
        }

        let mut expanded = Vec::new();
        while let Some(idx) = self.queue.pop_front() {
            let (template_idx, _, concrete_ast, mangled) = self.instances[idx].clone();
            let template = &self.program.functions[template_idx];
            self.rewrite_host_idx.set(Some(template_idx));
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
            self.rewrite_block(&mut f.body, &env, rt, "")?;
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
    ) -> Result<(), Diagnostic> {
        let local = env.pushed();
        for stmt in &mut block.statements {
            self.rewrite_stmt(stmt, &local, return_ty, tp)?;
        }
        if let Some(tail) = &mut block.tail {
            self.rewrite_expr(tail, &local, return_ty, tp)?;
        }
        Ok(())
    }

    fn rewrite_stmt(
        &mut self,
        stmt: &mut Stmt,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                mutable,
                ..
            } => {
                self.rewrite_expr(init, env, return_ty, tp)?;
                let inferred = match ty {
                    Some(t) => Some(*t),
                    None => self.unannotated_init_type_from_state(
                        self.expr_state(init, env, return_ty, tp),
                    ),
                };
                env.insert_last(name.clone(), BindingInfo::typed(inferred, *mutable));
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
        env: &Env,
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
                    let arm_env = env_with_arm_binding(env, binding);
                    self.rewrite_block(&mut arm.body, &arm_env, return_ty, tp)?;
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
            let inf = self.infer_template_call(
                template_idx,
                args,
                (env, return_ty, tp),
                (*callee_loc, Context::Value, false),
            )?;
            let Some(concrete) = inf.concrete else {
                if let Some(inner) = self.first_template_arg_inner_error(args, env, return_ty) {
                    return Err(inner);
                }
                return Err(cannot_infer(&expr.location, name, tname));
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
        }
        Ok(())
    }

    /// Builds a concrete-only function table and name map for the ordinary
    /// `Checker` when probing template arguments during AST rewriting:
    /// non-generic functions plus already-created monomorphized instances
    /// (substituted parameter/return types, mangled instance names, no `T`),
    /// never template declarations themselves.
    fn rewrite_arg_checker_function_view(&self) -> (ast::Program, HashMap<String, usize>) {
        let mut view_functions: Vec<ast::Function> = Vec::new();
        let mut view_names: HashMap<String, usize> = HashMap::new();
        for f in &self.program.functions {
            if f.type_param.is_some() {
                continue;
            }
            let mut plain_fn = f.clone();
            plain_fn.type_param = None;
            let idx = view_functions.len();
            view_names.insert(plain_fn.name.clone(), idx);
            view_functions.push(plain_fn);
        }
        for inst in &self.instances {
            let template = &self.program.functions[inst.0];
            let Some(tparam) = template.type_param.as_ref() else {
                continue;
            };
            let mut inst_fn = template.clone();
            inst_fn.name = inst.3.clone();
            inst_fn.type_param = None;
            for param in &mut inst_fn.params {
                param.ty = subst_type(param.ty, &tparam.name, inst.2);
            }
            if let Some(rt) = inst_fn.return_type {
                inst_fn.return_type = Some(subst_type(rt, &tparam.name, inst.2));
            }
            let idx = view_functions.len();
            view_names.insert(inst.3.clone(), idx);
            view_functions.push(inst_fn);
        }
        let program = ast::Program {
            records: self.program.records.clone(),
            variants: self.program.variants.clone(),
            functions: view_functions,
        };
        (program, view_names)
    }

    /// Before reporting `E1138` (cannot infer `T` from the arguments), checks
    /// each already-rewritten argument with the ordinary `Checker` in
    /// `Context::Value` so an inner semantic error in the argument itself
    /// (`E1002` unknown function, `E1119` field on a non-record, `E1132`/`E1133`
    /// misuse of `?`, etc.) is reported at its own position instead of being
    /// masked by outer template inference failure.
    ///
    /// Unit-producing and `print` positions (`E1105`/`E1111`), context-dependent
    /// `Option::None`/`Result` constructors without an expected type
    /// (`E1021`/`E1135`), and `Result` storage rules (`E1130`/`E1131`) stay
    /// with `infer_template_call` and instantiation, so template `Copy` and
    /// `Option::None` inference rules (`E1137`/`E1138`) are kept.
    /// Already-rewritten `__mono_` instance calls are registered in a temporary
    /// function table so they are never misreported as unknown functions and
    /// never leak mangled names into diagnostics.
    fn first_template_arg_inner_error(
        &self,
        args: &[Expr],
        env: &Env,
        return_ty: Option<Type>,
    ) -> Option<Diagnostic> {
        if args.is_empty() || self.program.functions.is_empty() {
            return None;
        }
        let (view_program, view_names) = self.rewrite_arg_checker_function_view();
        let host_idx = self.rewrite_host_idx.get().unwrap_or(0);
        let mut host_fn = self.program.functions[host_idx].clone();
        host_fn.type_param = None;
        host_fn.return_type = return_ty;
        let summary = super::super::flow::body_summary(&host_fn.body, &host_fn.name);

        let return_type = match return_ty {
            None => HType::Unit,
            Some(rt) => resolve_type_pos(rt, self.records, self.functions, Edition::M2, true)
                .unwrap_or(HType::Unit),
        };
        let mut local_scopes: Vec<HashMap<String, BridgeLocal>> = Vec::new();
        for frame in env.frames() {
            let mut map = HashMap::new();
            for (name, b) in frame.log().iter() {
                if let Some(t) = b.ty
                    && let Ok(ht) =
                        resolve_type_pos(t, self.records, self.functions, Edition::M2, false)
                    && ht != HType::Unit
                {
                    map.insert(
                        name.clone(),
                        BridgeLocal {
                            ty: ht,
                            placeholder_ty: false,
                            mutable: b.mutable,
                            parameter: b.parameter,
                        },
                    );
                }
            }
            local_scopes.push(map);
        }

        for arg in args {
            // Fresh bridge per argument: this runs at most once per compilation
            // (immediately before returning an error) and avoids carrying
            // temporary block/statement `uses` or scope state across arguments.
            let ctx = BridgeContext {
                program: &view_program,
                names: &view_names,
                records: self.records,
                function: &host_fn,
                return_type,
                symbolic_return_type: false,
                body_summary: summary,
            };
            let mut bridge = PlainBridge::new(ctx, &local_scopes, 0);
            if let Err(d) =
                bridge.infer_with_use(arg, Context::Value, ResultUse::Store, arg.location)
                && !matches!(
                    d.code,
                    codes::E1021
                        | codes::E1105
                        | codes::E1111
                        | codes::E1130
                        | codes::E1131
                        | codes::E1135
                )
            {
                return Some(d);
            }
        }
        None
    }
}
