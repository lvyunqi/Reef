use std::collections::{HashMap, HashSet};

use crate::ast::{self, BinOp, ExprKind, PatternKind, Stmt, Type, UnOp};
use crate::diag::{Diagnostic, HelpJoin, Location, codes, join_help};
use crate::edition::Edition;
use crate::hir::{self, HType};

mod main_signature;
use main_signature::{
    assignment_target_type, bad_main_signature, binding_type_hint, syntactic_type, type_hint,
};

pub(in crate::sema::check) mod binding_use;
use binding_use::{NameUses, UseLookup, name_use_in};

pub(in crate::sema::check) mod scope;
use scope::VisibleScope;

mod operand_context;
mod operator_diagnostic;
use operand_context::{
    binary_source, comparison_operand_context, operand_context, outer_value_need, required_type,
    unary_operand_context,
};
use operator_diagnostic::{BinaryOperands, bad_binary_operands, bad_unary_operand, lower_first};
mod diagnostic;
use diagnostic::{
    assign_to_immutable, assign_to_parameter_with_local, bare_return_in_value_function,
    block_unit_value, branch_type_mismatch, branch_unit_value, discarded_print_value,
    discarded_unit_value, discarded_value_with_return_hint, is_parenthesised,
    loop_control_outside_loop, missing_if_value, missing_value_at_name, non_bool_condition,
    operand_article, print_argument_type, print_where_value, print_where_value_in,
    string_outside_print, type_article, type_mismatch, type_mismatch_in_main_return,
    unit_where_value_for_init, unit_where_value_parenthesised,
};

mod name_diagnostic;
use name_diagnostic::{
    WrongArgumentCall, function_as_assignment_target, function_return_type,
    function_used_as_symbolic_return, function_used_as_value, undefined_assignment_target,
    undefined_variable, unknown_callee, variable_called_as_function,
    variable_called_as_function_symbolic, wrong_argument_count,
};

mod checker;
#[cfg(test)]
pub(crate) use checker::plain_bridge::{
    plain_bridge_constructions, reset_plain_bridge_constructions, reset_synced_binding_insertions,
    synced_binding_insertions,
};
#[cfg(test)]
pub(in crate::sema) use checker::stmts::fresh_local_name_for;
#[cfg(test)]
pub(crate) use checker::{reset_scope_visits, scope_visits};
mod flow;
use flow::{BodySummary, block_completes, body_summary, collect_names, expr_completes};

mod declaration_diagnostic;
use declaration_diagnostic::{
    duplicate_binding, duplicate_function, duplicate_param, missing_main, redeclare_print,
    shadowed_parameter, too_many_parameters,
};

mod generic;
pub use generic::MAX_GENERIC_INSTANCES;
#[cfg(test)]
#[cfg(test)]
pub(crate) use generic::{
    generic_expr_visits, probe_frame_interner_len, reset_generic_expr_visits,
    reset_type_state_key_work, reset_type_state_visits, type_state_key_frame_work,
    type_state_key_work, type_state_visits,
};
mod record;
pub use record::{MAX_INLINE_BYTES, MAX_RECORD_FIELDS, MAX_VARIANT_CASES};
use record::{RecordTable, build_records};

mod sum_diagnostic;
use sum_diagnostic::*;

mod result_diagnostic;
use result_diagnostic::*;

mod record_diagnostic;
use record_diagnostic::{
    duplicate_declaration, duplicate_field, duplicate_initializer, field_access_non_record,
    field_order, layout_too_large, missing_fields, named_function, positional_record,
    record_as_value, recursive_layout, too_many_fields, unknown_field, unknown_type,
};

pub use crate::ast::MAX_FUNCTION_PARAMETERS;

/// Checks a parsed program and lowers it to the typed intermediate form.
pub fn check(program: &ast::Program) -> Result<hir::Program, Diagnostic> {
    check_with_edition(program, Edition::M1)
}

/// Checks a parsed program under one explicit language edition.
///
/// The M1 edition is [`check`]. The M2 edition also rejects a `let` whose
/// name is already bound in the same block or shadows a parameter, a non-unit
/// value discarded implicitly by an expression statement or a discarded block
/// tail, checks `if` and blocks used as values (a missing `else`,
/// mismatched branch types, a value block that produces no value), and
/// accepts the explicit `discard expr;` statement for a non-unit value (a
/// unit expression there is `E1105`), and keeps parentheses grouping only (a
/// parenthesised string literal is still a direct `print` argument), and
/// checks M2 records (RFC 0006 REQ-001, REQ-006, REQ-007): nominal record
/// declarations and layouts, named construction in declaration order,
/// read-only field projections, value copying of scalar records, and
/// rejection of operators, equality and `print` on record values. Every
/// other rule is shared.
pub fn check_with_edition(
    program: &ast::Program,
    edition: Edition,
) -> Result<hir::Program, Diagnostic> {
    if edition == Edition::M2 && program.functions.iter().any(|f| f.type_param.is_some()) {
        let (expanded, deferred) = generic::expand_and_precheck(program, edition)?;
        let templates = collect_template_symbols(program, &expanded, edition);
        return check_expanded(&expanded, edition, &templates, &deferred);
    }
    check_expanded(program, edition, no_template_symbols(), &[])
}

/// Captures source-level generic template signatures so ordinary body checks
/// after monomorphization can still report `E1008`/`E1120` (instead of
/// `E1001`/`E1002` on a vanished template name) in the right source position
/// and with the real expression context.
fn collect_template_symbols(
    source: &ast::Program,
    expanded: &ast::Program,
    edition: Edition,
) -> HashMap<String, TemplateSymbol> {
    let mut expanded_names: HashMap<String, usize> = HashMap::new();
    for (index, function) in expanded.functions.iter().enumerate() {
        expanded_names.insert(function.name.clone(), index);
    }
    let Ok(records) = build_records(expanded, &expanded_names, edition) else {
        return HashMap::new();
    };
    let mut symbols = HashMap::new();
    for function in &source.functions {
        if function.type_param.is_none() {
            continue;
        }
        let (returns_symbolic, param_samples) =
            generic::describe_template_for_checker(function, &records);
        let return_type = match function.return_type {
            None => Some(HType::Unit),
            Some(_) if returns_symbolic => None,
            Some(rt) => match resolve_type_pos(rt, &records, &expanded_names, edition, true) {
                Ok(ht) => Some(ht),
                Err(_) => continue,
            },
        };
        symbols.insert(
            function.name.clone(),
            TemplateSymbol {
                returns_symbolic,
                return_type,
                param_samples,
            },
        );
    }
    symbols
}

fn check_expanded(
    program: &ast::Program,
    edition: Edition,
    templates: &HashMap<String, TemplateSymbol>,
    deferred: &[generic::DeferredGenericCall],
) -> Result<hir::Program, Diagnostic> {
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

    // Record declarations are checked next: their names share one namespace
    // with the functions, and their fields and layout must be finite before
    // any signature or body names them.
    let records = build_records(program, &names, edition)?;

    let Some(&main_index) = names.get("main") else {
        return Err(missing_main());
    };
    let main_function = &program.functions[main_index];
    if !main_function.params.is_empty() || main_function.return_type.is_some() {
        return Err(bad_main_signature(main_function, program, &records));
    }

    // The parameter-count limit is a declaration check: it runs over every
    // declaration before any body is checked, so an oversized declaration is
    // reported even when an earlier body would fail against it first.
    for function in program.functions.iter() {
        if function.params.len() > MAX_FUNCTION_PARAMETERS as usize {
            return Err(too_many_parameters(
                &function.params[MAX_FUNCTION_PARAMETERS as usize].name_loc,
                &function.name,
                function.params.len(),
            ));
        }
    }

    // Signatures are declaration-level too: every parameter and return type
    // is resolved before any body is checked, so an unknown record type in a
    // signature is reported first.
    for function in program.functions.iter() {
        for param in &function.params {
            resolve_type(param.ty, &records, &names, edition)?;
        }
        if let Some(returns) = function.return_type {
            resolve_type_pos(returns, &records, &names, edition, true)?;
        }
    }

    let mut functions = Vec::with_capacity(program.functions.len());
    for function in program.functions.iter() {
        functions.push(check_function(
            program, &names, &records, templates, deferred, function, edition,
        )?);
    }
    Ok(hir::Program { functions })
}

/// A variable binding currently in scope.
#[derive(Debug, Clone, Copy)]
struct Binding {
    ty: HType,
    slot: u32,
    /// Identity of this binding among the function's declarations, assigned
    /// once at its declaration and kept by every use that resolves to it.
    id: hir::BindingId,
    mutable: bool,
    /// Whether the binding is a function parameter, so an assignment help
    /// names shadowing it with a mutable local instead of adding `mut` to
    /// a parameter list that cannot carry it.
    parameter: bool,
    /// True when `ty` is an `HType::Int` placeholder standing in for a
    /// symbolic or unknown binding layout supplied by `PlainBridge`. Only
    /// non-type facts (name shadowing, `parameter`, `mutable`) may read such
    /// a binding; type help and probes treat its type as unknown (`None`).
    placeholder_ty: bool,
}

impl Binding {
    /// The real `HType` of this binding, or `None` when `ty` is only a
    /// placeholder layout for a symbolic `T` or unknown-typed binding.
    fn known_type(&self) -> Option<HType> {
        if self.placeholder_ty {
            None
        } else {
            Some(self.ty)
        }
    }
}

/// Which surrounding position requires a value type, for the help of an
/// undefined name inside an operator operand.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NeedKind {
    /// An `if` or `while` condition, which must be `Bool`.
    Condition,
    /// The operand of `return`, which must have the function's return type.
    Return,
    /// The tail of a function body, which must have the declared return type.
    Tail,
    /// An expression checked against an explicit expected type.
    Expected,
    /// An operand of an enclosing operator, which needs the operator's
    /// operand type.
    Operand,
}

/// Where the expression being checked is used, so diagnostic help can name
/// an edit that is valid at that position (REQ-072).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    /// Consumed directly by a `match` or transparently forwarded inside a
    /// `Result`-consuming context.
    ConsumeResult,
    /// The operand of postfix `?`.
    PropagateResult,
    /// A statement expression or a block tail whose value is discarded.
    Discarded,
    /// The condition of `if` or `while`, which must be `Bool`.
    Condition,
    /// The operand of `return expr;`, whose type is the function's return
    /// type: `Return(HType)` names it so a help can say whether a value or
    /// a bare `return;` is required.
    Return(HType),
    /// An expression checked against an explicit expected type.
    Expected(HType),
    /// The initializer of an annotated `let` binding: the expression must
    /// produce the annotated type and a help that moves a call to a
    /// statement must still initialize the binding.
    ExpectedInit(HType),
    /// The tail expression of a function body that can complete normally,
    /// whose type is the function's declared return type (REQ-032). The
    /// help of a value-discarding mistake must keep a value of that type:
    /// moving a call or `print` to a statement leaves the function without
    /// its tail value (E1107), so the help names a statement plus a tail
    /// expression or explicit return of the declared type.
    Tail(HType),
    /// An operand of an operator that requires the operand to have the
    /// given type: unary `-` and `!`, arithmetic and ordering, and
    /// `&&`/`||`.
    Operand(HType),
    /// An operand of `==` or `!=`, which requires both operands to have
    /// the same type (`Int` or `Bool`); the other operand's type when it is
    /// already known.
    OperandSame(Option<HType>, bool),
    /// An operand of an operator whose own result type cannot satisfy the
    /// surrounding position (a condition, `return`, tail, or expected type).
    /// `wanted` is the operand type the operator requires when it is known,
    /// `needed` is the type the position needs, and `kind` names the
    /// position so the help can say how to satisfy it.
    OperandCut {
        wanted: Option<HType>,
        /// The other operand's type when this cut records an operand of
        /// `==` or `!=` and the sibling was already checked; `None` for
        /// other operators and for a sibling whose type is not yet known.
        peer: Option<HType>,
        /// Whether that sibling call sits directly inside parentheses, so a
        /// help that moves it to a statement also names the unwrapping.
        peer_wrapped: bool,
        /// The type the surrounding operator itself produces, which the
        /// position rejects.
        result: HType,
        /// The type the inner expression produces when its own operands are
        /// valid: the type a repaired operand or unit sibling must be
        /// replaced with, which is not the surrounding operator's result
        /// when the inner operator produces another type.
        own: HType,
        needed: HType,
        kind: NeedKind,
        /// Noun phrase naming the operation that produced `result`, such as
        /// "the comparison", for the help step.
        source: &'static str,
        /// Clause saying what that operation produces, such as "a comparison
        /// produces a `Bool`".
        produces: &'static str,
    },
    /// An expression with no type expectation of its own: an unannotated
    /// `let` initializer, a `print` argument, or an untyped operand.
    Value,
    /// The initializer of an unannotated `let` binding: the position needs a
    /// value type, and a help that moves a call or `print` to a statement
    /// must keep the binding, so it also names the value to initialize it
    /// with.
    Init,
    /// Template precheck only: the expected type involves the template's
    /// symbolic `T` and is checked after monomorphization. The `ResultUse`
    /// preserves the outer position's `Result` forwarding/discard/consume
    /// behaviour so `Result` exit rules do not read this as `match` or `?`.
    SymbolicParam(ResultUse),
}

/// A sample value of `ty` for a help sentence, such as `0`, `false` or a
/// record constructor.
fn sample_value(ty: HType) -> &'static str {
    match ty {
        HType::Int => "0",
        HType::Bool => "false",
        HType::Unit => "()",
        HType::Record(record) => record.sample,
        HType::Variant(variant) => variant.sample,
    }
}

/// Whether `ty` is a built-in `Result<T, E>` instantiation.
fn is_result_type(ty: HType) -> bool {
    matches!(ty, HType::Variant(v) if v.is_result())
}

/// Applies the `Result` consumption rule for an expression of type `ty`
/// produced in `rmode` whose outermost start location is `outer_loc`.
pub(in crate::sema::check) fn check_result_exit(
    edition: Edition,
    ty: HType,
    rmode: ResultUse,
    outer_loc: Location,
) -> Result<(), Diagnostic> {
    if edition != Edition::M2 || !is_result_type(ty) {
        return Ok(());
    }
    match rmode {
        ResultUse::Forward | ResultUse::Consume => Ok(()),
        ResultUse::Store => Err(result_stored(&outer_loc, ty.name())),
        ResultUse::Discard => Err(result_discarded(&outer_loc, ty.name())),
    }
}

/// How the surrounding position consumes a `Result` value that an expression
/// produces. Set at outer expression entries and preserved across transparent
/// forwarders (parentheses, value-block tails and continuing `if`/`match`
/// branch tails).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultUse {
    /// Stored in a `let`, parameter, field, payload or operator operand.
    Store,
    /// Forwarded as the value of a `Result`-returning `return` or tail.
    Forward,
    /// Consumed directly by `match` or by the operand of `?`.
    Consume,
    /// Dropped by an implicit discard, `discard`, `print` or a `return`/tail
    /// of a function that does not return `Result`.
    Discard,
}

/// A checker for one function body.
/// Source-level facts about one generic template for ordinary body checks.
/// All strings and types are owned or resolved non-`T` values so template
/// declarations erased by monomorphization never leave dangling references.
#[derive(Debug, Clone)]
pub(in crate::sema::check) struct TemplateSymbol {
    pub(in crate::sema::check) returns_symbolic: bool,
    pub(in crate::sema::check) return_type: Option<HType>,
    pub(in crate::sema::check) param_samples: Vec<String>,
}

/// Shared empty template-symbol table for non-generic programs and bridges.
pub(in crate::sema::check) fn no_template_symbols() -> &'static HashMap<String, TemplateSymbol> {
    static EMPTY: std::sync::LazyLock<HashMap<String, TemplateSymbol>> =
        std::sync::LazyLock::new(HashMap::new);
    &EMPTY
}

pub(in crate::sema::check) struct Checker<'a> {
    program: &'a ast::Program,
    names: &'a HashMap<String, usize>,
    /// Generic template names from the unexpanded source (empty outside
    /// monomorphized M2 checking). Locals and declared functions always win.
    pub(in crate::sema::check) templates: &'a HashMap<String, TemplateSymbol>,
    /// Uninferable generic calls replaced by reserved sentinel variables at
    /// monomorphization time, checked at their exact source position in
    /// `Checker::infer` (`PlainBridge` passes an empty slice).
    deferred_generics: &'a [generic::DeferredGenericCall],
    /// The resolved record types of the program, for record annotations,
    /// constructors and field projections.
    records: &'a RecordTable,
    /// The body of the function being checked, for help that must account
    /// for its returns and reachable tail.
    function_body: &'a ast::Block,
    /// Name of the function being checked, for recursive-call help.
    function_name: &'a str,
    scopes: Vec<HashMap<String, Binding>>,
    next_slot: u32,
    /// The next `BindingId` to assign to a declaration.
    next_binding: u32,
    /// Every resolved use of a binding in source order, collected here and
    /// stored on the checked function when its body finishes.
    uses: Vec<hir::BindingUse>,
    loop_depth: u32,
    return_type: HType,
    /// True only inside `PlainBridge` when `return_type` is a placeholder `Int`
    /// standing in for a generic template's `T`-dependent return type. Help
    /// generators must not treat that placeholder as the real return type.
    symbolic_return_type: bool,
    /// Name of the enclosing generic template's type parameter when running
    /// inside `PlainBridge`, so syntactic probes and the binding-use walk
    /// never treat a `T`-mentioning type written in the template AST as `Int`.
    type_param: Option<&'a str>,
    /// Whether this is the entry function. `main` cannot declare a return
    /// type, so a tail type mismatch needs a different help sentence.
    is_main: bool,
    /// The context of the expression currently being checked.
    context: Context,
    /// Whether the expression currently being checked is wrapped in at least
    /// one pair of parentheses, so an E1103 help that moves a call to a
    /// statement can also say to drop the parentheses.
    parenthesised: bool,
    /// Facts about the whole body, computed on first use and reused by every
    /// diagnostic that needs them, so a single error walks the body once.
    body: std::cell::OnceCell<BodySummary>,
    /// The language edition the function is checked under; the M2 edition
    /// rejects a duplicate binding in the same block, a parameter shadow and
    /// an implicitly discarded non-unit value.
    edition: Edition,
    /// How the innermost enclosing expression entry consumes a `Result`.
    result_use: ResultUse,
    /// Start location of the outermost expression for an `E1131` report.
    result_outer_loc: Location,
}

fn build_function_params(
    function: &ast::Function,
    records: &RecordTable,
    names: &HashMap<String, usize>,
    edition: Edition,
) -> Result<(HashMap<String, Binding>, Vec<hir::BindingUse>), Diagnostic> {
    let mut params = HashMap::new();
    let mut declaration_uses = Vec::with_capacity(function.params.len());
    for (slot, param) in function.params.iter().enumerate() {
        let id = hir::BindingId(slot as u32);
        let ty = resolve_type(param.ty, records, names, edition)?;
        params.insert(
            param.name.clone(),
            Binding {
                ty,
                slot: slot as u32,
                id,
                mutable: false,
                parameter: true,
                placeholder_ty: false,
            },
        );
        declaration_uses.push(hir::BindingUse {
            binding: id,
            kind: hir::BindingUseKind::Declare,
            location: param.name_loc,
        });
    }
    Ok((params, declaration_uses))
}

fn check_function<'a>(
    program: &'a ast::Program,
    names: &'a HashMap<String, usize>,
    records: &'a RecordTable,
    templates: &'a HashMap<String, TemplateSymbol>,
    deferred_generics: &'a [generic::DeferredGenericCall],
    function: &'a ast::Function,
    edition: Edition,
) -> Result<hir::Function, Diagnostic> {
    let mut seen = HashSet::new();
    for param in &function.params {
        if !seen.insert(param.name.clone()) {
            return Err(duplicate_param(&param.name_loc, &param.name));
        }
    }
    let return_type = match function.return_type {
        Some(returns) => resolve_type_pos(returns, records, names, edition, true)?,
        None => HType::Unit,
    };

    let (params, declaration_uses) = build_function_params(function, records, names, edition)?;

    let mut checker = Checker {
        program,
        names,
        templates,
        deferred_generics,
        records,
        function_body: &function.body,
        function_name: &function.name,
        scopes: vec![params],
        next_slot: function.params.len() as u32,
        next_binding: function.params.len() as u32,
        uses: declaration_uses,
        loop_depth: 0,
        return_type,
        symbolic_return_type: false,
        type_param: None,
        is_main: function.name == "main",
        context: Context::Value,
        parenthesised: false,
        body: std::cell::OnceCell::new(),
        edition,
        result_use: ResultUse::Store,
        result_outer_loc: function.body.location,
    };

    // The function body's own block scope.
    checker.scopes.push(HashMap::new());
    let mut statements = Vec::with_capacity(function.body.statements.len());
    for statement in &function.body.statements {
        statements.push(checker.statement(statement)?);
    }
    let (completes_normally, reaches_tail) = (
        checker.body_facts().completes,
        checker.body_facts().reaches_tail,
    );
    // Reaching the tail (statements fall through) differs from the tail completing.
    let tail = match &function.body.tail {
        Some(tail) if reaches_tail => Some(checker.expected_tail(tail, return_type)?),
        Some(tail) => Some(checker.discarded(tail)?),
        None => {
            if return_type != HType::Unit && completes_normally {
                return Err(missing_value_at_name(
                    &function.name_loc,
                    &function.name,
                    return_type,
                ));
            }
            None
        }
    };
    checker.scopes.pop();

    Ok(hir::Function {
        name: function.name.clone(),
        param_types: function
            .params
            .iter()
            .map(|p| ast_type(p.ty, records))
            .collect(),
        return_type,
        body: hir::Block { statements, tail },
        slot_count: checker.next_slot,
        completes_normally,
        binding_count: checker.next_binding,
        uses: checker.uses,
    })
}

/// Maps a written type in a non-`Result` position (parameter, `let`
/// annotation or nested `Option` element) to its semantic type; `Result<T, E>`
/// in any of those positions is `E1130`.
fn resolve_type(
    ty: Type,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
    edition: Edition,
) -> Result<HType, Diagnostic> {
    resolve_type_pos(ty, records, functions, edition, false)
}

/// Maps a written type to its semantic type. `Result<T, E>` is accepted only
/// when `is_return` is true and `edition` is M2 (a function return type, from
/// which branch tails inherit their expected type).
fn resolve_type_pos(
    ty: Type,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
    edition: Edition,
    is_return: bool,
) -> Result<HType, Diagnostic> {
    match ty {
        Type::Int => Ok(HType::Int),
        Type::Bool => Ok(HType::Bool),
        Type::Record(name, location) => {
            if edition == Edition::M2 && name == "Result" {
                return Err(result_arity(&location, "a type name without `<T, E>`"));
            }
            match records.get(name) {
                Some(record) => Ok(HType::Record(record)),
                None => match records.variant(name) {
                    Some(variant) => Ok(HType::Variant(variant)),
                    None => Err(unknown_type(&location, name, functions.contains_key(name))),
                },
            }
        }
        Type::Option(inner, _location) => {
            let inner_type = resolve_type_pos(*inner, records, functions, edition, false)?;
            if is_result_type(inner_type) {
                return Err(result_stored(
                    &type_written_loc(*inner, _location),
                    inner_type.name(),
                ));
            }
            Ok(HType::Variant(records.option(inner_type)))
        }
        Type::Result(ok, err, location) => {
            if edition != Edition::M2 || !is_return {
                let label = format!("Result<{}, {}>", ok.name(), err.name());
                return Err(result_stored(&location, &label));
            }
            let variant = resolve_result_type(*ok, *err, location, records, functions, edition)?;
            Ok(HType::Variant(variant))
        }
    }
}

fn type_written_loc(ty: Type, fallback: Location) -> Location {
    match ty {
        Type::Record(_, loc) | Type::Option(_, loc) | Type::Result(_, _, loc) => loc,
        Type::Int | Type::Bool => fallback,
    }
}

/// Validates `Result<T, E>` type arguments and builds (interned) its layout:
/// `T` must be storable and neither unit nor `Result`, and `E` must be a
/// user-declared closed variant (`E1136` otherwise).
fn resolve_result_type(
    ok_ast: Type,
    err_ast: Type,
    location: Location,
    records: &RecordTable,
    functions: &HashMap<String, usize>,
    edition: Edition,
) -> Result<&'static crate::hir::VariantType, Diagnostic> {
    let ok_loc = type_written_loc(ok_ast, location);
    if matches!(ok_ast, Type::Result(..)) {
        return Err(result_type_argument(
            &ok_loc,
            "T",
            "`Result` is not a storable success type",
        ));
    }
    let ok_ty = resolve_type_pos(ok_ast, records, functions, edition, false)?;
    if ok_ty == HType::Unit || is_result_type(ok_ty) {
        return Err(result_type_argument(
            &ok_loc,
            "T",
            "the success type must not be unit or `Result`",
        ));
    }

    let err_loc = type_written_loc(err_ast, location);
    if matches!(err_ast, Type::Result(..) | Type::Option(..)) {
        return Err(result_type_argument(
            &err_loc,
            "E",
            "the failure type must be a user-declared closed variant, not `Result` or `Option`",
        ));
    }
    let err_ty = resolve_type_pos(err_ast, records, functions, edition, false)?;
    match err_ty {
        HType::Variant(v) if v.builtin_name.is_none() => {}
        _ => {
            return Err(result_type_argument(
                &err_loc,
                "E",
                "the failure type must be a user-declared closed variant",
            ));
        }
    }
    records.result_checked(ok_ty, err_ty, location)
}

/// Maps a written type to its semantic type for diagnostic help, where an
/// unresolved record name (already rejected by the declaration checks) falls
/// back to `Int`.
fn ast_type(ty: Type, records: &RecordTable) -> HType {
    match ty {
        Type::Int => HType::Int,
        Type::Bool => HType::Bool,
        Type::Record(name, _) => match records.get(name) {
            Some(record) => HType::Record(record),
            None => match records.variant(name) {
                Some(variant) => HType::Variant(variant),
                None => HType::Int,
            },
        },
        Type::Option(inner, _) => HType::Variant(records.option(ast_type(*inner, records))),
        Type::Result(ok, err, location) => {
            let ok_ty = ast_type(*ok, records);
            let err_ty = ast_type(*err, records);
            if let HType::Variant(err_v) = err_ty
                && err_v.builtin_name.is_none()
                && ok_ty != HType::Unit
                && !is_result_type(ok_ty)
                && let Ok(variant) = records.result_checked(ok_ty, err_ty, location)
            {
                HType::Variant(variant)
            } else {
                HType::Int
            }
        }
    }
}

/// Returns whether `expr` is a `print` call, possibly inside parentheses.
fn is_parenthesised_print(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ExprKind::Print { .. } => true,
        ExprKind::Paren(inner) => is_parenthesised_print(inner),
        _ => false,
    }
}

/// Checks the operand types of a binary operator and returns the result type.
pub(in crate::sema::check) fn check_binary_operand_types(
    op_location: Location,
    op: BinOp,
    lhs: HType,
    rhs: HType,
    lhs_wrapped: bool,
    rhs_wrapped: bool,
    context: Context,
) -> Result<HType, Diagnostic> {
    let operands_match = match HType::binary_operand_rule(op) {
        crate::hir::OperandRule::Exact(wanted) => lhs == rhs && lhs == wanted,
        // Equality accepts two scalar operands of the same comparison type.
        crate::hir::OperandRule::SameComparable => {
            lhs == rhs && matches!(lhs, HType::Int | HType::Bool)
        }
    };
    if !operands_match {
        return Err(bad_binary_operands(
            BinaryOperands {
                location: op_location,
                op,
                lhs,
                rhs,
                lhs_wrapped,
                rhs_wrapped,
            },
            context,
        ));
    }
    Ok(HType::binary_result(op))
}

/// Returns the binary operator at the top of `expr` after stripping any
/// enclosing parentheses, so a result-type mismatch can keep the
/// operator-aware help while still being reported at the start of the whole
/// expression.
pub(in crate::sema::check) fn outer_binary_operator(expr: &ast::Expr) -> Option<BinOp> {
    match &expr.kind {
        ExprKind::Paren(inner) => outer_binary_operator(inner),
        ExprKind::Binary { op, .. } => Some(*op),
        _ => None,
    }
}

/// Joins a leading clause and a coordinated step (`and <step>`) through
/// `HelpJoin::And` so the connective is chosen structurally rather than
/// stored as an `"and "` prefix inside the step string. An empty step adds
/// no connective and leaves one final period.
fn and_step(base: &str, step: &str) -> String {
    join_help(base, HelpJoin::And, step)
}

/// Joins a leading clause and the step that follows it with `, then` through
/// `HelpJoin::Then`: an empty step drops the connective instead of leaving
/// `, .` behind. Callers choose `and_step` or `continue_step` structurally.
fn continue_step(base: &str, step: &str) -> String {
    join_help(base, HelpJoin::Then, step)
}

/// The clause an enclosing position still needs once a repaired expression
/// produces `result` where `needed` is required, kept without the sentence's
/// connective (`and ` or `, then `) so each caller joins it as its own
/// sentence needs instead of re-parsing the text. The clause is empty when the
/// result already fits.
struct NeedStep {
    clause: String,
}

impl NeedStep {
    /// The bare clause without any connective; empty when nothing is left.
    /// Callers pick `and_step` or `continue_step` by how it joins the sentence.
    fn clause(&self) -> &str {
        &self.clause
    }
}

/// The second half of a help for a name inside an operator operand whose
/// result cannot satisfy the surrounding position: how to make the position
/// valid as well as the operand.
fn outer_need_step(
    kind: NeedKind,
    needed: HType,
    result: HType,
    source: &str,
    produces: &str,
) -> NeedStep {
    let clause = match (needed, result) {
        (HType::Bool, HType::Int) => match kind {
            NeedKind::Condition => {
                "compare the result because a condition needs a `Bool`".to_string()
            }
            NeedKind::Expected => "compare the result because `Bool` is required here".to_string(),
            NeedKind::Return => "return a value of type `Bool` by comparing the result".to_string(),
            NeedKind::Tail => {
                "give the function a tail value of type `Bool` by comparing the result".to_string()
            }
            NeedKind::Operand => {
                "compare the result because the operator needs a `Bool` operand".to_string()
            }
        },
        (_, _) if needed != result && needed != HType::Unit => match kind {
            NeedKind::Expected | NeedKind::Operand => {
                format!(
                    "write {} instead of {source}, because {produces}",
                    operand_article(needed)
                )
            }
            NeedKind::Return => {
                format!(
                    "return a value of type `{}` instead of {source}, because {produces}",
                    needed.name()
                )
            }
            NeedKind::Tail => {
                format!(
                    "give the function a tail value of type `{}` instead of {source}, because {produces}",
                    needed.name()
                )
            }
            NeedKind::Condition => "write a `Bool` expression instead".to_string(),
        },
        (HType::Unit, HType::Unit) if kind == NeedKind::Return => {
            "write `return;` without a value".to_string()
        }
        (HType::Unit, _) if kind == NeedKind::Return => {
            "write `return;` without a value after printing the result".to_string()
        }
        (HType::Unit, HType::Unit) => {
            "leave the statement in place, because the block's value must be `()`".to_string()
        }
        (HType::Unit, _) => {
            "print the result in a statement, because the block's value must be `()`".to_string()
        }
        // The type already matches the position: nothing is left to change,
        // so no clause is appended instead of restating the same type.
        _ if needed == result => String::new(),
        _ => format!(
            "make the expression produce `{}` instead of `{}`",
            needed.name(),
            result.name()
        ),
    };
    NeedStep { clause }
}
