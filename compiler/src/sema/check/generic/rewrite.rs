//! AST monomorphization rewriting and internal instance-name isolation.
//!
//! Rewrites generic calls to concrete instance functions and rejects any
//! source-level calls to compiler-generated instance names. Split from
//! `generic.rs` to separate AST expansion from precheck and unification.

use super::super::checker::plain_bridge::{BridgeContext, BridgeLocal, PlainBridge};
use super::*;

impl<'a> Specializer<'a> {
    /// Builds the concrete AST for `program` with generic calls rewritten.
    pub(super) fn run(&mut self) -> Result<ast::Program, Diagnostic> {
        self.check_templates()?;
        reject_non_call_template_names(
            self.program,
            &self.templates,
            self.records,
            self.functions,
        )?;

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

/// Rejects non-call uses of a generic template's name inside non-generic
/// function bodies before `Specializer::run` erases template declarations
/// from the expanded program (`E1008` for value/assignment, `E1120` for named
/// construction). Local bindings shadow the template name (REQ-024).
pub(super) fn reject_non_call_template_names(
    program: &ast::Program,
    templates: &HashMap<String, usize>,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
) -> Result<(), Diagnostic> {
    let mut scopes: Vec<HashSet<String>> = vec![HashSet::new()];
    for f in &program.functions {
        if f.type_param.is_some() && f.name != "main" {
            continue;
        }
        scopes[0].clear();
        for p in &f.params {
            scopes[0].insert(p.name.clone());
        }
        let ctx = NcCtx {
            program,
            templates,
            records,
            functions,
        };
        scan_nc_block(&f.body, ctx, &mut scopes)?;
    }
    Ok(())
}

fn nc_shadowed(scopes: &[HashSet<String>], name: &str) -> bool {
    scopes.iter().rev().any(|s| s.contains(name))
}

fn nc_template_return_htype(
    f: &ast::Function,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
) -> Result<HType, Diagnostic> {
    match f.return_type {
        None => Ok(HType::Unit),
        Some(rt) => resolve_type_pos(rt, records, functions, Edition::M2, true),
    }
}

#[derive(Clone, Copy)]
struct NcCtx<'a> {
    program: &'a ast::Program,
    templates: &'a HashMap<String, usize>,
    records: &'a RecordTable,
    functions: &'a HashMap<String, usize>,
}

fn scan_nc_block(
    block: &ast::Block,
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    scopes.push(HashSet::new());
    for stmt in &block.statements {
        scan_nc_stmt(stmt, ctx, scopes)?;
    }
    if let Some(t) = &block.tail {
        scan_nc_expr(t, ctx, scopes)?;
    }
    scopes.pop();
    Ok(())
}

fn scan_nc_stmt(
    stmt: &Stmt,
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    match stmt {
        Stmt::Let { name, init, .. } => {
            scan_nc_expr(init, ctx, scopes)?;
            if let Some(last) = scopes.last_mut() {
                last.insert(name.clone());
            }
        }
        Stmt::Assign {
            name,
            name_loc,
            value,
        } => {
            if !nc_shadowed(scopes, name) && ctx.templates.contains_key(name.as_str()) {
                return Err(
                    super::super::name_diagnostic::function_as_assignment_target(name_loc, name),
                );
            }
            scan_nc_expr(value, ctx, scopes)?;
        }
        Stmt::If {
            branches,
            else_block,
        } => {
            for (c, b) in branches {
                scan_nc_expr(c, ctx, scopes)?;
                scan_nc_block(b, ctx, scopes)?;
            }
            if let Some(b) = else_block {
                scan_nc_block(b, ctx, scopes)?;
            }
        }
        Stmt::While { cond, body } => {
            scan_nc_expr(cond, ctx, scopes)?;
            scan_nc_block(body, ctx, scopes)?;
        }
        Stmt::Loop { body } | Stmt::Block(body) => {
            scan_nc_block(body, ctx, scopes)?;
        }
        Stmt::Return { value, .. } => {
            if let Some(v) = value {
                scan_nc_expr(v, ctx, scopes)?;
            }
        }
        Stmt::Discard { expr, .. } | Stmt::Expr { expr } => {
            scan_nc_expr(expr, ctx, scopes)?;
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
    Ok(())
}

fn scan_nc_construct(
    site: (&str, &Location, &[ast::FieldInit]),
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    let (name, name_loc, fields) = site;
    if !nc_shadowed(scopes, name)
        && let Some(&idx) = ctx.templates.get(name)
    {
        let f = &ctx.program.functions[idx];
        let ct = f.type_param.as_ref().map(|p| p.name.as_str()).unwrap_or("");
        let samples: Vec<String> = f
            .params
            .iter()
            .map(|param| Specializer::param_sample_text(param.ty, ctx.records, ct))
            .collect();
        let call = format!("{name}({})", samples.join(", "));
        let loc = fields.first().map_or(*name_loc, |fl| fl.name_loc);
        return Err(super::super::record_diagnostic::named_function(
            &loc, name, &call,
        ));
    }
    for fl in fields {
        scan_nc_expr(&fl.value, ctx, scopes)?;
    }
    Ok(())
}

fn scan_nc_branch(
    branches: &[(Expr, ast::Block)],
    else_block: Option<&ast::Block>,
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    for (c, b) in branches {
        scan_nc_expr(c, ctx, scopes)?;
        scan_nc_block(b, ctx, scopes)?;
    }
    if let Some(b) = else_block {
        scan_nc_block(b, ctx, scopes)?;
    }
    Ok(())
}

fn scan_nc_match_arms(
    arms: &[ast::MatchArm],
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    for arm in arms {
        scopes.push(HashSet::new());
        if let PatternKind::Case {
            binding: Some((bname, _)),
            ..
        } = &arm.pattern.kind
            && let Some(last) = scopes.last_mut()
        {
            last.insert(bname.clone());
        }
        scan_nc_block(&arm.body, ctx, scopes)?;
        scopes.pop();
    }
    Ok(())
}

fn scan_nc_var(
    name: &str,
    name_loc: &Location,
    ctx: NcCtx<'_>,
    scopes: &[HashSet<String>],
) -> Result<(), Diagnostic> {
    if !nc_shadowed(scopes, name)
        && let Some(&idx) = ctx.templates.get(name)
    {
        let f = &ctx.program.functions[idx];
        let tname = f.type_param.as_ref().map(|p| p.name.as_str()).unwrap_or("");
        if let Some(rt) = f.return_type
            && type_mentions_param(rt, tname)
        {
            return Err(
                super::super::name_diagnostic::function_used_as_symbolic_return(
                    name_loc,
                    name,
                    Context::Value,
                    false,
                ),
            );
        }
        let rt = nc_template_return_htype(f, ctx.records, ctx.functions)?;
        return Err(super::super::name_diagnostic::function_used_as_value(
            name_loc,
            name,
            rt,
            Context::Value,
        ));
    }
    Ok(())
}

fn scan_nc_expr(
    expr: &Expr,
    ctx: NcCtx<'_>,
    scopes: &mut Vec<HashSet<String>>,
) -> Result<(), Diagnostic> {
    match &expr.kind {
        ExprKind::Var { name, name_loc } => scan_nc_var(name, name_loc, ctx, scopes)?,
        ExprKind::Construct {
            name,
            name_loc,
            fields,
            ..
        } => {
            scan_nc_construct((name, name_loc, fields), ctx, scopes)?;
        }
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
            for a in args {
                scan_nc_expr(a, ctx, scopes)?;
            }
        }
        ExprKind::Paren(inner)
        | ExprKind::Unary { operand: inner, .. }
        | ExprKind::Propagate { operand: inner, .. }
        | ExprKind::Field { base: inner, .. } => {
            scan_nc_expr(inner, ctx, scopes)?;
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            scan_nc_expr(lhs, ctx, scopes)?;
            scan_nc_expr(rhs, ctx, scopes)?;
        }
        ExprKind::Case { value, .. } => {
            if let Some(v) = value {
                scan_nc_expr(v, ctx, scopes)?;
            }
        }
        ExprKind::If {
            branches,
            else_block,
        } => {
            scan_nc_branch(branches, else_block.as_deref(), ctx, scopes)?;
        }
        ExprKind::Block(b) => scan_nc_block(b, ctx, scopes)?,
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            scan_nc_expr(scrutinee, ctx, scopes)?;
            scan_nc_match_arms(arms, ctx, scopes)?;
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
    Ok(())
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
