//! Type-parameter `T` unification, `Copy`-bound substitution checks and
//! shared symbolic/concrete call inference for generic templates.

use super::*;

/// Structural equality of written types, ignoring source locations.
pub(super) fn same_type(a: Type, b: Type) -> bool {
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

/// Extracts the type substituted for `callee_tp` when a parameter of type
/// `param_ty` receives an argument of type `arg_ty` containing `caller_tp`.
fn extract_symbolic_binding(
    param_ty: Type,
    arg_ty: Type,
    callee_tp: &str,
    caller_tp: &str,
) -> Option<Type> {
    match param_ty {
        Type::Record(name, _) if name == callee_tp => {
            if type_mentions_param(arg_ty, caller_tp) {
                Some(arg_ty)
            } else {
                None
            }
        }
        Type::Option(inner, _) => match arg_ty {
            Type::Option(ai, _) => extract_symbolic_binding(*inner, *ai, callee_tp, caller_tp),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a parameter type mentioning `callee_tp` can accept `arg_ty`
/// (which mentions `caller_tp`) under every `Copy` substitution of `caller_tp`.
fn symbolic_shape_matches(param_ty: Type, arg_ty: Type, callee_tp: &str) -> bool {
    match param_ty {
        Type::Record(name, _) if name == callee_tp => true,
        Type::Option(inner, _) => match arg_ty {
            Type::Option(ai, _) => symbolic_shape_matches(*inner, *ai, callee_tp),
            _ => false,
        },
        Type::Result(..) => same_type(param_ty, arg_ty),
        Type::Int => matches!(arg_ty, Type::Int),
        Type::Bool => matches!(arg_ty, Type::Bool),
        Type::Record(..) => same_type(param_ty, arg_ty),
    }
}

fn concrete_type_mismatch(
    records: &RecordTable,
    functions: &HashMap<String, usize>,
    loc: Location,
    expected: Type,
    found: Type,
) -> Option<Diagnostic> {
    let expected_ht = resolve_type_pos(expected, records, functions, Edition::M2, false).ok()?;
    let found_ht = resolve_type_pos(found, records, functions, Edition::M2, false).ok()?;
    if expected_ht == found_ht {
        return None;
    }
    Some(type_mismatch(loc, expected_ht, found_ht))
}

pub(super) fn type_param_disagree(
    location: &Location,
    param: &str,
    a: Type,
    b: Type,
) -> Diagnostic {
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

pub(super) fn cannot_infer(location: &Location, fn_name: &str, param: &str) -> Diagnostic {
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

pub(super) fn non_copy_substitution(location: &Location, ty: Type) -> Diagnostic {
    let ty_text = ty.display();
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type `{ty_text}` does not satisfy the `Copy` bound of `T`"),
        "`T: Copy` accepts `Int`, `Bool`, scalar records and variants and `Option` of a `Copy` type, never unit or `Result`.",
        "pass a `Copy` value such as an `Int`, `Bool` or scalar record instead.".to_string(),
    )
}

pub(super) fn instance_limit(location: &Location, limit: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E1140,
        *location,
        format!("more than {limit} distinct generic instances in one program"),
        "each distinct `(generic function, T)` substitution emits one monomorphized function, and type-changing recursion can grow without bound.".to_string(),
        "reduce the number of distinct types passed to generic functions, or use a non-generic function.".to_string(),
    )
}

/// Whether a substituted AST type is a `Copy` type (subject to layout checks).
pub(super) fn is_copy_substitution(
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

pub(super) fn param_result_type_location(ty: Type, param: &str) -> Option<Location> {
    match ty {
        Type::Result(_, _, loc) if type_mentions_param(ty, param) => Some(loc),
        Type::Option(inner, _) => param_result_type_location(*inner, param),
        Type::Result(ok, err, _) => param_result_type_location(*ok, param)
            .or_else(|| param_result_type_location(*err, param)),
        _ => None,
    }
}

pub(super) fn non_copy_label(location: &Location, label: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1137,
        *location,
        format!("type `{label}` does not satisfy the `Copy` bound of `T`"),
        "`T: Copy` accepts `Int`, `Bool`, scalar records and variants and `Option` of a `Copy` type, never unit or `Result`.",
        "pass a `Copy` value such as an `Int`, `Bool` or scalar record instead.".to_string(),
    )
}

impl<'a> Specializer<'a> {
    /// Read-only inference of a generic template's substituted return type
    /// for `expr_type` (used before and during rewriting). Shares the single
    /// symbolic unifier (`infer_template_call`) with `rewrite_call` and
    /// definition-site checking so all three agree on `T`.
    pub(super) fn infer_template_return_type(
        &self,
        template_idx: usize,
        args: &[Expr],
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Option<Type> {
        let inf = self
            .infer_template_call(
                template_idx,
                args,
                (env, return_ty, tp),
                (Location::start(), Context::Value, false),
            )
            .ok()?;
        let tmpl = &self.program.functions[template_idx];
        let tname = tmpl.type_param.as_ref()?.name.as_str();
        let replacement = inf.concrete.or(inf.symbolic)?;
        tmpl.return_type
            .map(|rt| subst_type(rt, tname, replacement))
    }

    /// The single structural unifier for a generic call's `T` positions.
    ///
    /// Checks callee arity (`E1103`), concrete non-`T` positions (`E1101`),
    /// unit/caller-`T` shape rules (`E1137`/`E1139`), and collects
    /// both the concrete substitution and any caller-template symbolic
    /// substitution. Never emits or enqueues an instance.
    pub(super) fn infer_template_call(
        &self,
        template_idx: usize,
        args: &[Expr],
        scope: (&Env, Option<Type>, &str),
        call_site: (Location, Context, bool),
    ) -> Result<TemplateCallInference, Diagnostic> {
        let (env, return_ty, tp) = scope;
        let (callee_loc, ctx, parenthesised) = call_site;
        let tmpl = &self.program.functions[template_idx];
        self.check_template_arity(tmpl, args.len(), (callee_loc, ctx, parenthesised))?;
        let tname = tmpl
            .type_param
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("");
        let scan = UnknownScan::new(
            self.records,
            self.functions,
            &self.templates,
            &self.deferred_sentinels,
        );
        let mut inf = TemplateCallInference::default();
        for (arg, param) in args.iter().zip(&tmpl.params) {
            // An undefined variable in an argument cannot supply a type for
            // `T` inference: report `E1001` (never `E1138` cannot-infer) with
            // the argument's position context (or free context for `T`).
            if let Some((uname, uloc)) = scan.find(arg, env) {
                let pctx = self.expected_pos_context(param.ty, tp, false);
                let undef_ctx = match pctx {
                    Context::SymbolicParam(_) => Context::Value,
                    other => other,
                };
                return Err(undefined_variable(&uloc, &uname, undef_ctx));
            }
            if !type_mentions_param(param.ty, tname) {
                self.check_non_param_type(param.ty, arg, env, return_ty, tp)?;
                continue;
            }
            if self.expr_is_unit(arg, env, return_ty, tp) {
                return Err(non_copy_label(&arg.location, "unit"));
            }
            // Explicitly separate inference-contributing states from
            // context-dependent ones: `Never` (never-completing argument)
            // takes its type from the other `T` positions (or fails
            // `cannot_infer` if none fix `T`), and `Pending` (`Option::None`)
            // never determines `T` alone. Neither is ever coerced to `Int`.
            let aty_opt = match self.expr_state(arg, env, return_ty, tp) {
                super::type_state::TypeState::Concrete(t)
                | super::type_state::TypeState::Symbolic(t) => Some(t),
                super::type_state::TypeState::Never
                | super::type_state::TypeState::Pending
                | super::type_state::TypeState::Unit => None,
            };
            let Some(aty) = aty_opt else {
                continue;
            };
            if !tp.is_empty() && type_mentions_param(aty, tp) {
                self.merge_symbolic_arg(&mut inf, param.ty, aty, tname, tp, arg.location)?;
            } else {
                unify_param_type(param.ty, aty, tname, &mut inf.concrete, arg.location)?;
            }
        }
        Ok(inf)
    }

    /// Checks a generic template call's argument count (`E1103`) without
    /// coercing a `T`-dependent return type into a placeholder `Int` or `Unit`.
    /// When the callee's return type mentions its own type parameter, the
    /// return `HType` is unknown at definition time and a symbolic-aware help
    /// is emitted.
    pub(super) fn check_template_arity(
        &self,
        tmpl: &ast::Function,
        found: usize,
        site: (Location, Context, bool),
    ) -> Result<(), Diagnostic> {
        if found == tmpl.params.len() {
            return Ok(());
        }
        let (location, context, parenthesised) = site;
        let tname = tmpl
            .type_param
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("");
        let concrete_return = match tmpl.return_type {
            None => Some(HType::Unit),
            Some(rt) if type_mentions_param(rt, tname) => None,
            Some(rt) => resolve_type_pos(rt, self.records, self.functions, Edition::M2, true).ok(),
        };
        match concrete_return {
            Some(callee_return) => Err(wrong_argument_count(WrongArgumentCall {
                location: &location,
                name: &tmpl.name,
                expected: tmpl.params.len(),
                found,
                context,
                callee_return,
                parenthesised,
                edition: Edition::M2,
            })),
            None => Err(wrong_argument_count_symbolic_return(
                &location,
                &tmpl.name,
                tmpl.params.len(),
                found,
                context,
                parenthesised,
            )),
        }
    }

    /// Checks a non-`T` parameter position of a generic call against an
    /// argument whose type is already known and does not mention `T`.
    fn check_non_param_type(
        &self,
        param_ty: Type,
        arg: &Expr,
        env: &Env,
        return_ty: Option<Type>,
        tp: &str,
    ) -> Result<(), Diagnostic> {
        // Never-completing (`Never`), unit (`Unit`) and context-pending
        // (`Pending`) arguments carry no concrete non-`T` value type here;
        // their inner concrete errors and unit rules run in position checks
        // and after instantiation. Never substitute `Int` for them.
        let Some(aty) = self.expr_state(arg, env, return_ty, tp).ast_type() else {
            return Ok(());
        };
        if !tp.is_empty() && type_mentions_param(aty, tp) {
            return Ok(());
        }
        if let Some(d) =
            concrete_type_mismatch(self.records, self.functions, arg.location, param_ty, aty)
        {
            return Err(d);
        }
        Ok(())
    }

    /// Merges one symbolic argument's contribution into a shared inference.
    fn merge_symbolic_arg(
        &self,
        inf: &mut TemplateCallInference,
        param_ty: Type,
        aty: Type,
        tname: &str,
        tp: &str,
        loc: Location,
    ) -> Result<(), Diagnostic> {
        if !symbolic_shape_matches(param_ty, aty, tname) {
            return Err(type_param_structure(&loc, tname, param_ty, aty));
        }
        let bound = extract_symbolic_binding(param_ty, aty, tname, tp).unwrap_or(aty);
        match inf.symbolic {
            Some(prev) if !same_type(prev, bound) => {
                return Err(type_param_disagree(&loc, tname, prev, bound));
            }
            None => inf.symbolic = Some(bound),
            Some(_) => {}
        }
        Ok(())
    }
}
