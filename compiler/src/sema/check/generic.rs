//! Monomorphization of `Copy`-bounded M2 generic functions (step 10).
//!
//! Supports one type parameter `T` bounded by `Copy` per function
//! (`docs/design/m2/compiler.md` `### Generic functions` and the RFC 0006
//! step 10 decision). Checks each generic template's body once against only
//! what `Copy` guarantees, infers `T` structurally from argument positions
//! (never from the return position), expands each reachable `(definition, T)`
//! into a concrete AST function and rewrites calls to point at those
//! instances. Non-generic functions keep their source order; instances follow
//! in deterministic discovery order.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use crate::ast::{self, BinOp, Expr, ExprKind, PatternKind, Stmt, Type};
use crate::diag::{Diagnostic, Location, codes};
use crate::edition::Edition;
use crate::hir::{HType, TypeId};
use crate::intern;

#[path = "generic/bindings.rs"]
mod bindings;
#[path = "generic/bound.rs"]
mod bound;
#[path = "generic/branch.rs"]
mod branch;
#[path = "generic/bridge.rs"]
mod bridge;
#[path = "generic/concrete.rs"]
mod concrete;
#[path = "generic/expr.rs"]
mod expr;
#[path = "generic/options.rs"]
mod options;
#[path = "generic/results.rs"]
mod results;
#[path = "generic/returns.rs"]
mod returns;
#[path = "generic/rewrite.rs"]
mod rewrite;
#[path = "generic/stmts.rs"]
mod stmts;
#[path = "generic/subst.rs"]
mod subst;
#[path = "generic/unify.rs"]
mod unify;

use super::check_binary_operand_types;
use super::checker::case_qualifier_matches;
use super::declaration_diagnostic::{
    duplicate_function, missing_main, redeclare_print, too_many_parameters,
};
use super::diagnostic::type_mismatch;
use super::main_signature::bad_main_signature;
use super::name_diagnostic::{
    WrongArgumentCall, undefined_variable, unknown_callee, wrong_argument_count,
};
use super::operand_context::{comparison_operand_context, operand_context, unary_operand_context};
use super::{Context, RecordTable, ResultUse, ast_type, is_result_type, resolve_type_pos};
use rewrite::reject_internal_instance_calls;
use subst::{htype_to_type, subst_let_types_in_block, subst_type, type_mentions_param};
use unify::{
    cannot_infer, instance_limit, is_copy_substitution, non_copy_label, non_copy_substitution,
    param_result_type_location, same_type, type_param_disagree,
};

/// How a block's tail is checked during template precheck: `Function`
/// marks a template or function body tail (checked in its return context when
/// reachable, discarded when unreachable), and `Discard` marks a discarded
/// block whose tail is dropped.
#[derive(Clone, Copy)]
enum BlockTail {
    Function,
    Discard,
}

/// Maximum number of distinct monomorphized generic instances per program.
pub const MAX_GENERIC_INSTANCES: usize = 1024;

struct Specializer<'a> {
    program: &'a ast::Program,
    records: &'a RecordTable,
    functions: &'a HashMap<String, usize>,
    templates: HashMap<String, usize>,
    instances: Vec<(usize, TypeId, Type, String)>,
    keys: HashMap<(usize, TypeId), usize>,
    queue: VecDeque<usize>,
    used_names: BTreeSet<String>,
    next_counter: usize,
    current_template_body: std::cell::RefCell<Option<super::BodySummary>>,
    current_template_idx: std::cell::Cell<Option<usize>>,
    expr_parenthesised: std::cell::Cell<bool>,
    expr_rmode: std::cell::Cell<ResultUse>,
    cached_plain_bridge: std::cell::RefCell<Option<CachedPlainBridge<'a>>>,
    expected_option_inner: std::cell::Cell<Option<Type>>,
}

struct CachedPlainBridge<'a> {
    template_idx: usize,
    return_type: HType,
    bridge: super::checker::plain_bridge::PlainBridge<'a>,
}

#[derive(Clone, Copy)]
struct BindingInfo {
    ty: Type,
    mutable: bool,
    parameter: bool,
}

impl BindingInfo {
    fn local(ty: Type, mutable: bool) -> Self {
        Self {
            ty,
            mutable,
            parameter: false,
        }
    }

    fn param(ty: Type) -> Self {
        Self {
            ty,
            mutable: false,
            parameter: true,
        }
    }
}

type Env = Vec<HashMap<String, BindingInfo>>;

fn find_unknown_var(
    expr: &Expr,
    env: &Env,
    records: &RecordTable,
    known_fns: &HashMap<String, usize>,
) -> Option<(String, Location)> {
    match &expr.kind {
        ExprKind::Var { name, name_loc } => {
            if Specializer::env_get(env, name).is_none()
                && !known_fns.contains_key(name.as_str())
                && records.get(name).is_none()
                && records.variant(name).is_none()
            {
                return Some((name.clone(), *name_loc));
            }
            None
        }
        ExprKind::Paren(inner) => find_unknown_var(inner, env, records, known_fns),
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
            find_unknown_var(operand, env, records, known_fns)
        }
        ExprKind::Binary { lhs, rhs, .. } => find_unknown_var(lhs, env, records, known_fns)
            .or_else(|| find_unknown_var(rhs, env, records, known_fns)),
        ExprKind::Field { base, .. } => find_unknown_var(base, env, records, known_fns),
        ExprKind::Case { value, .. } => value
            .as_deref()
            .and_then(|v| find_unknown_var(v, env, records, known_fns)),
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => args
            .iter()
            .find_map(|a| find_unknown_var(a, env, records, known_fns)),
        ExprKind::Construct { fields, .. } => fields
            .iter()
            .find_map(|f| find_unknown_var(&f.value, env, records, known_fns)),
        ExprKind::If {
            branches,
            else_block,
        } => branches
            .iter()
            .find_map(|(cond, b)| {
                find_unknown_var(cond, env, records, known_fns)
                    .or_else(|| find_unknown_var_in_block(b, env, records, known_fns))
            })
            .or_else(|| {
                else_block
                    .as_ref()
                    .and_then(|b| find_unknown_var_in_block(b, env, records, known_fns))
            }),
        ExprKind::Block(b) => find_unknown_var_in_block(b, env, records, known_fns),
        ExprKind::Match {
            scrutinee, arms, ..
        } => find_unknown_var(scrutinee, env, records, known_fns).or_else(|| {
            arms.iter().find_map(|arm| {
                let mut scope = HashMap::new();
                if let PatternKind::Case {
                    binding: Some((bname, _)),
                    ..
                } = &arm.pattern.kind
                {
                    scope.insert(bname.clone(), BindingInfo::local(Type::Int, false));
                }
                let mut arm_env = env.clone();
                arm_env.push(scope);
                find_unknown_var_in_block(&arm.body, &arm_env, records, known_fns)
            })
        }),
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => None,
    }
}

fn find_unknown_var_in_block(
    block: &ast::Block,
    env: &Env,
    records: &RecordTable,
    known_fns: &HashMap<String, usize>,
) -> Option<(String, Location)> {
    let mut local = env.clone();
    local.push(HashMap::new());
    for stmt in &block.statements {
        if let Some(found) = find_unknown_var_in_stmt(stmt, &local, records, known_fns) {
            return Some(found);
        }
        if let Stmt::Let { name, ty, .. } = stmt
            && let Some(top) = local.last_mut()
        {
            top.insert(
                name.clone(),
                BindingInfo::local(ty.unwrap_or(Type::Int), false),
            );
        }
    }
    block
        .tail
        .as_ref()
        .and_then(|t| find_unknown_var(t, &local, records, known_fns))
}

fn find_unknown_var_in_stmt(
    stmt: &Stmt,
    env: &Env,
    records: &RecordTable,
    known_fns: &HashMap<String, usize>,
) -> Option<(String, Location)> {
    match stmt {
        Stmt::Let { init, .. }
        | Stmt::Assign { value: init, .. }
        | Stmt::Discard { expr: init, .. }
        | Stmt::Expr { expr: init } => find_unknown_var(init, env, records, known_fns),
        Stmt::If {
            branches,
            else_block,
        } => branches
            .iter()
            .find_map(|(cond, b)| {
                find_unknown_var(cond, env, records, known_fns)
                    .or_else(|| find_unknown_var_in_block(b, env, records, known_fns))
            })
            .or_else(|| {
                else_block
                    .as_ref()
                    .and_then(|b| find_unknown_var_in_block(b, env, records, known_fns))
            }),
        Stmt::While { cond, body } => find_unknown_var(cond, env, records, known_fns)
            .or_else(|| find_unknown_var_in_block(body, env, records, known_fns)),
        Stmt::Loop { body } | Stmt::Block(body) => {
            find_unknown_var_in_block(body, env, records, known_fns)
        }
        Stmt::Return { value, .. } => value
            .as_ref()
            .and_then(|v| find_unknown_var(v, env, records, known_fns)),
        Stmt::Break { .. } | Stmt::Continue { .. } => None,
    }
}

fn arm_pattern_binding(
    pattern: &ast::Pattern,
    scrutinee_ty: Option<Type>,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
) -> Option<(String, Type)> {
    let PatternKind::Case {
        qualifier,
        case,
        binding: Some((bname, _)),
        ..
    } = &pattern.kind
    else {
        return None;
    };
    let sty = scrutinee_ty?;
    let loc = pattern.location;
    if let Type::Option(inner, _) = sty {
        let is_option_case =
            matches!(qualifier.as_deref(), Some("Option") | None) && case == "Some";
        return if is_option_case {
            Some((bname.clone(), *inner))
        } else {
            None
        };
    }
    let ht = resolve_type_pos(sty, records, functions, Edition::M2, true).ok()?;
    let HType::Variant(variant) = ht else {
        return None;
    };
    if !case_qualifier_matches(variant, qualifier.as_deref()) {
        return None;
    }
    let decl = variant.case(case)?;
    decl.payload
        .map(|pty| (bname.clone(), htype_to_type(pty, loc)))
}

fn env_with_arm_binding(env: &Env, binding: Option<(String, Type)>) -> Env {
    let mut local = env.clone();
    let mut scope = HashMap::new();
    if let Some((name, ty)) = binding {
        scope.insert(name, BindingInfo::local(ty, false));
    }
    local.push(scope);
    local
}

#[derive(Default)]
struct TemplateCallInference {
    concrete: Option<Type>,
    symbolic: Option<Type>,
}

impl<'a> Specializer<'a> {
    fn new(
        program: &'a ast::Program,
        records: &'a RecordTable,
        functions: &'a HashMap<String, usize>,
    ) -> Self {
        let mut templates = HashMap::new();
        let mut used_names = BTreeSet::new();
        for (i, f) in program.functions.iter().enumerate() {
            used_names.insert(f.name.clone());
            if f.type_param.is_some() && f.name != "main" {
                templates.insert(f.name.clone(), i);
            }
        }
        for r in &program.records {
            used_names.insert(r.name.clone());
        }
        for v in &program.variants {
            used_names.insert(v.name.clone());
        }
        Self {
            program,
            records,
            functions,
            templates,
            instances: Vec::new(),
            keys: HashMap::new(),
            queue: VecDeque::new(),
            used_names,
            next_counter: 0,
            current_template_body: std::cell::RefCell::new(None),
            current_template_idx: std::cell::Cell::new(None),
            expr_parenthesised: std::cell::Cell::new(false),
            expr_rmode: std::cell::Cell::new(ResultUse::Store),
            cached_plain_bridge: std::cell::RefCell::new(None),
            expected_option_inner: std::cell::Cell::new(None),
        }
    }

    fn env_get(env: &Env, name: &str) -> Option<Type> {
        Self::env_binding(env, name).map(|b| b.ty)
    }

    fn env_binding<'e>(env: &'e Env, name: &str) -> Option<&'e BindingInfo> {
        for scope in env.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some(b);
            }
        }
        None
    }

    fn return_type_of(&self, name: &str) -> Option<Type> {
        if let Some(inst) = self
            .instances
            .iter()
            .find(|(_, _, _, mangled)| mangled == name)
        {
            let f = &self.program.functions[inst.0];
            let tp = f.type_param.as_ref()?;
            let concrete_ast = inst.2;
            return f
                .return_type
                .map(|rt| subst_type(rt, &tp.name, concrete_ast));
        }
        let f = self.program.functions.iter().find(|f| f.name == name)?;
        if self.templates.contains_key(&f.name) {
            return None;
        }
        f.return_type
    }

    fn param_env(params: &[ast::Param]) -> Env {
        let mut m = HashMap::new();
        for p in params {
            m.insert(p.name.clone(), BindingInfo::param(p.ty));
        }
        vec![m]
    }

    fn check_templates(&self) -> Result<(), Diagnostic> {
        let mut indices: Vec<usize> = self.templates.values().copied().collect();
        indices.sort_unstable();
        for idx in indices {
            let f = &self.program.functions[idx];
            let tp = f.type_param.as_ref().expect("template has type param");
            let mut seen = BTreeSet::new();
            for p in &f.params {
                if !seen.insert(p.name.as_str()) || p.name == tp.name {
                    return Err(Diagnostic::new(
                        codes::E1004,
                        p.name_loc,
                        format!("parameter `{}` is declared more than once", p.name),
                        "parameter names and the type parameter name must be distinct in one function.",
                        "rename one of the parameters so every name is unique.".to_string(),
                    ));
                }
            }
            *self.current_template_body.borrow_mut() = Some(super::body_summary(&f.body, &f.name));
            self.current_template_idx.set(Some(idx));
            let bound_result = self.check_body_bound(
                &f.body,
                &Self::param_env(&f.params),
                f.return_type,
                &tp.name,
                BlockTail::Function,
                0,
            );
            *self.current_template_body.borrow_mut() = None;
            self.current_template_idx.set(None);
            bound_result?;
            self.check_template_return_completeness(f, &tp.name)?;
        }
        Ok(())
    }

    fn ensure_instance(
        &mut self,
        template_idx: usize,
        concrete: Type,
        call_loc: Location,
    ) -> Result<usize, Diagnostic> {
        if !is_copy_substitution(concrete, self.records, self.functions) {
            return Err(non_copy_substitution(&call_loc, concrete));
        }
        // Resolve `T` to its semantic `HType` before touching the instance
        // cache: an unresolved type name must never fall back to `Int`'s
        // `TypeId` and reuse a real `Int` instance.
        let ht = TypeId::of(resolve_type_pos(
            concrete,
            self.records,
            self.functions,
            Edition::M2,
            false,
        )?);
        let key = (template_idx, ht);
        if let Some(&existing) = self.keys.get(&key) {
            return Ok(existing);
        }
        if self.instances.len() >= MAX_GENERIC_INSTANCES {
            return Err(instance_limit(&call_loc, MAX_GENERIC_INSTANCES));
        }
        let base = &self.program.functions[template_idx].name;
        let mangled = loop {
            let candidate = format!("{base}__mono_{}", self.next_counter);
            self.next_counter += 1;
            if self.used_names.insert(candidate.clone()) {
                break candidate;
            }
        };
        let idx = self.instances.len();
        self.instances.push((template_idx, ht, concrete, mangled));
        self.keys.insert(key, idx);
        self.queue.push_back(idx);
        Ok(idx)
    }

    /// Infers the AST type of a pure value expression from `env` and known
    /// callee/record declarations. Used only for `T` inference and `Copy`
    /// bound checks; the real checker validates every expression later.
    fn expr_type(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> Option<Type> {
        match &expr.kind {
            ExprKind::Int(_) => Some(Type::Int),
            ExprKind::Bool(_) => Some(Type::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => Self::env_get(env, name),
            ExprKind::Paren(inner) => self.expr_type(inner, env, return_ty, tp),
            ExprKind::Call { name, args, .. } => {
                if let Some(&idx) = self.templates.get(name.as_str()) {
                    return self.infer_template_return_type(idx, args, env, return_ty, tp);
                }
                self.return_type_of(name)
            }
            ExprKind::Construct { name, .. } => self
                .records
                .get(name)
                .map(|r| Type::Record(r.name, expr.location)),
            ExprKind::Field { base, name, .. } => {
                let bty = self.expr_type(base, env, return_ty, tp)?;
                let Type::Record(rname, _) = bty else {
                    return None;
                };
                let r = self.records.get(rname)?;
                let field = r.fields.iter().find(|f| f.name == name.as_str())?;
                Some(htype_to_type(field.ty, expr.location))
            }
            ExprKind::Case {
                qualifier,
                case,
                value,
                ..
            } => {
                let q = qualifier.as_deref().unwrap_or("Option");
                if q == "Option" {
                    if case == "None" {
                        return None;
                    }
                    let v = value.as_ref()?;
                    let inner = self.expr_type(v, env, return_ty, tp)?;
                    return Some(Type::Option(intern::intern_ast_type(inner), expr.location));
                }
                if q == "Result" {
                    return return_ty.filter(|rt| matches!(rt, Type::Result(..)));
                }
                Some(Type::Record(intern::intern(q), expr.location))
            }
            ExprKind::Unary { op, .. } => {
                Some(htype_to_type(HType::unary_result(*op), expr.location))
            }
            ExprKind::Binary { op, .. } => {
                Some(htype_to_type(HType::binary_result(*op), expr.location))
            }
            ExprKind::Print { .. } => None,
            ExprKind::Propagate { operand, .. } => {
                let oty = self.expr_type(operand, env, return_ty, tp)?;
                if let Type::Result(ok, _, _) = oty {
                    Some(*ok)
                } else {
                    None
                }
            }
            ExprKind::Block(block) => self.block_tail_type(block, env, return_ty, tp),
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (_, b) in branches {
                    if let Some(t) = self.block_tail_type(b, env, return_ty, tp) {
                        return Some(t);
                    }
                }
                else_block
                    .as_deref()
                    .and_then(|b| self.block_tail_type(b, env, return_ty, tp))
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                let sty = self.expr_type(scrutinee, env, return_ty, tp);
                arms.iter().find_map(|a| {
                    let binding =
                        arm_pattern_binding(&a.pattern, sty, self.records, self.functions);
                    let arm_env = env_with_arm_binding(env, binding);
                    self.block_tail_type(&a.body, &arm_env, return_ty, tp)
                })
            }
        }
    }

    /// Whether `expr` evaluates to unit (a call returning no value).
    fn expr_is_unit(&self, expr: &Expr, _env: &Env, _return_ty: Option<Type>, _tp: &str) -> bool {
        match &expr.kind {
            ExprKind::Paren(inner) => self.expr_is_unit(inner, _env, _return_ty, _tp),
            ExprKind::Call { name, .. } => {
                if let Some(&idx) = self.templates.get(name.as_str()) {
                    return self.program.functions[idx].return_type.is_none();
                }
                self.program.functions.iter().any(|f| {
                    f.type_param.is_none() && f.name == name.as_str() && f.return_type.is_none()
                })
            }
            ExprKind::Block(b) if b.tail.is_none() => super::block_completes(b),
            _ => false,
        }
    }

    pub(super) fn block_tail_type(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<Type> {
        let mut local = env.clone();
        local.push(HashMap::new());
        self.walk_stmt_types(&block.statements, &mut local, return_ty, tp);
        block
            .tail
            .as_ref()
            .and_then(|t| self.expr_type(t, &local, return_ty, tp))
    }

    fn walk_stmt_types(&self, stmts: &[Stmt], env: &mut Env, return_ty: Option<Type>, tp: &str) {
        for s in stmts {
            match s {
                Stmt::Let { name, ty, init, .. } => {
                    let t = ty.or_else(|| self.expr_type(init, env, return_ty, tp));
                    if let Some(t) = t
                        && let Some(top) = env.last_mut()
                    {
                        top.insert(name.clone(), BindingInfo::local(t, false));
                    }
                }
                Stmt::Block(b) => {
                    env.push(HashMap::new());
                    self.walk_stmt_types(&b.statements, env, return_ty, tp);
                    env.pop();
                }
                _ => {}
            }
        }
    }
}

/// Runs declaration-phase checks on the original program (where `T` is
/// substituted by `Int` only to validate the remaining signature types),
/// then expands generic calls into concrete AST functions.
pub(super) fn expand_and_precheck(
    program: &ast::Program,
    edition: Edition,
) -> Result<ast::Program, Diagnostic> {
    let mut names: HashMap<String, usize> = HashMap::new();
    for (index, function) in program.functions.iter().enumerate() {
        if function.name == "print" {
            return Err(redeclare_print(&function.name_loc));
        }
        if names.contains_key(&function.name) {
            return Err(duplicate_function(&function.name_loc, &function.name));
        }
        names.insert(function.name.clone(), index);
    }
    // `build_records` pre-resolves every `Option<...>` mention in signatures,
    // so hand it a signature view with each type parameter mapped to `Int`
    // (record/variant declarations themselves never mention `T`).
    let view = ast::Program {
        records: program.records.clone(),
        variants: program.variants.clone(),
        functions: program
            .functions
            .iter()
            .map(|f| {
                let mut cloned = f.clone();
                let tname = f
                    .type_param
                    .as_ref()
                    .map(|tp| tp.name.as_str())
                    .unwrap_or("");
                for param in &mut cloned.params {
                    param.ty = subst_type(param.ty, tname, Type::Int);
                }
                if let Some(rt) = cloned.return_type {
                    cloned.return_type = Some(subst_type(rt, tname, Type::Int));
                }
                cloned.type_param = None;
                cloned
            })
            .collect(),
    };
    let records = super::build_records(&view, &names, edition)?;
    let Some(&main_index) = names.get("main") else {
        return Err(missing_main());
    };
    let main_function = &program.functions[main_index];
    if !main_function.params.is_empty()
        || main_function.return_type.is_some()
        || main_function.type_param.is_some()
    {
        return Err(bad_main_signature(main_function, program, &records));
    }
    for function in &program.functions {
        if function.params.len() > ast::MAX_FUNCTION_PARAMETERS as usize {
            return Err(too_many_parameters(
                &function.params[ast::MAX_FUNCTION_PARAMETERS as usize].name_loc,
                &function.name,
                function.params.len(),
            ));
        }
    }
    // Parameter and return type resolution over every signature: inside a
    // generic template `T` resolves as a placeholder `Int` so concrete types
    // such as `Bool` or `Point` are still validated at declaration time.
    for function in &program.functions {
        let tname = function
            .type_param
            .as_ref()
            .map(|tp| tp.name.as_str())
            .unwrap_or("");
        for param in &function.params {
            if let Some(rloc) = param_result_type_location(param.ty, tname) {
                return Err(non_copy_label(&rloc, "Result"));
            }
            resolve_type_pos(
                subst_type(param.ty, tname, Type::Int),
                &records,
                &names,
                edition,
                false,
            )?;
        }
        if let Some(returns) = function.return_type {
            if let Some(rloc) = param_result_type_location(returns, tname) {
                return Err(non_copy_label(&rloc, "Result"));
            }
            resolve_type_pos(
                subst_type(returns, tname, Type::Int),
                &records,
                &names,
                edition,
                true,
            )?;
        }
    }
    reject_internal_instance_calls(program, &names)?;
    let mut s = Specializer::new(program, &records, &names);
    s.run()
}
