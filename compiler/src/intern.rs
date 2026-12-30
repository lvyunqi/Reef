//! Process-local interning of nominal type names.
//!
//! The AST and HIR type enums stay `Copy` by storing nominal record names as
//! `&'static str` and sharing interned `Type`, `RecordType` and `VariantType`
//! layouts. A name is interned once per distinct spelling for the life
//! of the process, so two mentions of the same record share one allocation
//! and compare by value. The table only holds the names a compilation sees.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

/// Returns a `'static` copy of `name`, reusing the existing allocation when
/// the same spelling was interned before.
pub fn intern(name: &str) -> &'static str {
    static NAMES: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut names = NAMES
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = names.get(name) {
        return existing;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(leaked);
    leaked
}

/// Interns a structural value in a shared pool, returning the canonical
/// `&'static` instance when an equal value was already interned. Only the
/// first occurrence of each distinct structure is heap-allocated, so repeated
/// compilations of the same program never accumulate leaked duplicates.
pub(crate) fn intern_struct<T: PartialEq + 'static>(
    pool: &'static OnceLock<Mutex<Vec<&'static T>>>,
    value: T,
) -> &'static T {
    let mut items = pool
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for &existing in items.iter() {
        if *existing == value {
            return existing;
        }
    }
    let leaked: &'static T = Box::leak(Box::new(value));
    items.push(leaked);
    leaked
}

/// Interns a slice of comparable values, reusing an equal slice's storage.
pub(crate) fn intern_slice<T: PartialEq + 'static>(
    pool: &'static OnceLock<Mutex<Vec<&'static [T]>>>,
    values: Vec<T>,
) -> &'static [T] {
    let mut items = pool
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for &existing in items.iter() {
        if existing == values.as_slice() {
            return existing;
        }
    }
    let leaked: &'static [T] = Box::leak(values.into_boxed_slice());
    items.push(leaked);
    leaked
}

static AST_TYPES: OnceLock<Mutex<Vec<&'static crate::ast::Type>>> = OnceLock::new();

/// Returns the canonical `&'static Type` for an AST type annotation subtree.
pub(crate) fn intern_ast_type(ty: crate::ast::Type) -> &'static crate::ast::Type {
    intern_struct(&AST_TYPES, ty)
}

static RECORD_FIELDS: OnceLock<Mutex<Vec<&'static [crate::hir::RecordField]>>> = OnceLock::new();
static VARIANT_CASES: OnceLock<Mutex<Vec<&'static [crate::hir::VariantCase]>>> = OnceLock::new();
static RECORD_TYPES: OnceLock<Mutex<Vec<&'static crate::hir::RecordType>>> = OnceLock::new();
static VARIANT_TYPES: OnceLock<Mutex<Vec<&'static crate::hir::VariantType>>> = OnceLock::new();

/// Interns a record's field array and layout descriptor canonically.
pub(crate) fn intern_record_layout(
    fields: Vec<crate::hir::RecordField>,
    build: impl FnOnce(&'static [crate::hir::RecordField]) -> crate::hir::RecordType,
) -> &'static crate::hir::RecordType {
    let fields = intern_slice(&RECORD_FIELDS, fields);
    intern_struct(&RECORD_TYPES, build(fields))
}

/// Interns a variant's case array and layout descriptor canonically.
pub(crate) fn intern_variant_layout(
    cases: Vec<crate::hir::VariantCase>,
    build: impl FnOnce(&'static [crate::hir::VariantCase]) -> crate::hir::VariantType,
) -> &'static crate::hir::VariantType {
    let cases = intern_slice(&VARIANT_CASES, cases);
    intern_struct(&VARIANT_TYPES, build(cases))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intern_returns_one_static_str_per_spelling() {
        let first = intern("Point");
        let again = intern("Point");
        assert_eq!(first, "Point");
        assert!(std::ptr::eq(first.as_ptr(), again.as_ptr()));
        let other = intern("Other");
        assert_eq!(other, "Other");
        assert!(!std::ptr::eq(first.as_ptr(), other.as_ptr()));
    }
}
