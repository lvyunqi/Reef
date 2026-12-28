//! Visible local bindings shared by the syntactic scans.
//!
//! The `main` shape walk and the binding-use walk both resolve a name
//! against the bindings visible at one point of a function body, innermost
//! last. Keeping one stack type for both gives them the same shadowing
//! rule: the innermost binding of a name decides its type, and a binding
//! whose type is not known hides any outer binding of the same name rather
//! than falling through to it.

use crate::hir::HType;

/// The local bindings visible at one point of a function body, innermost
/// last. Truncating to an earlier length restores the outer binding of a
/// shadowed name exactly.
#[derive(Clone, Default)]
pub(super) struct VisibleScope {
    bindings: Vec<(String, Option<HType>)>,
}

impl VisibleScope {
    /// Builds the scope from bindings ordered outermost first.
    pub(super) fn from_bindings(
        bindings: impl IntoIterator<Item = (String, Option<HType>)>,
    ) -> Self {
        Self {
            bindings: bindings.into_iter().collect(),
        }
    }

    /// How many bindings are visible, for restoring an outer scope on block
    /// exit with `truncate()`.
    pub(super) fn len(&self) -> usize {
        self.bindings.len()
    }

    /// Adds one binding on top of the visible scope.
    pub(super) fn push(&mut self, name: String, ty: Option<HType>) {
        self.bindings.push((name, ty));
    }

    /// Drops every binding pushed after `len`, restoring the outer binding
    /// of each shadowed name.
    pub(super) fn truncate(&mut self, len: usize) {
        self.bindings.truncate(len);
    }

    /// Whether any visible binding has the given name, whatever its type.
    /// Used where a scan only needs to know whether an inner binding hides
    /// an outer one, such as a parameter shadowed by a `let`.
    pub(super) fn is_bound(&self, name: &str) -> bool {
        self.bindings.iter().any(|(local, _)| local == name)
    }

    /// The type of the innermost visible binding named `name`. A binding
    /// with no known type hides an outer binding of the same name, so this
    /// returns `None` rather than falling through to it.
    pub(super) fn lookup(&self, name: &str) -> Option<HType> {
        self.bindings
            .iter()
            .rev()
            .find(|(local, _)| local == name)
            .and_then(|(_, ty)| *ty)
    }
}
