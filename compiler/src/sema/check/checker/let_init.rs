//! `let` initializer mismatch help driven by the binding's later uses.
//!
//! Split from `checker.rs`. When a `let` annotation and its initializer
//! disagree, the binding's reads and assignments decide whether changing
//! the initializer alone suffices or the annotation/uses must change too.

use super::*;

impl Checker<'_> {
    /// The diagnostic for an annotated `let` initializer whose value type
    /// differs from the annotation, when the binding's uses fix the type the
    /// initializer must produce: `None` when no use or assignment forces a
    /// type.
    pub(super) fn let_init_use_mismatch(
        &self,
        name: &str,
        expr: &ast::Expr,
        expected: HType,
        found: HType,
        location: Location,
    ) -> Option<Diagnostic> {
        let scope = VisibleScope::from_bindings(self.scopes.iter().flat_map(|scope| {
            scope
                .iter()
                .map(|(name, binding)| (name.clone(), binding.known_type()))
        }));
        let return_hint = if self.symbolic_return_type {
            None
        } else {
            Some(self.return_type)
        };
        let_init_use_mismatch_for(
            UseLookup {
                functions: self.names,
                program: self.program,
                records: self.records,
                type_param: self.type_param,
            },
            &LetInitMismatchSite {
                body: self.function_body,
                scope: &scope,
                return_hint,
                name,
                init: expr,
                expected,
                found,
                location,
            },
        )
    }
}

/// Shared binding-use driven initializer mismatch diagnostic. Used by
/// `Checker::let_init_use_mismatch` and non-bridged template `let` precheck.
pub(in crate::sema::check) struct LetInitMismatchSite<'a> {
    pub(in crate::sema::check) body: &'a ast::Block,
    pub(in crate::sema::check) scope: &'a VisibleScope,
    pub(in crate::sema::check) return_hint: Option<HType>,
    pub(in crate::sema::check) name: &'a str,
    pub(in crate::sema::check) init: &'a ast::Expr,
    pub(in crate::sema::check) expected: HType,
    pub(in crate::sema::check) found: HType,
    pub(in crate::sema::check) location: Location,
}

pub(in crate::sema::check) fn let_init_use_mismatch_for(
    lookup: UseLookup<'_>,
    site: &LetInitMismatchSite<'_>,
) -> Option<Diagnostic> {
    let uses = name_use_in(
        site.body,
        site.name,
        site.init,
        site.return_hint,
        true,
        site.scope,
        lookup,
    );
    let_init_value_use(site.expected, site.found, site.location, &uses)
}

/// The diagnostic for a value-typed initializer whose type differs from
/// the annotation, when the binding's uses fix the type the binding must
/// have: `None` when none forces a type.
fn let_init_value_use(
    expected: HType,
    found: HType,
    location: Location,
    uses: &NameUses,
) -> Option<Diagnostic> {
    let help = let_init_mismatch_help(expected, found, uses)?;
    Some(Diagnostic::new(
        codes::E1101,
        location,
        format!(
            "type mismatch: expected `{}`, found `{}`",
            expected.name(),
            found.name()
        ),
        format!(
            "a value of type `{}` cannot be used where `{}` is required; Reef has no implicit conversions.",
            found.name(),
            expected.name()
        ),
        help,
    ))
}

/// The help for a value-typed initializer whose type differs from the
/// annotation, chosen from the binding's reads and writes: `None` when no
/// use or assignment forces a type.
fn let_init_mismatch_help(expected: HType, found: HType, uses: &NameUses) -> Option<String> {
    if !matches!(found, HType::Int | HType::Bool) {
        return None;
    }
    // A read forces the binding's type; an assignment's value can be
    // changed too, so a conflicting assignment is named beside the
    // binding edit instead of making the help fail again.
    let reads_bool = uses.bool_read;
    let reads_int = uses.int_read;
    let writes_bool = uses.bool_write;
    let writes_int = uses.int_write;
    let needs_bool = reads_bool || writes_bool;
    let needs_int = reads_int || writes_int;
    let has_reads = reads_bool || reads_int;
    let reason = |ty: HType| -> String {
        if has_reads {
            format!("the binding is used where {} is required", type_article(ty))
        } else {
            format!(
                "the binding is assigned where {} is required",
                type_article(ty)
            )
        }
    };
    match (needs_bool, needs_int) {
        (false, false) => None,
        (true, true) => {
            if reads_bool && reads_int {
                return Some(
                    "change the binding and its uses to one type: the binding is used where both `Int` and `Bool` are required, so changing only the annotation or the initializer still leaves a use rejected.".to_string(),
                );
            }
            if !reads_bool && !reads_int {
                return Some(
                    "change the binding and its assignments to one type: the binding is assigned both `Int` and `Bool` values, so changing only the annotation or the initializer still leaves an assignment rejected.".to_string(),
                );
            }
            let target = if reads_bool { HType::Bool } else { HType::Int };
            let sample = sample_value(target);
            let article = type_article(target);
            if expected == target {
                return Some(format!(
                    "change the expression to produce `{}` such as `{}`, and change the assigned value to {} value such as `{}`; {}.",
                    target.name(),
                    sample,
                    article,
                    sample,
                    reason(target)
                ));
            }
            Some(format!(
                "change the expected type to `{}` and change the assigned value to {} value such as `{}`; {}.",
                target.name(),
                article,
                sample,
                reason(target)
            ))
        }
        _ => {
            let target = if needs_bool { HType::Bool } else { HType::Int };
            let sample = sample_value(target);
            if expected == target {
                return Some(format!(
                    "change the expression to produce `{}` such as `{}`; {}.",
                    target.name(),
                    sample,
                    reason(target)
                ));
            }
            Some(format!(
                "change the expected type to `{}`; {}.",
                target.name(),
                reason(target)
            ))
        }
    }
}
