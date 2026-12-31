//! Operand and position contexts for the semantic checker.
//!
//! The helpers here build the [`Context`] that a surrounding position
//! places on an operand, a call result or a condition, and turn an outer
//! need into the help step that satisfies it.

use super::*;

/// The type a surrounding position requires, when it requires a value type,
/// with the kind of position for the help of an undefined name inside an
/// operator operand.
pub(super) fn outer_value_need(context: Context) -> Option<(HType, NeedKind)> {
    match context {
        Context::Condition => Some((HType::Bool, NeedKind::Condition)),
        // A unit-returning function has no valid return operand, so the
        // outer need is `()`: an operator's result can never satisfy it.
        Context::Return(ty) => Some((ty, NeedKind::Return)),
        // A unit function tail (`main` or a function with no return type)
        // keeps its requirement through an operator: declaring the name alone
        // leaves `missing + 1` as a value where the block must produce `()`,
        // so the operand help must also say to print the result in a
        // statement.
        Context::Tail(ty) => Some((ty, NeedKind::Tail)),
        Context::Expected(ty) | Context::ExpectedInit(ty) => Some((ty, NeedKind::Expected)),
        // An operand position of an enclosing operator requires the
        // operator's operand type, so an inner operator whose result is
        // another type can carry that requirement down.
        Context::Operand(ty) if ty != HType::Unit => Some((ty, NeedKind::Operand)),
        // An operator inside an already-cut operand keeps the outermost
        // mismatch's need, so a second operator level cannot drop it.
        Context::OperandCut { needed, kind, .. } => Some((needed, kind)),
        _ => None,
    }
}

/// The edit a plain surrounding position still needs when the enclosing
/// call's own result type cannot satisfy it.
pub(super) fn enclosing_position_step(context: Context, result: HType) -> Option<String> {
    match context {
        Context::Condition if result == HType::Unit => Some(
            "call the function as a statement first, then write a `Bool` condition such as `0 < 1`"
                .to_string(),
        ),
        Context::Condition if result != HType::Bool => {
            Some("compare its result because a condition needs a `Bool`".to_string())
        }
        Context::Expected(needed) | Context::ExpectedInit(needed) => {
            Some(call_result_step(context, needed, result)).filter(|step| !step.is_empty())
        }
        Context::Tail(needed) | Context::Return(needed) => {
            Some(call_result_step(context, needed, result)).filter(|step| !step.is_empty())
        }
        // An unannotated `let` initializer keeps its binding, so moving a unit
        // call to a statement leaves a value to initialize it with.
        Context::Init if result == HType::Unit => Some(
            "call it as a statement first, then initialize the variable with a value such as `0`, because the call returns no value"
                .to_string(),
        ),
        // A `print` argument cannot be unit, so a moved call leaves a value to
        // supply in its place.
        Context::Value if result == HType::Unit => Some(
            "call it as a separate statement first, then supply a value here, because the call returns no value"
                .to_string(),
        ),
        _ => None,
    }
}

/// How the surrounding position is satisfied after a call whose result has
/// type `result` is repaired, when the position needs `needed`.
fn call_result_step(context: Context, needed: HType, result: HType) -> String {
    if needed == HType::Unit {
        // A unit call already satisfies a unit tail or statement, so only a
        // return operand still needs an edit: the operand goes and the
        // statement stays.
        if result == HType::Unit {
            return if matches!(context, Context::Return(_)) {
                "call it as a statement first, then write `return;` without a value, because the call returns no value"
                    .to_string()
            } else {
                String::new()
            };
        }
        if matches!(context, Context::Return(_)) {
            "print the result in a statement and write `return;` without a value".to_string()
        } else {
            "print the result in a statement, because the block's value must be `()`".to_string()
        }
    } else if result == HType::Unit {
        format!(
            "call it as a statement first, then supply {} here, because the call returns no value",
            operand_article(needed)
        )
    } else if needed == result {
        // The call's own result already has the type the position needs, so
        // repairing the call's inner error is the whole edit: nothing about
        // the call's return type or position needs to change.
        String::new()
    } else if needed == HType::Bool && result == HType::Int {
        "compare its result because the position needs a `Bool`".to_string()
    } else {
        format!(
            "use {} instead of the call, because the call returns a value of type `{}`",
            operand_article(needed),
            result.name()
        )
    }
}

/// A help clause and whether it already names replacing the other operand
/// or both operands of the enclosing comparison.
pub(super) struct HelpClause {
    pub(super) text: String,
    pub(super) names_sibling: bool,
}

impl HelpClause {
    fn sibling(text: String) -> Self {
        Self {
            text,
            names_sibling: true,
        }
    }

    fn plain(text: String) -> Self {
        Self {
            text,
            names_sibling: false,
        }
    }
}

/// One `Context::OperandCut`'s fields, grouped so the cut-step helpers stay
/// under the argument-count lint limit.
struct CutInfo<'a> {
    peer: Option<HType>,
    peer_wrapped: bool,
    own_type: HType,
    result: HType,
    outer_result: HType,
    needed: HType,
    kind: NeedKind,
    source: &'a str,
    produces: &'a str,
}

/// The enclosing step for an expression cut by an operator whose own
/// result cannot satisfy the surrounding position: the repaired operand or
/// sibling fix and the outer position step.
fn enclosing_operand_cut_step(context: Context, result: HType) -> Option<HelpClause> {
    let Context::OperandCut {
        wanted,
        peer,
        peer_wrapped,
        result: outer_result,
        own,
        needed,
        kind,
        source,
        produces,
    } = context
    else {
        return None;
    };
    // The comparison's repaired side takes the inner expression's own
    // type; the enclosing result still decides the position step.
    let info = CutInfo {
        peer,
        peer_wrapped,
        own_type: own,
        result,
        outer_result,
        needed,
        kind,
        source,
        produces,
    };
    if let Some(ty) = wanted
        && result != ty
    {
        return Some(cut_wanted_step(&info, ty));
    }
    // The comparison itself has no operand requirement, so a
    // repaired side needs the same sibling and destination steps
    // the comparison's own operand context names.
    if wanted.is_none() {
        return cut_same_type_step(&info);
    }
    cut_sibling_step(&info)
}

/// The cut step when the operator still needs its operand of type `ty`: that
/// operand edit, a unit sibling's replacement, and the enclosing position's
/// own step when the position still rejects the outer result.
fn cut_wanted_step(info: &CutInfo<'_>, ty: HType) -> HelpClause {
    // The operator still needs its operand of type `ty`, then the enclosing
    // position may need its own edit. That edit is empty when the position
    // already accepts `outer_result`, and a unit sibling still needs its
    // replacement then (REQ-072).
    let repaired = cut_repaired(info.own_type, info.result, info.outer_result);
    let mut clauses: Vec<String> = vec![format!(
        "the operator needs an operand of type `{}`, so use {} instead",
        ty.name(),
        operand_article(ty)
    )];
    let mut names_sibling = false;
    if info.peer == Some(HType::Unit) && repaired != HType::Unit {
        let unwrap = if info.peer_wrapped {
            "remove the parentheses around the `()` operand, "
        } else {
            ""
        };
        clauses.push(format!(
            "{unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
            operand_article(repaired)
        ));
        names_sibling = true;
    }
    if info.needed != info.outer_result {
        let step = outer_need_step(
            info.kind,
            info.needed,
            info.outer_result,
            info.source,
            info.produces,
        );
        if !step.clause().is_empty() {
            clauses.push(step.clause().to_string());
        }
    }
    HelpClause {
        text: clauses.join(", then "),
        names_sibling,
    }
}

/// The cut step for a comparison whose sibling operand determines the
/// repaired side's type: a unit or wrong-type sibling is replaced, and the
/// enclosing position's step follows when it is still needed.
fn cut_sibling_step(info: &CutInfo<'_>) -> Option<HelpClause> {
    // The sibling must match the type of the expression being repaired when
    // that type is a value type; the comparison's own `Bool` result is only
    // the fallback.
    let repaired = cut_repaired(info.own_type, info.result, info.outer_result);
    let mut clauses: Vec<String> = Vec::new();
    let mut names_sibling = false;
    match info.peer {
        Some(HType::Unit) => {
            let unwrap = if info.peer_wrapped {
                "remove the parentheses around the `()` operand, "
            } else {
                ""
            };
            if info.outer_result == HType::Unit {
                clauses.push(format!(
                    "{unwrap}call the `()` operand as a statement too, because unit cannot be an operand of `==` or `!=`"
                ));
            } else {
                clauses.push(format!(
                    "{unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    operand_article(repaired)
                ));
                names_sibling = true;
            }
        }
        Some(ty) if ty != HType::Unit && repaired != ty => {
            clauses.push(format!(
                "change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                ty.name(),
                operand_article(repaired)
            ));
            names_sibling = true;
        }
        _ => {}
    }
    if info.needed != info.outer_result {
        let step = outer_need_step(
            info.kind,
            info.needed,
            info.outer_result,
            info.source,
            info.produces,
        );
        clauses.push(step.clause().to_string());
    }
    if clauses.is_empty() {
        None
    } else {
        Some(HelpClause {
            text: clauses.join(", then "),
            names_sibling,
        })
    }
}

/// The cut step for a comparison with no operand requirement of its own:
/// the comparison's sibling step plus the enclosing position's step.
fn cut_same_type_step(info: &CutInfo<'_>) -> Option<HelpClause> {
    // The sibling may already match the repaired side, in which case the
    // comparison's own step is `None`; the enclosing position can still
    // reject the comparison's `Bool` result, so its step is kept then
    // (REQ-072).
    let inner = enclosing_operand_step(
        Context::OperandSame(info.peer, info.peer_wrapped),
        info.result,
    );
    let step = outer_need_step(
        info.kind,
        info.needed,
        info.outer_result,
        info.source,
        info.produces,
    );
    let step = step.clause();
    match inner {
        Some(inner) => {
            let names_sibling = inner.names_sibling;
            let inner = inner.text.trim_end_matches('.');
            let joined = join_help(inner, HelpJoin::Comma, step);
            Some(HelpClause {
                text: joined.trim_end_matches('.').to_string(),
                names_sibling,
            })
        }
        None if !step.is_empty() => Some(HelpClause::plain(step.to_string())),
        None => None,
    }
}

/// The repaired side's type: the inner expression's own type, else the
/// operator's result, else the enclosing position's `outer_result`.
fn cut_repaired(own_type: HType, result: HType, outer_result: HType) -> HType {
    if own_type != HType::Unit {
        own_type
    } else if result != HType::Unit {
        result
    } else {
        outer_result
    }
}

/// The edit an enclosing position still needs after an expression whose
/// result type is `result` is repaired: an equality sibling that is unit or
/// has another type is named with its replacement, and an outer position
/// step is appended when the enclosing operator's result still cannot
/// satisfy it.
pub(super) fn enclosing_operand_step(context: Context, result: HType) -> Option<HelpClause> {
    match context {
        Context::OperandSame(Some(HType::Unit), claimed) => {
            let text = if result == HType::Unit {
                "call both operands as statements first and compare two values of the same type, because neither `()` operand can be compared".to_string()
            } else {
                let unwrap = if claimed {
                    "remove the parentheses around the `()` operand, "
                } else {
                    ""
                };
                format!(
                    "{unwrap}call the `()` operand as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    operand_article(result)
                )
            };
            Some(HelpClause::sibling(text))
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit && result != ty => {
            if result == HType::Unit {
                Some(HelpClause::sibling(format!(
                    "call the function as a statement and replace it with {} so both operands of `==` or `!=` have the same type",
                    operand_article(ty)
                )))
            } else {
                Some(HelpClause::sibling(format!(
                    "change the `{}` operand to {} so both operands of `==` or `!=` have the same type",
                    ty.name(),
                    operand_article(result)
                )))
            }
        }
        Context::OperandSame(None, _) if result == HType::Unit => Some(HelpClause::plain(
            "call the function as a statement and compare two values of the same type, because unit cannot be an operand of `==` or `!=`"
                .to_string(),
        )),
        Context::Operand(wanted) if result != wanted => {
            if result == HType::Unit {
                Some(HelpClause::plain(format!(
                    "call the function as a statement and replace it with {}, because the operator needs that operand type",
                    operand_article(wanted)
                )))
            } else if wanted == HType::Bool && result == HType::Int {
                Some(HelpClause::plain(
                    "compare the call's result, as in `n(...) == 0`, so the operand is a `Bool`"
                        .to_string(),
                ))
            } else if wanted == HType::Int && result == HType::Bool {
                Some(HelpClause::plain(
                    "replace the call with an `Int` expression because the operator needs an `Int` operand"
                        .to_string(),
                ))
            } else {
                None
            }
        }
        Context::OperandCut { .. } => enclosing_operand_cut_step(context, result),
        _ => None,
    }
}

/// The operand context for a unary operator: when the operator sits inside an
/// operand whose position already rejects an outer result, the outer
/// mismatch is kept so the help names the operator the position actually
/// rejects; otherwise a conflict between the operator's own result and the
/// surrounding position is recorded, and a compatible case keeps the plain
/// operand type.
pub(super) fn unary_operand_context(
    outer: Context,
    op: UnOp,
    wanted: HType,
    result: HType,
) -> Context {
    if let Context::OperandCut {
        peer,
        peer_wrapped,
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            peer,
            peer_wrapped,
            wanted: Some(wanted),
            result: outer_result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        let (source, produces) = unary_source(op);
        return Context::OperandCut {
            peer: None,
            peer_wrapped: false,
            wanted: Some(wanted),
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    // A unary operator inside a comparison with a known non-unit peer must
    // still produce that peer's type, so its operand keeps the peer
    // requirement.
    if let Context::OperandSame(Some(ty), peer_wrapped) = outer
        && (ty == HType::Unit || result != ty)
        && result != HType::Unit
    {
        let (source, produces) = unary_source(op);
        // The peer field carries the comparison's requirement; when the peer
        // is a concrete type the unary cannot produce, the help changes that
        // peer rather than asking the unary to change its result type, so the
        // outer step is empty.
        let needed = result;
        let kind = NeedKind::Operand;
        return Context::OperandCut {
            wanted: Some(wanted),
            peer: Some(ty),
            peer_wrapped,
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    Context::Operand(wanted)
}

/// The noun phrase and clause for what a unary operator produces.
fn unary_source(op: UnOp) -> (&'static str, &'static str) {
    match op {
        UnOp::Neg => ("the arithmetic expression", "`-` produces an `Int`"),
        UnOp::Not => ("the `!` expression", "`!` produces a `Bool`"),
    }
}

/// The noun phrase and clause for what a binary operator produces.
pub(super) fn binary_source(op: BinOp) -> (&'static str, &'static str) {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            ("the comparison", "a comparison produces a `Bool`")
        }
        BinOp::And => ("the `&&` expression", "`&&` produces a `Bool`"),
        BinOp::Or => ("the `||` expression", "`||` produces a `Bool`"),
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
            ("the arithmetic expression", "arithmetic produces an `Int`")
        }
    }
}

/// The operand context for an operator whose operands must have `wanted`
/// and whose own result is `result`: when the surrounding position needs a
/// different type, the operand carries that fact so an undefined name is
/// not told to declare a type that would still fail at the position.
pub(super) fn operand_context(outer: Context, op: BinOp, wanted: HType, result: HType) -> Context {
    // Keep an outer mismatch already recorded by an enclosing operator; this
    // operator only adds its direct operand requirement.
    if let Context::OperandCut {
        peer,
        peer_wrapped,
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            peer,
            peer_wrapped,
            wanted: Some(wanted),
            result: outer_result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        let (source, produces) = binary_source(op);
        return Context::OperandCut {
            peer: None,
            peer_wrapped: false,
            wanted: Some(wanted),
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    // An operator inside a comparison with a known non-unit peer must still
    // produce that peer's type, so its operands keep the peer requirement.
    if let Context::OperandSame(Some(ty), peer_wrapped) = outer
        && (ty == HType::Unit || result != ty)
        && result != HType::Unit
    {
        let (source, produces) = binary_source(op);
        let (needed, kind) = if ty == HType::Unit {
            (result, NeedKind::Operand)
        } else {
            (ty, NeedKind::Operand)
        };
        return Context::OperandCut {
            wanted: Some(wanted),
            peer: Some(ty),
            peer_wrapped,
            result,
            own: result,
            needed,
            kind,
            source,
            produces,
        };
    }
    Context::Operand(wanted)
}

pub(super) fn comparison_operand_context(
    outer: Context,
    other: Option<HType>,
    other_wrapped: bool,
) -> Context {
    // Keep an outer mismatch already recorded by an enclosing operator; the
    // comparison operands only know that both sides must share one type.
    if let Context::OperandCut {
        result: outer_result,
        needed,
        kind,
        source,
        produces,
        ..
    } = outer
    {
        return Context::OperandCut {
            wanted: None,
            peer: other,
            peer_wrapped: other_wrapped,
            result: outer_result,
            own: HType::Bool,
            needed,
            kind,
            source,
            produces,
        };
    }
    let result = HType::Bool;
    if let Some((needed, kind)) = outer_value_need(outer)
        && needed != result
    {
        return Context::OperandCut {
            wanted: None,
            peer: other,
            peer_wrapped: other_wrapped,
            result,
            own: HType::Bool,
            needed,
            kind,
            source: "the comparison",
            produces: "a comparison produces a `Bool`",
        };
    }
    Context::OperandSame(other, other_wrapped)
}

/// The type a surrounding position requires, when it requires a value type.
/// A unit position, a value position, and the unknown side of a comparison
/// require no particular type.
pub(super) fn required_type(context: Context) -> Option<HType> {
    match context {
        Context::Condition => Some(HType::Bool),
        Context::Return(ty) if ty != HType::Unit => Some(ty),
        Context::Expected(ty)
        | Context::ExpectedInit(ty)
        | Context::Tail(ty)
        | Context::Operand(ty)
            if ty != HType::Unit =>
        {
            Some(ty)
        }
        Context::OperandSame(Some(ty), _) if ty != HType::Unit => Some(ty),
        Context::OperandCut { needed, .. } => Some(needed),
        Context::PropagateResult => None,
        Context::ConsumeResult => None,
        _ => None,
    }
}

/// The type a diverging value expression takes when no branch produces a
/// value: the type the surrounding position requires when it fixes one,
/// otherwise `Int` (or `Bool` in a condition). Shared by `Checker` and
/// template branch precheck so diverging operands report the same outer
/// diagnostics in non-bridged positions.
pub(super) fn fallback_value_type(context: Context) -> HType {
    match context {
        Context::Return(ty) => ty,
        _ => match required_type(context) {
            Some(ty) => ty,
            None if context == Context::Condition => HType::Bool,
            None => HType::Int,
        },
    }
}

/// Appends the enclosing position's edit to a diagnostic raised inside a call
/// whose result type is `result`. Shared by `Checker::with_enclosing_step` and
/// template call precheck so inner argument errors receive identical outer
/// repair steps whenever both the parameter and return types are concrete.
pub(super) fn with_enclosing_step(
    context: Context,
    mut diagnostic: Diagnostic,
    result: HType,
) -> Diagnostic {
    let inner_argument = matches!(
        diagnostic.code,
        codes::E1001
            | codes::E1002
            | codes::E1007
            | codes::E1008
            | codes::E1103
            | codes::E1104
            | codes::E1105
            | codes::E1109
            | codes::E1111
    );
    let mut names_sibling = false;
    let clause = match enclosing_operand_step(context, result) {
        Some(clause) => {
            names_sibling = clause.names_sibling;
            Some(clause.text)
        }
        None => enclosing_position_step(context, result),
    };
    let unit_position = matches!(
        context,
        Context::Tail(HType::Unit) | Context::Expected(HType::Unit)
    );
    let clause = match clause {
        Some(clause) => Some(clause),
        None if inner_argument
            && matches!(result, HType::Unit)
            && !unit_position
            && !matches!(context, Context::Return(HType::Unit)) =>
        {
            enclosing_position_step(context, HType::Bool)
        }
        None => None,
    };
    if let Some(clause) = clause {
        diagnostic = diagnostic.append_help(&clause);
    }
    if names_sibling {
        diagnostic.sibling_operand = true;
    }
    diagnostic
}

/// Wraps an argument-position error for `check_call` (both the ordinary
/// checker and template precheck on concrete non-`T` positions). `param_ty`
/// is `None` only when the parameter type involves a type parameter, in which
/// case no concrete `Int`/`0` sample may be fabricated.
pub(super) fn call_argument_error(
    mut diagnostic: Diagnostic,
    call_name: &str,
    param_ty: Option<HType>,
    context: Context,
    callee_return: HType,
) -> Diagnostic {
    if diagnostic.code == codes::E1008
        && diagnostic.unit_function
        && let Some(param_type) = param_ty
    {
        diagnostic = diagnostic.append_then_help(&format!(
            "pass a value of type `{}` such as `{}` to `{call_name}`",
            param_type.name(),
            sample_value(param_type)
        ));
    }
    with_enclosing_step(context, diagnostic, callee_return)
}

/// Appends the replacement for a sibling operand whose type the enclosing
/// non-equality operator rejects. Shared verbatim by `Checker::check_binary`
/// and template binary precheck (`name_wrong_sibling` on `Checker` delegates
/// here).
pub(super) fn name_wrong_sibling(
    diagnostic: &mut Diagnostic,
    wanted: HType,
    sibling: Option<HType>,
) {
    let Some(sibling) = sibling else {
        return;
    };
    if sibling == wanted || sibling == HType::Unit {
        return;
    }
    if diagnostic.sibling_operand {
        return;
    }
    let replacement = match wanted {
        HType::Int => "an `Int` expression",
        HType::Bool => "a `Bool` expression such as `0 < 1`",
        HType::Unit | HType::Record(_) | HType::Variant(_) => return,
    };
    diagnostic.push_help(&format!(
        "replace the other operand of the enclosing operator with {replacement}"
    ));
    diagnostic.sibling_operand = true;
}
