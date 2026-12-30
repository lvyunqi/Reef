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

use crate::ast::{self, Expr, ExprKind, PatternKind, Stmt, Type};
use crate::diag::{Diagnostic, Location, codes};
use crate::edition::Edition;
use crate::hir::{HType, TypeId};
use crate::intern;

use super::checker::case_qualifier_matches;
use super::declaration_diagnostic::{
    duplicate_function, missing_main, redeclare_print, too_many_parameters,
};
use super::main_signature::bad_main_signature;
use super::name_diagnostic::{
    WrongArgumentCall, undefined_variable, unknown_callee, wrong_argument_count,
};
use super::{Context, RecordTable, ast_type, is_result_type, resolve_type_pos};

/// Maximum number of distinct monomorphized generic instances per program.
pub const MAX_GENERIC_INSTANCES: usize = 1024;

fn type_mentions_param(ty: Type, param: &str) -> bool {
    if param.is_empty() {
        return false;
    }
    match ty {
        Type::Record(name, _) => name == param,
        Type::Option(inner, _) => type_mentions_param(*inner, param),
        Type::Result(ok, err, _) => {
            type_mentions_param(*ok, param) || type_mentions_param(*err, param)
        }
        Type::Int | Type::Bool => false,
    }
}

fn subst_type(ty: Type, param: &str, replacement: Type) -> Type {
    match ty {
        Type::Record(name, _) if name == param => replacement,
        Type::Option(inner, loc) => {
            let inner = subst_type(*inner, param, replacement);
            Type::Option(intern::intern_ast_type(inner), loc)
        }
        Type::Result(ok, err, loc) => {
            let ok = subst_type(*ok, param, replacement);
            let err = subst_type(*err, param, replacement);
            Type::Result(
                intern::intern_ast_type(ok),
                intern::intern_ast_type(err),
                loc,
            )
        }
        other => other,
    }
}

fn subst_let_types_in_expr(expr: &mut Expr, param: &str, replacement: Type) {
    match &mut expr.kind {
        ExprKind::Paren(inner)
        | ExprKind::Unary { operand: inner, .. }
        | ExprKind::Propagate { operand: inner, .. } => {
            subst_let_types_in_expr(inner, param, replacement);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            subst_let_types_in_expr(lhs, param, replacement);
            subst_let_types_in_expr(rhs, param, replacement);
        }
        ExprKind::Print { args, .. } | ExprKind::Call { args, .. } => {
            for a in args {
                subst_let_types_in_expr(a, param, replacement);
            }
        }
        ExprKind::Construct { fields, .. } => {
            for f in fields {
                subst_let_types_in_expr(&mut f.value, param, replacement);
            }
        }
        ExprKind::Case { value, .. } => {
            if let Some(v) = value {
                subst_let_types_in_expr(v, param, replacement);
            }
        }
        ExprKind::Field { base, .. } => subst_let_types_in_expr(base, param, replacement),
        ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, b) in branches {
                subst_let_types_in_expr(cond, param, replacement);
                subst_let_types_in_block(b, param, replacement);
            }
            if let Some(b) = else_block {
                subst_let_types_in_block(b, param, replacement);
            }
        }
        ExprKind::Block(b) => subst_let_types_in_block(b, param, replacement),
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            subst_let_types_in_expr(scrutinee, param, replacement);
            for arm in arms {
                subst_let_types_in_block(&mut arm.body, param, replacement);
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
    }
}

fn subst_let_types_in_block(block: &mut ast::Block, param: &str, replacement: Type) {
    for stmt in &mut block.statements {
        match stmt {
            Stmt::Let { ty, init, .. } => {
                if let Some(want) = ty {
                    *want = subst_type(*want, param, replacement);
                }
                subst_let_types_in_expr(init, param, replacement);
            }
            Stmt::Assign { value, .. }
            | Stmt::Discard { expr: value, .. }
            | Stmt::Expr { expr: value } => subst_let_types_in_expr(value, param, replacement),
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    subst_let_types_in_expr(cond, param, replacement);
                    subst_let_types_in_block(b, param, replacement);
                }
                if let Some(b) = else_block {
                    subst_let_types_in_block(b, param, replacement);
                }
            }
            Stmt::While { cond, body } => {
                subst_let_types_in_expr(cond, param, replacement);
                subst_let_types_in_block(body, param, replacement);
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                subst_let_types_in_block(body, param, replacement);
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    subst_let_types_in_expr(v, param, replacement);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        subst_let_types_in_expr(tail, param, replacement);
    }
}

/// Structural equality of written types, ignoring source locations.
fn same_type(a: Type, b: Type) -> bool {
    match (a, b) {
        (Type::Int, Type::Int) | (Type::Bool, Type::Bool) => true,
        (Type::Record(n1, _), Type::Record(n2, _)) => n1 == n2,
        (Type::Option(i1, _), Type::Option(i2, _)) => same_type(*i1, *i2),
        (Type::Result(o1, e1, _), Type::Result(o2, e2, _)) => {
            same_type(*o1, *o2) && same_type(*e1, *e2)
        }
        _ => false,
    }
}

fn unify_param_type(
    param_ty: Type,
    arg_ty: Type,
    param: &str,
    inferred: &mut Option<Type>,
    loc: Location,
) -> Result<(), Diagnostic> {
    match param_ty {
        Type::Record(name, _) if name == param => match *inferred {
            Some(prev) if !same_type(prev, arg_ty) => {
                Err(type_param_disagree(&loc, param, prev, arg_ty))
            }
            Some(_) => Ok(()),
            None => {
                *inferred = Some(arg_ty);
                Ok(())
            }
        },
        Type::Option(inner, _) => match arg_ty {
            Type::Option(arg_inner, _) => {
                unify_param_type(*inner, *arg_inner, param, inferred, loc)
            }
            _ => Err(type_param_structure(&loc, param, param_ty, arg_ty)),
        },
        _ => Ok(()),
    }
}

fn copy_bound_reason() -> &'static str {
    "a `T: Copy` parameter guarantees value copy only, not arithmetic, comparison, printing, boolean conditions, patterns or `?`."
}

fn bound_body_op(location: &Location, operation: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type parameter `T` cannot be used with {operation}"),
        copy_bound_reason(),
        "use `T` only to copy or return it, or write a separate concrete function for the specific type.".to_string(),
    )
}

fn bound_concrete_mismatch(location: &Location, expected: Type, found_label: &str) -> Diagnostic {
    let expected_text = expected.display();
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("value of type `{found_label}` (involving type parameter) is used where `{expected_text}` is required"),
        copy_bound_reason(),
        "move this operation to a non-generic caller after the generic call returns, or pass a value of the expected concrete type.".to_string(),
    )
}

fn type_param_disagree(location: &Location, param: &str, a: Type, b: Type) -> Diagnostic {
    let a_text = a.display();
    let b_text = b.display();
    Diagnostic::new(
        codes::E1139,
        *location,
        format!(
            "type parameter `{param}` is inferred as both `{a_text}` and `{b_text}` in one call"
        ),
        "every argument position that mentions the type parameter must agree on one concrete substitution type.",
        "pass arguments of one consistent type for those positions, or make two separate calls."
            .to_string(),
    )
}

fn type_param_structure(
    location: &Location,
    param: &str,
    param_ty: Type,
    arg_ty: Type,
) -> Diagnostic {
    let arg_text = arg_ty.display();
    let shape_text = param_ty.display();
    Diagnostic::new(
        codes::E1139,
        *location,
        format!(
            "argument of type `{arg_text}` does not match the shape `{shape_text}` of type parameter `{param}`"
        ),
        "a parameter written `Option<T>` takes an `Option` argument, while `T` takes the value type itself.",
        "wrap the value in `Option::Some(...)` or pass an `Option` argument so the shapes agree."
            .to_string(),
    )
}

fn cannot_infer(location: &Location, fn_name: &str, param: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1138,
        *location,
        format!("cannot infer type parameter `{param}` of `{fn_name}` from the arguments"),
        "`T` is inferred only from argument positions whose written type mentions `T`, never from the return position or `Option::None` alone.",
        format!(
            "pass a concrete value at a parameter of type `{param}` or `Option<{param}>` so `{fn_name}` has one unique substitution."
        ),
    )
}

fn non_copy_substitution(location: &Location, ty: Type) -> Diagnostic {
    let ty_text = ty.display();
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type `{ty_text}` does not satisfy the `Copy` bound of `T`"),
        "`T: Copy` accepts `Int`, `Bool`, scalar records and variants and `Option` of a `Copy` type, never unit or `Result`.",
        "pass a `Copy` value such as an `Int`, `Bool` or scalar record instead.".to_string(),
    )
}

fn instance_limit(location: &Location, limit: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E1140,
        *location,
        format!("more than {limit} distinct generic instances in one program"),
        "each distinct `(generic function, T)` substitution emits one monomorphized function, and type-changing recursion can grow without bound.".to_string(),
        "reduce the number of distinct types passed to generic functions, or use a non-generic function.".to_string(),
    )
}

/// Whether a substituted AST type is a `Copy` type (subject to layout checks).
fn is_copy_substitution(
    ty: Type,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
) -> bool {
    if matches!(ty, Type::Result(..)) {
        return false;
    }
    match resolve_type_pos(ty, records, functions, Edition::M2, false) {
        Ok(ht) => is_copy_htype(ht),
        // Unknown record names are reported by the ordinary checker later.
        Err(d) => d.code == codes::E1011,
    }
}

fn is_copy_htype(ht: HType) -> bool {
    let mut visited = HashSet::new();
    is_copy_htype_seen(ht, &mut visited)
}

fn is_copy_htype_seen(ht: HType, visited: &mut HashSet<HType>) -> bool {
    if !visited.insert(ht) {
        return true;
    }
    match ht {
        HType::Int | HType::Bool => true,
        HType::Unit => false,
        HType::Record(r) => r.fields.iter().all(|f| is_copy_htype_seen(f.ty, visited)),
        HType::Variant(v) => {
            !is_result_type(ht)
                && v.cases
                    .iter()
                    .all(|c| c.payload.is_none_or(|p| is_copy_htype_seen(p, visited)))
        }
    }
}

fn htype_to_type(ht: HType, loc: Location) -> Type {
    match ht {
        HType::Int => Type::Int,
        HType::Bool => Type::Bool,
        HType::Unit => Type::Int,
        HType::Record(r) => Type::Record(r.name, loc),
        HType::Variant(v) => {
            if v.builtin && v.builtin_name == Some("Option") {
                let inner = v
                    .case("Some")
                    .and_then(|c| c.payload)
                    .map(|t| htype_to_type(t, loc))
                    .unwrap_or(Type::Int);
                Type::Option(intern::intern_ast_type(inner), loc)
            } else {
                Type::Record(v.name, loc)
            }
        }
    }
}

struct Specializer<'a> {
    program: &'a ast::Program,
    records: &'a RecordTable,
    functions: &'a HashMap<String, usize>,
    templates: HashMap<String, usize>,
    instances: Vec<(usize, TypeId, String)>,
    keys: HashMap<(usize, TypeId), usize>,
    queue: VecDeque<usize>,
    used_names: BTreeSet<String>,
    next_counter: usize,
}

type Env = Vec<HashMap<String, Type>>;

fn param_result_type_location(ty: Type, param: &str) -> Option<Location> {
    match ty {
        Type::Result(_, _, loc) if type_mentions_param(ty, param) => Some(loc),
        Type::Option(inner, _) => param_result_type_location(*inner, param),
        Type::Result(ok, err, _) => param_result_type_location(*ok, param)
            .or_else(|| param_result_type_location(*err, param)),
        _ => None,
    }
}

fn non_copy_label(location: &Location, label: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type `{label}` does not satisfy the `Copy` bound of `T`"),
        "`T: Copy` accepts `Int`, `Bool`, scalar records and variants and `Option` of a `Copy` type, never unit or `Result`.",
        "pass a `Copy` value such as an `Int`, `Bool` or scalar record instead.".to_string(),
    )
}

fn find_unknown_var(
    expr: &Expr,
    env: &Env,
    known_fns: &BTreeSet<&str>,
) -> Option<(String, Location)> {
    match &expr.kind {
        ExprKind::Var { name, name_loc } => {
            if Specializer::env_get(env, name).is_none() && !known_fns.contains(name.as_str()) {
                return Some((name.clone(), *name_loc));
            }
            None
        }
        ExprKind::Paren(inner) => find_unknown_var(inner, env, known_fns),
        ExprKind::Unary { operand, .. } | ExprKind::Propagate { operand, .. } => {
            find_unknown_var(operand, env, known_fns)
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            find_unknown_var(lhs, env, known_fns).or_else(|| find_unknown_var(rhs, env, known_fns))
        }
        ExprKind::Field { base, .. } => find_unknown_var(base, env, known_fns),
        ExprKind::Case { value, .. } => value
            .as_deref()
            .and_then(|v| find_unknown_var(v, env, known_fns)),
        ExprKind::Call { args, .. } | ExprKind::Print { args, .. } => args
            .iter()
            .find_map(|a| find_unknown_var(a, env, known_fns)),
        ExprKind::Construct { fields, .. } => fields
            .iter()
            .find_map(|f| find_unknown_var(&f.value, env, known_fns)),
        _ => None,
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
        scope.insert(name, ty);
    }
    local.push(scope);
    local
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
        }
    }

    fn env_get(env: &Env, name: &str) -> Option<Type> {
        for scope in env.iter().rev() {
            if let Some(&t) = scope.get(name) {
                return Some(t);
            }
        }
        None
    }

    fn return_type_of(&self, name: &str) -> Option<Type> {
        if let Some(inst) = self
            .instances
            .iter()
            .find(|(_, _, mangled)| mangled == name)
        {
            let f = &self.program.functions[inst.0];
            let tp = f.type_param.as_ref()?;
            let concrete_ast = htype_to_type(inst.1.htype(), Location::start());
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

    /// Builds the concrete AST for `program` with generic calls rewritten.
    fn run(&mut self) -> Result<ast::Program, Diagnostic> {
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

    fn param_env(params: &[ast::Param]) -> Env {
        let mut m = HashMap::new();
        for p in params {
            m.insert(p.name.clone(), p.ty);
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
            self.check_body_bound(
                &f.body,
                &Self::param_env(&f.params),
                f.return_type,
                &tp.name,
                true,
            )?;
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
        let ht = resolve_type_pos(concrete, self.records, self.functions, Edition::M2, false)
            .map(TypeId::of)
            .unwrap_or(TypeId::of(HType::Int));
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
        self.instances.push((template_idx, concrete, mangled));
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
            ExprKind::Construct { name, .. } => {
                Some(Type::Record(intern::intern(name), expr.location))
            }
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

    /// Read-only inference of a generic template's substituted return type
    /// for `expr_type` (used before and during rewriting).
    fn infer_template_return_type(
        &self,
        template_idx: usize,
        args: &[Expr],
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<Type> {
        let tmpl = &self.program.functions[template_idx];
        if args.len() != tmpl.params.len() {
            return tmpl.return_type;
        }
        let tname = tmpl.type_param.as_ref()?.name.as_str();
        let mut inferred: Option<Type> = None;
        for (arg, param) in args.iter().zip(&tmpl.params) {
            if !type_mentions_param(param.ty, tname) {
                continue;
            }
            if self.expr_is_unit(arg, env, return_ty, tp) {
                return None;
            }
            if let Some(aty) = self.expr_type(arg, env, return_ty, tp) {
                unify_param_type(param.ty, aty, tname, &mut inferred, arg.location).ok()?;
            }
        }
        let concrete = inferred?;
        tmpl.return_type.map(|rt| subst_type(rt, tname, concrete))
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
            ExprKind::Block(b) if b.tail.is_none() => true,
            _ => false,
        }
    }

    fn block_tail_type(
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
                        top.insert(name.clone(), t);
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
                    top.insert(name.clone(), t);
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
            let tmpl = &self.program.functions[template_idx];
            if args.len() != tmpl.params.len() {
                let callee_ret = tmpl
                    .return_type
                    .map(|rt| ast_type(rt, self.records))
                    .unwrap_or(HType::Unit);
                return Err(wrong_argument_count(WrongArgumentCall {
                    location: callee_loc,
                    name,
                    expected: tmpl.params.len(),
                    found: args.len(),
                    context: Context::Value,
                    callee_return: callee_ret,
                    parenthesised: false,
                    edition: Edition::M2,
                }));
            }
            let tname = tmpl
                .type_param
                .as_ref()
                .map(|p| p.name.as_str())
                .unwrap_or("");
            let mut inferred: Option<Type> = None;
            let mut first_t_loc: Option<Location> = None;
            for (arg, param) in args.iter().zip(&tmpl.params) {
                if !type_mentions_param(param.ty, tname) {
                    continue;
                }
                if first_t_loc.is_none() {
                    first_t_loc = Some(arg.location);
                }
                if self.expr_is_unit(arg, env, return_ty, tp) {
                    return Err(non_copy_label(&arg.location, "unit"));
                }
                let known_fns: BTreeSet<&str> = self
                    .program
                    .functions
                    .iter()
                    .filter(|f| f.type_param.is_none())
                    .map(|f| f.name.as_str())
                    .collect();
                if let Some((uname, uloc)) = find_unknown_var(arg, env, &known_fns) {
                    return Err(undefined_variable(&uloc, &uname, Context::Value));
                }
                let Some(aty) = self.expr_type(arg, env, return_ty, tp) else {
                    continue;
                };
                if type_mentions_param(aty, tp) {
                    continue;
                }
                unify_param_type(param.ty, aty, tname, &mut inferred, arg.location)?;
            }
            let Some(concrete) = inferred else {
                return Err(cannot_infer(&expr.location, name, tname));
            };
            let inst_idx =
                self.ensure_instance(template_idx, concrete, first_t_loc.unwrap_or(*callee_loc))?;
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

    /// Checks one generic body against only the declared `Copy` bound.
    fn check_body_bound(
        &self,
        block: &ast::Block,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        check_tail: bool,
    ) -> Result<(), Diagnostic> {
        let mut local = env.clone();
        local.push(HashMap::new());
        for stmt in &block.statements {
            self.check_stmt_bound(stmt, &mut local, return_ty, tp)?;
        }
        if let Some(tail) = &block.tail {
            self.check_expr_bound(tail, &local, return_ty, tp)?;
            if check_tail {
                self.check_return_value_bound(tail, &local, return_ty, tp)?;
            }
        }
        Ok(())
    }

    fn mentions(&self, expr: &Expr, env: &Env, return_ty: Option<Type>, tp: &str) -> bool {
        self.expr_type(expr, env, return_ty, tp)
            .is_some_and(|t| type_mentions_param(t, tp))
    }

    fn check_stmt_bound(
        &self,
        stmt: &Stmt,
        env: &mut Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let {
                name,
                ty,
                init,
                location,
                ..
            } => {
                self.check_expr_bound(init, env, return_ty, tp)?;
                let init_t = self.expr_type(init, env, return_ty, tp);
                if let Some(want) = ty
                    && let Some(it) = init_t
                    && (type_mentions_param(*want, tp) || type_mentions_param(it, tp))
                    && !same_type(*want, it)
                {
                    if !type_mentions_param(*want, tp) {
                        return Err(bound_concrete_mismatch(location, *want, tp));
                    }
                    return Err(bound_concrete_mismatch(location, *want, &it.display()));
                }
                let bound_ty = *ty.as_ref().or(init_t.as_ref()).unwrap_or(&Type::Int);
                if let Some(top) = env.last_mut() {
                    top.insert(name.clone(), bound_ty);
                }
            }
            Stmt::Assign {
                name,
                name_loc,
                value,
            } => {
                self.check_assign_bound(name, name_loc, value, env, return_ty, tp)?;
            }
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    self.check_cond_bound(cond, env, return_ty, tp, "an `if` condition on `T`")?;
                    self.check_body_bound(b, env, return_ty, tp, false)?;
                }
                if let Some(b) = else_block {
                    self.check_body_bound(b, env, return_ty, tp, false)?;
                }
            }
            Stmt::While { cond, body } => {
                self.check_cond_bound(cond, env, return_ty, tp, "a `while` condition on `T`")?;
                self.check_body_bound(body, env, return_ty, tp, false)?;
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                self.check_body_bound(body, env, return_ty, tp, false)?;
            }
            Stmt::Return { value, .. } => {
                self.check_return_bound(value.as_ref(), env, return_ty, tp)?;
            }
            Stmt::Discard { expr, .. } | Stmt::Expr { expr } => {
                self.check_expr_bound(expr, env, return_ty, tp)?;
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
        Ok(())
    }

    fn check_cond_bound(
        &self,
        cond: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
        label: &str,
    ) -> Result<(), Diagnostic> {
        if self.mentions(cond, env, return_ty, tp) {
            return Err(bound_body_op(&cond.location, label));
        }
        self.check_expr_bound(cond, env, return_ty, tp)
    }

    fn check_assign_bound(
        &self,
        name: &str,
        name_loc: &Location,
        value: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        self.check_expr_bound(value, env, return_ty, tp)?;
        let Some(target) = Self::env_get(env, name) else {
            return Ok(());
        };
        if type_mentions_param(target, tp) && !self.mentions(value, env, return_ty, tp) {
            let vt = self
                .expr_type(value, env, return_ty, tp)
                .unwrap_or(Type::Int);
            return Err(bound_concrete_mismatch(name_loc, target, &vt.display()));
        }
        if !type_mentions_param(target, tp) && self.mentions(value, env, return_ty, tp) {
            return Err(bound_concrete_mismatch(name_loc, target, tp));
        }
        Ok(())
    }

    fn check_return_bound(
        &self,
        value: Option<&Expr>,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        let Some(v) = value else {
            return Ok(());
        };
        self.check_expr_bound(v, env, return_ty, tp)?;
        self.check_return_value_bound(v, env, return_ty, tp)
    }

    fn check_return_value_bound(
        &self,
        value: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        if !tp.is_empty() && self.mentions(value, env, return_ty, tp) {
            return match return_ty {
                Some(rt) if !type_mentions_param(rt, tp) => {
                    Err(bound_concrete_mismatch(&value.location, rt, tp))
                }
                None => Err(bound_body_op(
                    &value.location,
                    "a `T` value returned from a function returning no value",
                )),
                _ => Ok(()),
            };
        }
        let Some(rt) = return_ty else {
            return Ok(());
        };
        if type_mentions_param(rt, tp)
            && let Some(vt) = self.expr_type(value, env, return_ty, tp)
            && !type_mentions_param(vt, tp)
            && !same_type(vt, rt)
        {
            return Err(bound_concrete_mismatch(&value.location, rt, &vt.display()));
        }
        Ok(())
    }

    fn check_expr_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
            ExprKind::Paren(inner) => self.check_expr_bound(inner, env, return_ty, tp)?,
            ExprKind::Unary {
                operand, op_loc, ..
            } => {
                self.check_expr_bound(operand, env, return_ty, tp)?;
                if self.mentions(operand, env, return_ty, tp) {
                    return Err(bound_body_op(op_loc, "a unary operator on `T`"));
                }
            }
            ExprKind::Binary {
                lhs,
                rhs,
                op_loc,
                op,
            } => {
                self.check_expr_bound(lhs, env, return_ty, tp)?;
                self.check_expr_bound(rhs, env, return_ty, tp)?;
                if self.mentions(lhs, env, return_ty, tp) || self.mentions(rhs, env, return_ty, tp)
                {
                    let label = format!("operator `{}` on `T`", op.symbol());
                    return Err(bound_body_op(op_loc, &label));
                }
            }
            ExprKind::Print { args, kw_loc } => {
                for a in args {
                    self.check_expr_bound(a, env, return_ty, tp)?;
                    if self.mentions(a, env, return_ty, tp) {
                        return Err(bound_body_op(kw_loc, "`print` of a `T` value"));
                    }
                }
            }
            ExprKind::Propagate { operand, q_loc } => {
                self.check_expr_bound(operand, env, return_ty, tp)?;
                if self.mentions(operand, env, return_ty, tp) {
                    return Err(bound_body_op(q_loc, "postfix `?` on `T`"));
                }
            }
            ExprKind::Field { base, name_loc, .. } => {
                self.check_expr_bound(base, env, return_ty, tp)?;
                if self.mentions(base, env, return_ty, tp) {
                    return Err(bound_body_op(name_loc, "field access on `T`"));
                }
            }
            ExprKind::Case {
                qualifier,
                case,
                value,
                ..
            } => {
                if let Some(v) = value {
                    self.check_expr_bound(v, env, return_ty, tp)?;
                    if self.mentions(v, env, return_ty, tp)
                        && let Some(pty) = self.case_payload_target(qualifier.as_deref(), case, tp)
                        && !type_mentions_param(pty, tp)
                    {
                        return Err(bound_concrete_mismatch(&v.location, pty, tp));
                    }
                }
            }
            ExprKind::Construct { .. } | ExprKind::Call { .. } => {
                self.check_construct_or_call_bound(expr, env, return_ty, tp)?;
            }
            ExprKind::If { .. } | ExprKind::Block(_) | ExprKind::Match { .. } => {
                self.check_branch_expr_bound(expr, env, return_ty, tp)?;
            }
        }
        Ok(())
    }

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
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    if self.mentions(cond, env, return_ty, tp) {
                        return Err(bound_body_op(&cond.location, "an `if` condition on `T`"));
                    }
                    self.check_expr_bound(cond, env, return_ty, tp)?;
                    self.check_body_bound(b, env, return_ty, tp, false)?;
                }
                if let Some(b) = else_block {
                    self.check_body_bound(b, env, return_ty, tp, false)?;
                }
                let mut tys = Vec::new();
                for (_, b) in branches {
                    if let (Some(t), Some(vt)) =
                        (&b.tail, self.block_tail_type(b, env, return_ty, tp))
                    {
                        tys.push((vt, t.location));
                    }
                }
                if let Some(b) = else_block
                    && let (Some(t), Some(vt)) =
                        (&b.tail, self.block_tail_type(b, env, return_ty, tp))
                {
                    tys.push((vt, t.location));
                }
                check_types_agree_on_param(&tys, tp)?;
            }
            ExprKind::Block(b) => self.check_body_bound(b, env, return_ty, tp, false)?,
            ExprKind::Match {
                scrutinee,
                arms,
                kw_loc,
                ..
            } => {
                let sty = self.expr_type(scrutinee, env, return_ty, tp);
                if sty.is_some_and(|t| matches!(t, Type::Record(name, _) if name == tp)) {
                    return Err(bound_body_op(kw_loc, "a `match` scrutinee of type `T`"));
                }
                self.check_expr_bound(scrutinee, env, return_ty, tp)?;
                let mut arm_types = Vec::new();
                for arm in arms {
                    let binding =
                        arm_pattern_binding(&arm.pattern, sty, self.records, self.functions);
                    let arm_env = env_with_arm_binding(env, binding);
                    self.check_body_bound(&arm.body, &arm_env, return_ty, tp, false)?;
                    if let (Some(t), Some(vt)) = (
                        &arm.body.tail,
                        self.block_tail_type(&arm.body, &arm_env, return_ty, tp),
                    ) {
                        arm_types.push((vt, t.location));
                    }
                }
                check_types_agree_on_param(&arm_types, tp)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn check_construct_or_call_bound(
        &self,
        expr: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::Construct {
                fields,
                name,
                name_loc,
                ..
            } => {
                for f in fields {
                    self.check_expr_bound(&f.value, env, return_ty, tp)?;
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
            }
            ExprKind::Call { name, args, .. } => {
                for a in args {
                    self.check_expr_bound(a, env, return_ty, tp)?;
                }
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

fn reject_internal_instance_calls(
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

fn check_types_agree_on_param(tys: &[(Type, Location)], tp: &str) -> Result<(), Diagnostic> {
    if tp.is_empty() {
        return Ok(());
    }
    let Some((first, _)) = tys.first() else {
        return Ok(());
    };
    for (vt, loc) in &tys[1..] {
        if same_type(*first, *vt) {
            continue;
        }
        let first_has = type_mentions_param(*first, tp);
        let vt_has = type_mentions_param(*vt, tp);
        if !first_has && !vt_has {
            continue;
        }
        if !first_has {
            return Err(bound_concrete_mismatch(loc, *first, tp));
        }
        if !vt_has {
            return Err(bound_concrete_mismatch(loc, *vt, tp));
        }
        return Err(bound_concrete_mismatch(loc, *first, &vt.display()));
    }
    Ok(())
}
