//! Type checking of case constructors (`Option`/`Result`/user variant),
//! postfix `?` propagation and `match` patterns, exhaustiveness and arm bodies.
//! Extracted from `checker.rs` so expression dispatch and sum-type/match
//! checking evolve in separate modules.

use super::*;

pub(in crate::sema) type ArmPayloadBinding = (String, HType, Location);
pub(in crate::sema) type PlannedBinding = Option<ArmPayloadBinding>;
pub(in crate::sema) type PlannedPattern = (hir::MatchSelector, PlannedBinding);

#[derive(Clone, Copy)]
struct ArmBodySpec {
    arm_ty: Option<HType>,
    statement_like: bool,
    change_others: bool,
    rmode: ResultUse,
    outer_loc: Location,
}

/// Locations and AST pieces of one case constructor expression.
pub(super) struct CaseSite<'a> {
    pub(super) location: Location,
    pub(super) qualifier: Option<&'a str>,
    pub(super) qualifier_loc: Location,
    pub(super) case: &'a str,
    pub(super) case_loc: Location,
    pub(super) value: Option<&'a ast::Expr>,
    pub(super) parenthesised: bool,
    pub(super) open_loc: Option<Location>,
}

/// Checks payload presence and surplus-parenthesis shape (`E1017`) of a case
/// constructor header, before checking the payload expression itself.
///
/// Shared by `Checker::check_case_payload_shape` and generic template precheck
/// (`check_concrete_case_bound`, `check_result_payload_shape_bound`) so surplus
/// `()` / argument, missing payload and `open_loc` / outer-location attribution
/// come from one rule definition.
pub(in crate::sema::check) fn check_case_payload_presence(
    value: Option<&ast::Expr>,
    parenthesised: bool,
    location: Location,
    open_loc: Option<Location>,
    variant: &'static crate::hir::VariantType,
    case: &'static crate::hir::VariantCase,
) -> Result<(), Diagnostic> {
    match (case.payload, value) {
        (None, Some(inner)) => {
            // Evaluate/typecheck nothing unnecessary: report surplus `()` or
            // surplus argument at the opening `(` (or expression).
            let at = open_loc.unwrap_or(inner.location);
            Err(case_payload_shape(&at, variant, case, true))
        }
        (None, None) if parenthesised => {
            let at = open_loc.unwrap_or(location);
            Err(case_payload_shape(&at, variant, case, true))
        }
        (None, None) => Ok(()),
        (Some(_), None) => {
            let at = open_loc.unwrap_or(location);
            Err(case_payload_shape(&at, variant, case, false))
        }
        (Some(_), Some(_)) => Ok(()),
    }
}

impl Checker<'_> {
    /// Checks a case constructor `Variant::Case` / `Variant::Case(v)` or
    /// `Option::None` / `Option::Some(v)` (M2 edition).
    pub(super) fn check_case(&mut self, site: CaseSite<'_>) -> Result<hir::Expr, Diagnostic> {
        let Some(qualifier) = site.qualifier else {
            // Unqualified cases are not produced by the parser today; keep a
            // deterministic diagnostic if called programmatically.
            return Err(unknown_callee(&site.case_loc, site.case, self.context));
        };
        if qualifier == "Option" {
            return self.check_option_case(site);
        }
        if self.edition == Edition::M2 && qualifier == "Result" {
            return self.check_result_case(site);
        }
        let variant = if let Some(variant) = self.records.variant(qualifier) {
            variant
        } else {
            return Err(case_path_error(&site.qualifier_loc, qualifier));
        };
        let Some(case) = variant.case(site.case) else {
            return Err(unknown_case(&site.case_loc, variant.name, site.case, true));
        };
        let payload = self.check_case_payload_shape(
            site.value,
            site.parenthesised,
            site.location,
            site.open_loc,
            variant,
            case,
        )?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: case.tag,
                payload: payload.map(Box::new),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    pub(super) fn check_option_case(
        &mut self,
        site: CaseSite<'_>,
    ) -> Result<hir::Expr, Diagnostic> {
        // Resolve `Option<T>`: `Some(v)` infers T from v when unannotated (or
        // uses the expected Option<T>'s T when present); `None` requires an
        // expected Option<T>.
        let expected_option: Option<HType> = match required_type(self.context) {
            Some(h @ HType::Variant(v)) if v.builtin => Some(h),
            _ => None,
        };
        if site.case != "None" && site.case != "Some" {
            return Err(unknown_case(&site.case_loc, "Option", site.case, true));
        }
        if site.case == "None" {
            let variant = self.option_none_layout(expected_option, site.location)?;
            let case = variant.case("None").expect("Option has None");
            let payload = self.check_case_payload_shape(
                site.value,
                site.parenthesised,
                site.location,
                site.open_loc,
                variant,
                case,
            )?;
            return Ok(hir::Expr {
                kind: hir::ExprKind::VariantCase {
                    variant,
                    tag: 0,
                    payload: payload.map(Box::new),
                },
                ty: HType::Variant(variant),
                location: site.location,
            });
        }

        // `Some`: check payload against inner type when known from context,
        // otherwise infer from the payload itself (which must be non-unit).
        if site.value.is_none() {
            if matches!(self.context, Context::SymbolicParam(_)) {
                let variant = self.records.option_checked(HType::Int, site.location)?;
                let case = variant.case("Some").expect("Option has Some");
                return Err(case_payload_shape(&site.location, variant, case, false));
            }
            if expected_option.is_some() {
                let inner = expected_option
                    .and_then(|ty| match ty {
                        HType::Variant(v) => v.case("Some").and_then(|case| case.payload),
                        _ => None,
                    })
                    .unwrap_or(HType::Int);
                let variant = self.records.option_checked(inner, site.location)?;
                let case = variant.case("Some").expect("Option has Some");
                return Err(case_payload_shape(&site.location, variant, case, false));
            }
            return Err(unresolved_option_type(&site.location, "Some"));
        }
        let value_ast = site.value.expect("checked above");
        let inner_ty: Option<HType> = expected_option.and_then(|ty| match ty {
            HType::Variant(v) => v.case("Some").and_then(|case| case.payload),
            _ => None,
        });
        let value_hir = match inner_ty {
            Some(expected_inner) => {
                let checked = self.expected(value_ast, expected_inner)?;
                if checked.ty != expected_inner {
                    return Err(type_mismatch(checked.location, expected_inner, checked.ty));
                }
                checked
            }
            None => {
                let checked = self.value(value_ast)?;
                if checked.ty == HType::Unit {
                    return Err(unit_where_value_for_init(checked.location, value_ast));
                }
                checked
            }
        };
        let variant = self.records.option_checked(value_hir.ty, site.location)?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: 1,
                payload: Some(Box::new(value_hir)),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    /// Checks `Result::Ok(v)` / `Result::Err(e)` (M2 edition). Both type
    /// arguments come from the declared `Result<T, E>` return or tail type of
    /// the surrounding function or branch (`Context::Return` or `Context::Tail`
    /// propagated through value forwarding); otherwise `E1135`.
    fn option_none_layout(
        &self,
        expected_option: Option<HType>,
        loc: Location,
    ) -> Result<&'static crate::hir::VariantType, Diagnostic> {
        let inner = match expected_option {
            Some(HType::Variant(v)) => v
                .case("Some")
                .and_then(|case| case.payload)
                .unwrap_or(HType::Int),
            _ if matches!(self.context, Context::SymbolicParam(_)) => HType::Int,
            _ => return Err(unresolved_option_type(&loc, "None")),
        };
        self.records.option_checked(inner, loc)
    }

    pub(super) fn check_result_case(
        &mut self,
        site: CaseSite<'_>,
    ) -> Result<hir::Expr, Diagnostic> {
        let (variant, case, _) =
            resolve_result_case_header(site.case, self.context, &site.location, &site.case_loc)?;
        let payload = self.check_case_payload_shape(
            site.value,
            site.parenthesised,
            site.location,
            site.open_loc,
            variant,
            case,
        )?;
        Ok(hir::Expr {
            kind: hir::ExprKind::VariantCase {
                variant,
                tag: case.tag,
                payload: payload.map(Box::new),
            },
            ty: HType::Variant(variant),
            location: site.location,
        })
    }

    /// Checks postfix `?` (M2 edition):
    /// 1. the operand is checked as a `?` operand (never `E1130`);
    /// 2. its type must be `Result<T, E>` (`E1132` at `?`), checked before the
    ///    enclosing function's return type (`E1133`) and the error domain
    ///    identity (`E1134`, naming both error types at `?`).
    pub(super) fn infer_propagate(
        &mut self,
        location: Location,
        operand: &ast::Expr,
        q_loc: Location,
    ) -> Result<hir::Expr, Diagnostic> {
        // Evaluate operand subexpressions first; its own Result value is
        // consumed by `?`, so `ResultUse::Consume`.
        let operand_checked = self.infer_with_use(
            operand,
            Context::PropagateResult,
            ResultUse::Consume,
            operand.location,
        )?;
        let enclosing_err = if self.is_main || self.edition != Edition::M2 {
            None
        } else {
            match self.return_type {
                HType::Variant(v) if v.is_result() => Some(v),
                _ => None,
            }
        };
        propagate_type_rule(
            &q_loc,
            Some(operand_checked.ty),
            enclosing_err,
            self.return_type,
        )?;
        let (ok_ty, operand_err) = match operand_checked.ty {
            HType::Variant(v) if v.is_result() => (
                v.case("Ok").and_then(|c| c.payload).unwrap_or(HType::Int),
                v.case("Err").and_then(|c| c.payload).unwrap_or(HType::Int),
            ),
            other => (other, HType::Int),
        };

        Ok(hir::Expr {
            kind: hir::ExprKind::Propagate {
                operand: Box::new(operand_checked),
                error_ty: operand_err,
            },
            ty: ok_ty,
            location,
        })
    }

    /// Checks the one-payload or zero-payload shape of a case constructor
    /// (or a `Some`/`None` when built through a known variant).
    pub(super) fn check_case_payload_shape(
        &mut self,
        value: Option<&ast::Expr>,
        parenthesised: bool,
        location: Location,
        open_loc: Option<Location>,
        variant: &'static crate::hir::VariantType,
        case: &'static crate::hir::VariantCase,
    ) -> Result<Option<hir::Expr>, Diagnostic> {
        check_case_payload_presence(value, parenthesised, location, open_loc, variant, case)?;
        match (case.payload, value) {
            (None, None) => Ok(None),
            (Some(expected), Some(inner)) => {
                let wanted = expected;
                let checked = self.expected(inner, wanted)?;
                if checked.ty != wanted {
                    return Err(type_mismatch(checked.location, wanted, checked.ty));
                }
                Ok(Some(checked))
            }
            // Unreachable after `check_case_payload_presence` succeeds.
            _ => Ok(None),
        }
    }

    /// Checks a `match` expression (M2 edition, `docs/design/m2/language.md`):
    ///
    /// 1. scrutinee checked once;
    /// 2. patterns validated in written order and coverage checked
    ///    (reporting at `match` / later pattern);
    /// 3. only after coverage succeeds, arm bodies checked in written
    ///    order with typed joins.
    fn plan_match_patterns(
        &self,
        scrutinee_ty: HType,
        arms: &[ast::MatchArm],
        scrutinee_hir: &hir::Expr,
        kw_loc: &Location,
    ) -> Result<Vec<PlannedPattern>, Diagnostic> {
        plan_match_coverage(scrutinee_ty, arms, scrutinee_hir.location, kw_loc)
    }

    pub(super) fn check_match(
        &mut self,
        location: Location,
        scrutinee: &ast::Expr,
        kw_loc: &Location,
        arms: &[ast::MatchArm],
        _close_loc: &Location,
    ) -> Result<hir::Expr, Diagnostic> {
        let scrutinee_hir = self.infer_with_use(
            scrutinee,
            Context::ConsumeResult,
            ResultUse::Consume,
            scrutinee.location,
        )?;
        let scrutinee_ty = scrutinee_hir.ty;
        if matches!(scrutinee_ty, HType::Unit | HType::Record(_)) {
            return Err(invalid_match_target(&scrutinee_hir.location, scrutinee_ty));
        }
        let planned = self.plan_match_patterns(scrutinee_ty, arms, &scrutinee_hir, kw_loc)?;

        let statement_like = is_statement_like_context(self.context);
        let rmode = if statement_like {
            ResultUse::Discard
        } else {
            self.result_use
        };
        let outer_loc = self.result_outer_loc;
        let wanted = if statement_like {
            None
        } else {
            required_type(self.context)
        };
        let change_others = !statement_like && wanted.is_none();
        let mut arm_ty = wanted;
        let mut checked_arms = Vec::with_capacity(arms.len());
        for (index, arm) in arms.iter().enumerate() {
            let completing = block_completes(&arm.body);
            let spec = ArmBodySpec {
                arm_ty,
                statement_like,
                change_others,
                rmode,
                outer_loc,
            };
            let hir_arm = self.match_arm_body(arm, planned[index].0, &planned[index].1, spec)?;
            if !statement_like && completing && arm_ty.is_none() {
                arm_ty = hir_arm.body.tail.as_ref().map(|tail| tail.ty);
            }
            checked_arms.push(hir_arm);
        }
        let completes =
            expr_completes(scrutinee) && arms.iter().any(|arm| block_completes(&arm.body));
        let ty = if statement_like {
            HType::Unit
        } else {
            arm_ty.unwrap_or_else(|| self.fallback_value_type())
        };
        if !statement_like {
            check_result_exit(self.edition, ty, rmode, outer_loc)?;
        }
        Ok(hir::Expr {
            kind: hir::ExprKind::Match {
                scrutinee: Box::new(scrutinee_hir),
                arms: checked_arms,
                completes,
            },
            ty,
            location,
        })
    }

    fn match_arm_body(
        &mut self,
        arm: &ast::MatchArm,
        selector: hir::MatchSelector,
        binding: &PlannedBinding,
        spec: ArmBodySpec,
    ) -> Result<hir::MatchArm, Diagnostic> {
        let ArmBodySpec {
            arm_ty,
            statement_like,
            change_others,
            rmode,
            outer_loc,
        } = spec;
        let body = &arm.body;
        if statement_like || !block_completes(body) {
            self.push_scope();
            let slot_binding = self.bind_arm_payload(binding);
            let checked = self.discard_block_without_new_scope(body)?;
            self.pop_scope();
            return Ok(hir::MatchArm {
                selector,
                binding: slot_binding,
                body: checked,
            });
        }
        let context_origin = self.context;
        self.push_scope();
        let slot_binding = self.bind_arm_payload(binding);
        let mut statements = Vec::with_capacity(body.statements.len());
        for statement in &body.statements {
            statements.push(self.statement(statement)?);
        }
        let plan = branch_tail_plan(context_origin, arm_ty, rmode);
        let tail = match &body.tail {
            Some(tail) => {
                let inferred = self.infer_with_use(tail, plan.ctx, rmode, outer_loc);
                let checked = if plan.strip_repairs {
                    inferred.map_err(Diagnostic::without_repairs)?
                } else {
                    inferred?
                };
                let check = branch_tail_check(
                    checked.location,
                    plan.expected,
                    checked.ty,
                    change_others,
                    true,
                );
                if let Err(d) = check {
                    self.pop_scope();
                    return Err(d);
                }
                Some(checked)
            }
            None => {
                self.pop_scope();
                return Err(branch_unit_value(body.location, plan.expected));
            }
        };
        self.pop_scope();
        Ok(hir::MatchArm {
            selector,
            binding: slot_binding,
            body: hir::Block { statements, tail },
        })
    }

    fn discard_block_without_new_scope(
        &mut self,
        block: &ast::Block,
    ) -> Result<hir::Block, Diagnostic> {
        let mut statements = Vec::with_capacity(block.statements.len());
        for statement in &block.statements {
            statements.push(self.statement(statement)?);
        }
        let tail = match &block.tail {
            Some(tail) => Some(self.discarded(tail)?),
            None => None,
        };
        Ok(hir::Block { statements, tail })
    }

    /// Introduces the payload binding of a match arm into the current scope,
    /// allocating a fresh slot and BindingId and recording the Declare use.
    fn bind_arm_payload(&mut self, binding: &PlannedBinding) -> Option<(u32, HType)> {
        let (name, ty, loc) = binding.as_ref()?;
        let slot = self.allocate_slot();
        let id = self.allocate_binding();
        self.record_use(id, hir::BindingUseKind::Declare, *loc);
        self.bind(
            name.clone(),
            Binding {
                ty: *ty,
                slot,
                id,
                mutable: false,
                parameter: false,
                placeholder_ty: false,
            },
        );
        Some((slot, *ty))
    }
}

/// Validates `match` patterns, payload binding shapes and exhaustiveness in
/// written order for `scrutinee_ty` (`docs/design/m2/language.md` REQ-002 to
/// REQ-005): shared verbatim between the ordinary checker and generic
/// template definition checks so `Option<T>`, `Bool`, `Int` and variant
/// patterns report identical diagnostics in both places.
pub(in crate::sema) fn plan_match_coverage(
    scrutinee_ty: HType,
    arms: &[ast::MatchArm],
    scrutinee_loc: Location,
    kw_loc: &Location,
) -> Result<Vec<PlannedPattern>, Diagnostic> {
    let mut seen_cases: Vec<u32> = Vec::new();
    let mut seen_ints: Vec<i64> = Vec::new();
    let mut seen_bools: Vec<bool> = Vec::new();
    let mut wildcard_seen = false;
    let mut planned = Vec::with_capacity(arms.len());
    for arm in arms {
        let p = &arm.pattern;
        match scrutinee_ty {
            HType::Variant(variant) => {
                if let PatternKind::Wildcard = p.kind {
                    return Err(wildcard_on_closed(&p.location, scrutinee_ty));
                }
                let selector = plan_variant_pattern(variant, scrutinee_ty, p, &seen_cases)?;
                if let hir::MatchSelector::Tag(tag) = selector.0 {
                    seen_cases.push(tag);
                }
                planned.push(selector);
            }
            HType::Bool => {
                if matches!(p.kind, PatternKind::Wildcard) {
                    return Err(wildcard_on_closed(&p.location, scrutinee_ty));
                }
                let PatternKind::Bool(value) = p.kind else {
                    return Err(pattern_type_mismatch(
                        &p.location,
                        scrutinee_ty,
                        &pattern_description(&p.kind),
                    ));
                };
                if seen_bools.contains(&value) {
                    return Err(redundant_arm(
                        &p.location,
                        if value { "`true`" } else { "`false`" },
                    ));
                }
                seen_bools.push(value);
                planned.push((hir::MatchSelector::Bool(value), None));
            }
            HType::Int => match p.kind {
                PatternKind::Wildcard => {
                    if wildcard_seen {
                        return Err(unreachable_arm(&p.location));
                    }
                    wildcard_seen = true;
                    planned.push((hir::MatchSelector::Wildcard, None));
                }
                PatternKind::Int(value) => {
                    if wildcard_seen {
                        return Err(unreachable_arm(&p.location));
                    }
                    if seen_ints.contains(&value) {
                        return Err(redundant_arm(&p.location, &format!("integer `{value}`")));
                    }
                    seen_ints.push(value);
                    planned.push((hir::MatchSelector::Int(value), None));
                }
                _ => {
                    return Err(pattern_type_mismatch(
                        &p.location,
                        scrutinee_ty,
                        &pattern_description(&p.kind),
                    ));
                }
            },
            HType::Unit | HType::Record(_) => {
                return Err(invalid_match_target(&scrutinee_loc, scrutinee_ty));
            }
        }
    }
    let gaps = missing_gaps(scrutinee_ty, &seen_cases, &seen_bools, wildcard_seen);
    if !gaps.names.is_empty() {
        return Err(non_exhaustive_match(kw_loc, scrutinee_ty, &gaps));
    }
    Ok(planned)
}

/// Human-readable description of a pattern for E1122 messages.
fn pattern_description(kind: &PatternKind) -> String {
    match kind {
        PatternKind::Bool(true) => "`true`".to_string(),
        PatternKind::Bool(false) => "`false`".to_string(),
        PatternKind::Int(value) => format!("integer `{value}`"),
        PatternKind::Wildcard => "wildcard `_`".to_string(),
        PatternKind::Case {
            qualifier, case, ..
        } => match qualifier {
            Some(q) => format!("case pattern `{q}::{case}`"),
            None => format!("case pattern `{case}`"),
        },
    }
}

/// Sample binding name for a missing payload pattern in the E1124 help.
fn pattern_sample_name(ty: HType) -> &'static str {
    match ty {
        HType::Int => "n",
        HType::Bool => "flag",
        _ => "value",
    }
}

/// Whether a pattern's optional qualifier names `variant`, shared by the
/// ordinary match planner and generic template precheck so both resolve arm
/// bindings against the same case rules.
pub(crate) fn case_qualifier_matches(
    variant: &'static crate::hir::VariantType,
    qualifier: Option<&str>,
) -> bool {
    match qualifier {
        Some(name) if variant.builtin_name.is_some() => name == variant.qualifier(),
        Some(name) => name == variant.name,
        None => variant.builtin,
    }
}

/// Validates one case pattern against variant `variant` and returns its
/// selector and optional binding (pushing coverage in the caller).
fn plan_variant_pattern(
    variant: &'static crate::hir::VariantType,
    scrutinee_ty: HType,
    p: &ast::Pattern,
    seen_cases: &[u32],
) -> Result<PlannedPattern, Diagnostic> {
    let PatternKind::Case {
        qualifier,
        case,
        case_loc,
        binding,
        parenthesised,
        close_loc,
        ..
    } = &p.kind
    else {
        return Err(pattern_type_mismatch(
            &p.location,
            scrutinee_ty,
            &pattern_description(&p.kind),
        ));
    };
    let matches_qualifier = case_qualifier_matches(variant, qualifier.as_deref());
    if !matches_qualifier {
        return Err(pattern_type_mismatch(
            &p.location,
            scrutinee_ty,
            &pattern_description(&p.kind),
        ));
    }
    let Some(case_decl) = variant.case(case) else {
        return Err(unknown_case(case_loc, variant.name, case, true));
    };
    check_pattern_binding_shape(
        p.location,
        close_loc,
        *parenthesised,
        binding,
        variant,
        case_decl,
    )?;
    if seen_cases.contains(&case_decl.tag) {
        return Err(redundant_arm(&p.location, &format!("case `{case}`")));
    }
    let binding_info = binding
        .as_ref()
        .and_then(|(bname, bloc)| case_decl.payload.map(|ty| (bname.clone(), ty, *bloc)));
    Ok((hir::MatchSelector::Tag(case_decl.tag), binding_info))
}

/// Checks payload binding presence, surplus parentheses and `_` names of a
/// case pattern (E1127).
fn check_pattern_binding_shape(
    pattern_loc: Location,
    close_loc: &Option<Location>,
    parenthesised: bool,
    binding: &Option<(String, Location)>,
    variant: &'static crate::hir::VariantType,
    case_decl: &'static crate::hir::VariantCase,
) -> Result<(), Diagnostic> {
    if let Some((bname, bloc)) = binding
        && bname == "_"
    {
        return Err(pattern_payload_shape(
            bloc,
            variant.qualifier(),
            case_decl,
            "underscore",
        ));
    }
    match (case_decl.payload, binding, parenthesised) {
        (None, None, true) => {
            let at = close_loc.unwrap_or(pattern_loc);
            Err(pattern_payload_shape(
                &at,
                variant.qualifier(),
                case_decl,
                "surplus",
            ))
        }
        (None, Some((_, bloc)), _) => Err(pattern_payload_shape(
            bloc,
            variant.name,
            case_decl,
            "surplus",
        )),
        (Some(_), None, _) => {
            let at = close_loc.unwrap_or(pattern_loc);
            Err(pattern_payload_shape(
                &at,
                variant.qualifier(),
                case_decl,
                "missing",
            ))
        }
        _ => Ok(()),
    }
}

/// Returns the missing case / `Bool` names and a sample pattern for the
/// first missing item for an E1124 diagnostic.
fn missing_gaps(
    scrutinee_ty: HType,
    seen_cases: &[u32],
    seen_bools: &[bool],
    wildcard_seen: bool,
) -> MatchGaps {
    let mut names: Vec<String> = Vec::new();
    let mut sample = String::new();
    match scrutinee_ty {
        HType::Variant(variant) => {
            let qualifier = variant.qualifier();
            for case in variant.cases {
                if !seen_cases.contains(&case.tag) {
                    let pattern = match case.payload {
                        Some(inner) => {
                            format!("{qualifier}::{}({})", case.name, pattern_sample_name(inner))
                        }
                        None => format!("{qualifier}::{}", case.name),
                    };
                    if names.is_empty() {
                        sample = pattern;
                    }
                    names.push(case.name.to_string());
                }
            }
        }
        HType::Bool => {
            for (value, label) in [(false, "false"), (true, "true")] {
                if !seen_bools.contains(&value) {
                    if names.is_empty() {
                        sample = label.to_string();
                    }
                    names.push(label.to_string());
                }
            }
        }
        HType::Int if !wildcard_seen => {
            sample = "_".to_string();
            names.push("_".to_string());
        }
        HType::Unit | HType::Int | HType::Record(_) => {}
    }
    MatchGaps { names, sample }
}

/// Shared `Result::Ok`/`Result::Err` constructor header resolution, used
/// verbatim by `Checker::check_result_case` and template precheck
/// (`check_result_case_header_bound` in `generic/results.rs`):
/// 1. an unknown case name reports `E1019` (`unknown_case`) at `case_loc`;
/// 2. the enclosing context must be `Context::Return` or `Context::Tail` of a
///    concrete `Result<T, E>` variant, otherwise `E1135`
///    (`result_constructor_unresolved`) at `location` (the expression site).
///
/// Returns `(variant, case, payload_type)` so callers can run payload shape
/// checks and HIR construction with their own site positions.
pub(in crate::sema::check) fn resolve_result_case_header(
    case_name: &str,
    context: Context,
    location: &Location,
    case_loc: &Location,
) -> Result<
    (
        &'static crate::hir::VariantType,
        &'static crate::hir::VariantCase,
        Option<HType>,
    ),
    Diagnostic,
> {
    let case_name = match case_name {
        "Ok" => "Ok",
        "Err" => "Err",
        other => return Err(unknown_case(case_loc, "Result", other, true)),
    };
    // `Result::Ok` and `Result::Err` take both type arguments from the
    // declared `Result` return or tail of the enclosing function or branch
    // (`Context::Return` or `Context::Tail`); `Context::Expected` only reaches
    // a constructor through forwarding when represented as `Context::Tail`.
    let variant = match context {
        Context::Return(HType::Variant(v)) | Context::Tail(HType::Variant(v)) if v.is_result() => v,
        _ => return Err(result_constructor_unresolved(location, case_name)),
    };
    let case = variant
        .case(case_name)
        .expect("Result layout always has Ok and Err");
    let payload_ty = case.payload;
    Ok((variant, case, payload_ty))
}

/// The default `Result` consumption mode for an ordinary `Context` entry.
pub(in crate::sema::check) fn result_mode_for_context(context: Context) -> ResultUse {
    match context {
        Context::Return(ty) | Context::Tail(ty) => {
            if is_result_type(ty) {
                ResultUse::Forward
            } else {
                ResultUse::Discard
            }
        }
        Context::Discarded => ResultUse::Discard,
        Context::ConsumeResult | Context::PropagateResult => ResultUse::Consume,
        Context::SymbolicParam(rmode) => rmode,
        _ => ResultUse::Store,
    }
}

/// Tail context for a branch tail whose expected type came from `context_origin`.
/// A return or function tail (`Context::Return` / `Context::Tail`) forwards its
/// `Result` expectation so `Result::Ok`/`Result::Err` infer from the declared
/// return type; an explicit non-tail expected type uses `Context::Expected`.
pub(in crate::sema::check) fn forwarding_tail_context(
    context_origin: Context,
    expected: HType,
) -> Context {
    match context_origin {
        Context::Return(_) | Context::Tail(_) => Context::Tail(expected),
        Context::SymbolicParam(rmode) => Context::SymbolicParam(rmode),
        _ => Context::Expected(expected),
    }
}

/// Tail inference plan for a branch or value-block tail: the forwarding or
/// untyped-forwarding context for the tail, the expected join type (`None` to
/// infer from the tail), and whether a `Store`-mode untyped tail strips inner
/// repair actions (its type is not fixed by the position, so inner repairs
/// would name the wrong target type). Shared by `Checker::infer_block`,
/// `Checker::match_arm_body`, `Checker::if_branch` and precheck `PosSpec`.
pub(in crate::sema::check) struct BranchTailPlan {
    pub(in crate::sema::check) ctx: Context,
    pub(in crate::sema::check) expected: Option<HType>,
    pub(in crate::sema::check) strip_repairs: bool,
}

pub(in crate::sema::check) fn branch_tail_plan(
    context_origin: Context,
    expected: Option<HType>,
    rmode: ResultUse,
) -> BranchTailPlan {
    let (ctx, strip_repairs) = match expected {
        Some(exp) => (forwarding_tail_context(context_origin, exp), false),
        None => (untyped_forward_context(rmode), rmode == ResultUse::Store),
    };
    BranchTailPlan {
        ctx,
        expected,
        strip_repairs,
    }
}

/// Context for a branch tail whose type is inferred from the tail itself.
/// A `Discard` result mode only says the tail's value is consumed and
/// dropped at the enclosing `discard`/non-`Result` boundary; it does not
/// make the tail an implicitly discarded statement position, so nested
/// blocks/`if`/`match` keep the ordinary `Value` context instead of
/// `Context::Discarded` (which is statement-like and would report `E1112`).
pub(in crate::sema::check) fn untyped_forward_context(rmode: ResultUse) -> Context {
    match rmode {
        ResultUse::Forward | ResultUse::Consume => Context::ConsumeResult,
        ResultUse::Discard | ResultUse::Store => Context::Value,
    }
}

/// Whether `context` treats a block, `if` or `match` expression as a
/// statement (discarding its value and checking arm/tail values as discarded
/// expressions rather than joining a value type): discarded positions and
/// unit-expected / unit-tail positions. Shared verbatim by `Checker::infer_block`,
/// `Checker::infer_if`, `Checker::check_match` and template precheck
/// (`PosSpec::statement_like` in `generic/branch.rs`).
pub(in crate::sema::check) fn is_statement_like_context(context: Context) -> bool {
    matches!(
        context,
        Context::Discarded | Context::Expected(HType::Unit) | Context::Tail(HType::Unit)
    )
}
