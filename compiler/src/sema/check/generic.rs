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
#[path = "generic/env.rs"]
mod env;
#[path = "generic/expr.rs"]
pub(super) mod expr;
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
#[path = "generic/type_state.rs"]
mod type_state;
#[cfg(test)]
pub(crate) use env::{reset_version_table_work, version_table_nodes_created};
#[cfg(test)]
pub(crate) use expr::{generic_expr_visits, reset_generic_expr_visits};
#[cfg(test)]
pub(crate) use type_state::{
    reset_type_state_key_work, reset_type_state_visits, type_state_key_work, type_state_visits,
};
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
    wrong_argument_count_symbolic_return,
};
use super::operand_context::{comparison_operand_context, operand_context, unary_operand_context};
use super::{Context, RecordTable, ResultUse, is_result_type, resolve_type_pos};
use env::Env;
use subst::{subst_let_types_in_block, subst_type, type_mentions_param, value_htype_to_ast};
use unify::{
    cannot_infer, instance_limit, is_copy_substitution, non_copy_label, non_copy_substitution,
    param_result_type_location, same_type, type_param_disagree,
};

/// Explicit per-position context threaded through template `Copy`-bound
/// expression walking (`check_expr_bound_at_outer` and its callees), replacing
/// the former `Cell`-stored fields (`expr_parenthesised`, `expr_rmode`,
/// `expr_outer_loc`, `expected_option_inner`) on `Specializer` so nested checks
/// never observe or overwrite a sibling's transient position state.
#[derive(Clone, Copy)]
pub(super) struct BoundExprCtx {
    pub(super) ctx: Context,
    pub(super) parenthesised: bool,
    pub(super) rmode: ResultUse,
    pub(super) opt_inner: Option<OptInnerCtx>,
    pub(super) outer_loc: Location,
}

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

/// Builds the canonical `E1138` diagnostic for a deferred generic call
/// resolved by the ordinary checker after monomorphization.
pub(in crate::sema::check) fn cannot_infer_for_deferred(
    location: &Location,
    fn_name: &str,
    param: &str,
) -> Diagnostic {
    cannot_infer(location, fn_name, param)
}

/// A generic template call whose type parameter could not be inferred at
/// rewrite time, replaced in the expanded AST by a unique sentinel variable.
/// The ordinary `Checker` resolves it at its exact source position so callee
/// checks, argument order, loop context, template symbols and enclosing
/// `Context` all match non-generic calls before reporting `E1138`.
pub(in crate::sema::check) struct DeferredGenericCall {
    pub(in crate::sema::check) sentinel: String,
    pub(in crate::sema::check) args: Vec<Expr>,
    pub(in crate::sema::check) template_name: String,
    pub(in crate::sema::check) param_name: String,
    pub(in crate::sema::check) arity_error: Option<Diagnostic>,
    pub(in crate::sema::check) fallback: Option<Diagnostic>,
}

struct Specializer<'a> {
    program: &'a ast::Program,
    records: &'a RecordTable,
    functions: &'a HashMap<String, usize>,
    templates: HashMap<String, usize>,
    instances: Vec<(usize, TypeId, Type, String)>,
    keys: HashMap<(usize, TypeId), usize>,
    queue: VecDeque<usize>,
    used_names: BTreeSet<String>,
    deferred_sentinels: HashSet<String>,
    next_counter: usize,
    current_template_body: std::cell::RefCell<Option<super::BodySummary>>,
    current_template_idx: std::cell::Cell<Option<usize>>,
    cached_plain_bridge: std::cell::RefCell<Option<CachedPlainBridge<'a>>>,
    expr_state_cache:
        std::cell::RefCell<Option<HashMap<type_state::ExprStateCacheKey, type_state::TypeState>>>,
    in_post_inference_recheck: std::cell::Cell<bool>,
}

struct CachedPlainBridge<'a> {
    template_idx: usize,
    return_type: HType,
    bridge: super::checker::plain_bridge::PlainBridge<'a>,
}

#[derive(Clone, Copy)]
struct BindingInfo {
    ty: Option<Type>,
    mutable: bool,
    parameter: bool,
}

impl BindingInfo {
    fn local(ty: Type, mutable: bool) -> Self {
        Self::typed(Some(ty), mutable)
    }

    fn typed(ty: Option<Type>, mutable: bool) -> Self {
        Self {
            ty,
            mutable,
            parameter: false,
        }
    }

    fn param(ty: Type) -> Self {
        Self {
            ty: Some(ty),
            mutable: false,
            parameter: true,
        }
    }
}

/// Namespace tables consulted when scanning a template argument for an
/// undefined variable name before running type-parameter unification.
#[derive(Clone, Copy)]
struct UnknownScan<'a> {
    records: &'a RecordTable,
    functions: &'a HashMap<String, usize>,
    templates: &'a HashMap<String, usize>,
    deferred_sentinels: &'a HashSet<String>,
}

impl<'a> UnknownScan<'a> {
    fn new(
        records: &'a RecordTable,
        functions: &'a HashMap<String, usize>,
        templates: &'a HashMap<String, usize>,
        deferred_sentinels: &'a HashSet<String>,
    ) -> Self {
        Self {
            records,
            functions,
            templates,
            deferred_sentinels,
        }
    }

    fn is_known_name(&self, env: &Env, name: &str) -> bool {
        self.deferred_sentinels.contains(name)
            || Specializer::env_has(env, name)
            || self.functions.contains_key(name)
            || self.templates.contains_key(name)
            || self.records.get(name).is_some()
            || self.records.variant(name).is_some()
            || name == "print"
    }

    pub(super) fn find(self, expr: &Expr, env: &Env) -> Option<(String, Location)> {
        match &expr.kind {
            ExprKind::Var { name, name_loc } => {
                if !self.is_known_name(env, name) {
                    Some((name.clone(), *name_loc))
                } else {
                    None
                }
            }
            ExprKind::Paren(inner)
            | ExprKind::Unary { operand: inner, .. }
            | ExprKind::Propagate { operand: inner, .. }
            | ExprKind::Field { base: inner, .. } => self.find(inner, env),
            ExprKind::Binary { lhs, rhs, .. } => {
                self.find(lhs, env).or_else(|| self.find(rhs, env))
            }
            ExprKind::Case { value, .. } => value.as_deref().and_then(|v| self.find(v, env)),
            ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => {
                args.iter().find_map(|a| self.find(a, env))
            }
            ExprKind::Construct { fields, .. } => {
                fields.iter().find_map(|f| self.find(&f.value, env))
            }
            ExprKind::If {
                branches,
                else_block,
            } => branches
                .iter()
                .find_map(|(cond, b)| self.find(cond, env).or_else(|| self.find_block(b, env)))
                .or_else(|| else_block.as_ref().and_then(|b| self.find_block(b, env))),
            ExprKind::Block(b) => self.find_block(b, env),
            ExprKind::Match {
                scrutinee, arms, ..
            } => self.find(scrutinee, env).or_else(|| {
                arms.iter().find_map(|arm| {
                    let arm_env = env.pushed();
                    if let PatternKind::Case {
                        binding: Some((bname, _)),
                        ..
                    } = &arm.pattern.kind
                    {
                        // Type is irrelevant to name resolution: record the
                        // binding with `None` type rather than `Type::Int`.
                        arm_env.insert_last(bname.clone(), BindingInfo::typed(None, false));
                    }
                    self.find_block(&arm.body, &arm_env)
                })
            }),
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) => None,
        }
    }

    fn find_block(&self, block: &ast::Block, env: &Env) -> Option<(String, Location)> {
        let local = env.pushed();
        for stmt in &block.statements {
            if let Some(found) = self.find_stmt(stmt, &local) {
                return Some(found);
            }
            if let Stmt::Let { name, ty, .. } = stmt {
                local.insert_last(name.clone(), BindingInfo::typed(*ty, false));
            }
        }
        block.tail.as_ref().and_then(|t| self.find(t, &local))
    }

    fn find_stmt(&self, stmt: &Stmt, env: &Env) -> Option<(String, Location)> {
        match stmt {
            Stmt::Let { init, .. }
            | Stmt::Assign { value: init, .. }
            | Stmt::Discard { expr: init, .. }
            | Stmt::Expr { expr: init } => self.find(init, env),
            Stmt::If {
                branches,
                else_block,
            } => branches
                .iter()
                .find_map(|(cond, b)| self.find(cond, env).or_else(|| self.find_block(b, env)))
                .or_else(|| else_block.as_ref().and_then(|b| self.find_block(b, env))),
            Stmt::While { cond, body } => {
                self.find(cond, env).or_else(|| self.find_block(body, env))
            }
            Stmt::Loop { body } | Stmt::Block(body) => self.find_block(body, env),
            Stmt::Return { value, .. } => value.as_ref().and_then(|v| self.find(v, env)),
            Stmt::Break { .. } | Stmt::Continue { .. } => None,
        }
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
    let pty = decl.payload?;
    let ty = value_htype_to_ast(pty, loc)?;
    Some((bname.clone(), ty))
}

fn env_with_arm_binding(env: &Env, binding: Option<(String, Type)>) -> Env {
    env.with_arm_binding(binding)
}

#[derive(Default)]
struct TemplateCallInference {
    concrete: Option<Type>,
    symbolic: Option<Type>,
}

/// `Option` element context forwarded into branch tails and `Option`
/// constructor checks. `belongs_to_outer_tp` distinguishes an element type
/// belonging to the enclosing template's own parameter `tp` from one
/// belonging to a callee template's parameter (such as `Option<T>` in a call
/// made inside a `<T: Copy>` template whose parameter is also spelled `T`),
/// so callee `T` and caller `T` are never conflated by spelling alone.
#[derive(Clone, Copy)]
pub(super) struct OptInnerCtx {
    pub(super) ty: Type,
    pub(super) belongs_to_outer_tp: bool,
}

/// Wraps an `Option` element type belonging to the enclosing template's own
/// `Option` expectation (return type, `let` annotation, assignment target).
pub(super) fn outer_opt_inner_ctx(inner: Option<Type>) -> Option<OptInnerCtx> {
    inner.map(|ty| OptInnerCtx {
        ty,
        belongs_to_outer_tp: true,
    })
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
        // Reserve every identifier appearing inside a source function body
        // (variable references, call callee names, bindings and assignment
        // targets) so a source call like `foo__mono_0(...)` can never collide
        // with a compiler-minted instance name and accidentally resolve to
        // one; leftover `__mono_` calls reach `Checker` as ordinary unknown
        // callees (`E1002`) in their real source position and context.
        for f in &program.functions {
            let mut body_names = HashSet::new();
            super::flow::collect_names(&f.body, &mut body_names);
            for p in &f.params {
                body_names.insert(p.name.clone());
            }
            used_names.extend(body_names);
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
            deferred_sentinels: HashSet::new(),
            next_counter: 0,
            current_template_body: std::cell::RefCell::new(None),
            current_template_idx: std::cell::Cell::new(None),
            cached_plain_bridge: std::cell::RefCell::new(None),
            expr_state_cache: std::cell::RefCell::new(None),
            in_post_inference_recheck: std::cell::Cell::new(false),
        }
    }

    fn env_get(env: &Env, name: &str) -> Option<Type> {
        env.get(name).and_then(|b| b.ty)
    }

    fn env_has(env: &Env, name: &str) -> bool {
        env.get(name).is_some()
    }

    fn env_binding(env: &Env, name: &str) -> Option<BindingInfo> {
        env.get(name)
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
        Env::from_params(params)
    }

    fn check_templates(&self) -> Result<(), Diagnostic> {
        // Enable memoized `expr_state` for definition-site precheck: instances
        // and deferred sentinels are unchanged throughout precheck, so
        // `expr_state` is pure for a given `(expr, env types, return_ty, tp)`.
        *self.expr_state_cache.borrow_mut() = Some(HashMap::new());
        let result = self.check_templates_inner();
        *self.expr_state_cache.borrow_mut() = None;
        result
    }

    fn check_templates_inner(&self) -> Result<(), Diagnostic> {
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

    /// AST type of a pure value expression when known (`Concrete`/`Symbolic`), or
    /// used only for `T` inference and `Copy` bound checks.
    /// `None` for unit, never-completing or context-pending expressions.
    /// Delegates to `expr_state` so no `Int` placeholder is ever substituted.
    fn expr_type(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> Option<Type> {
        self.expr_state(expr, env, return_ty, tp).ast_type()
    }

    /// Binding type for an *unannotated* `let name = init;` from the already
    /// computed `state` of `init`. Mirrors `Checker::let_statement`
    /// (`value_in(init, Context::Init)`), where a never-completing initializer
    /// takes `fallback_value_type(Context::Init)` (`Int`) rather than remaining
    /// untyped, while `T`-dependent, unit and genuinely unknown initializers
    /// still yield `None`. Taking `TypeState` by value guarantees each
    /// initializer's `expr_state` is computed once per visit instead of twice.
    pub(super) fn unannotated_init_type_from_state(
        &self,
        state: type_state::TypeState,
    ) -> Option<Type> {
        match state {
            type_state::TypeState::Never => Some(Type::Int),
            _ => state.ast_type(),
        }
    }

    /// Whether `expr` is a bare unit value (a call returning no value or a
    /// normally completing block without a tail expression). Never-completing
    /// blocks are `Never`, not `Unit`; `print` is handled by `Print` position
    /// rules (`E1105`/`E1111`) rather than the `Copy` substitution label.
    fn expr_is_unit(&self, expr: &Expr, _env: &Env, _return_ty: Option<Type>, _tp: &str) -> bool {
        match &expr.kind {
            ExprKind::Paren(inner) => self.expr_is_unit(inner, _env, _return_ty, _tp),
            ExprKind::Call { name, .. } => {
                if let Some(&idx) = self.templates.get(name.as_str()) {
                    return self.program.functions[idx].return_type.is_none();
                }
                if let Some(inst) = self
                    .instances
                    .iter()
                    .find(|(_, _, _, mangled)| mangled == name.as_str())
                {
                    return self.program.functions[inst.0].return_type.is_none();
                }
                self.program.functions.iter().any(|f| {
                    f.type_param.is_none() && f.name == name.as_str() && f.return_type.is_none()
                })
            }
            ExprKind::Block(b) if b.tail.is_none() => super::block_completes(b),
            _ => false,
        }
    }

    pub(super) fn env_for_block_statements(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Env {
        let local = env.pushed();
        self.walk_stmt_types(&block.statements, &local, return_ty, tp);
        local
    }

    fn walk_stmt_types(&self, stmts: &[Stmt], env: &Env, return_ty: Option<Type>, tp: &str) {
        for s in stmts {
            match s {
                Stmt::Let { name, ty, init, .. } => {
                    let t = match ty {
                        Some(t) => Some(*t),
                        None => self.unannotated_init_type_from_state(
                            self.expr_state(init, env, return_ty, tp),
                        ),
                    };
                    env.insert_last(name.clone(), BindingInfo::typed(t, false));
                }
                // Bare statement blocks push their own scope when evaluated;
                // walking their bindings into a throwaway `env.pushed()` frame
                // never reached any caller and re-scanned inner `let` inits.
                Stmt::Block(_) => {}
                _ => {}
            }
        }
    }
}

fn validate_template_signatures(
    program: &ast::Program,
    records: &RecordTable,
    names: &HashMap<String, usize>,
    edition: Edition,
) -> Result<(), Diagnostic> {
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
                records,
                names,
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
                records,
                names,
                edition,
                true,
            )?;
        }
    }
    Ok(())
}

/// Runs declaration-phase checks on the original program (where `T` is
/// substituted by `Int` only to validate the remaining signature types),
/// then expands generic calls into concrete AST functions.
/// Describes one source-level template for post-monomorphization ordinary
/// `Checker` lookups: whether its return type mentions its type parameter,
/// and sample argument expressions that never fake `Int` `0` for `T` slots.
pub(super) fn describe_template_for_checker(
    function: &ast::Function,
    records: &RecordTable,
) -> (bool, Vec<String>) {
    let tp_name = function
        .type_param
        .as_ref()
        .map(|tp| tp.name.as_str())
        .unwrap_or("");
    let returns_symbolic = function
        .return_type
        .is_some_and(|rt| subst::type_mentions_param(rt, tp_name));
    let samples = function
        .params
        .iter()
        .map(|param| Specializer::param_sample_text(param.ty, records, tp_name))
        .collect();
    (returns_symbolic, samples)
}

pub(super) fn expand_and_precheck(
    program: &ast::Program,
    edition: Edition,
) -> Result<(ast::Program, Vec<DeferredGenericCall>), Diagnostic> {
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
    validate_template_signatures(program, &records, &names, edition)?;
    let mut s = Specializer::new(program, &records, &names);
    let mut deferred = Vec::new();
    let expanded = s.run(&mut deferred)?;
    Ok((expanded, deferred))
}
