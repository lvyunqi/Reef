//! Process-local interning of nominal type names.
//!
//! The AST and HIR type enums stay `Copy` by storing nominal record names as
//! `&'static str`. A name is interned once per distinct spelling for the life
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
        return *existing;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(leaked);
    leaked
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
