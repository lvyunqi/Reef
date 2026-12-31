//! Persistent lexical environments for generic template precheck.
//!
//! `Env` is a stack of `Rc`-shared scope frames with stable identities and
//! append-only insertion logs. Pushing a scope and `clone()` are O(depth)
//! pointer operations rather than deep copies of every visible binding
//! `HashMap`, and each frame's log lets `PlainBridge` sync only bindings not
//! yet present in its cached ordinary-checker scopes.

use std::cell::{Cell, Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::BindingInfo;
use crate::ast;

thread_local! {
    static NEXT_SCOPE_ID: Cell<u64> = const { Cell::new(1) };
}

fn fresh_scope_id() -> u64 {
    NEXT_SCOPE_ID.with(|c| {
        let id = c.get();
        c.set(id + 1);
        id
    })
}

pub(super) struct ScopeFrame {
    id: u64,
    map: RefCell<HashMap<String, BindingInfo>>,
    log: RefCell<Vec<(String, BindingInfo)>>,
}

impl ScopeFrame {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            id: fresh_scope_id(),
            map: RefCell::new(HashMap::new()),
            log: RefCell::new(Vec::new()),
        })
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn insert(&self, name: String, info: BindingInfo) {
        self.map.borrow_mut().insert(name.clone(), info);
        self.log.borrow_mut().push((name, info));
    }

    pub(super) fn get(&self, name: &str) -> Option<BindingInfo> {
        self.map.borrow().get(name).copied()
    }

    pub(super) fn contains_key(&self, name: &str) -> bool {
        self.map.borrow().contains_key(name)
    }

    pub(super) fn log(&self) -> Ref<'_, Vec<(String, BindingInfo)>> {
        self.log.borrow()
    }

    pub(super) fn from_pairs<I: IntoIterator<Item = (String, BindingInfo)>>(pairs: I) -> Rc<Self> {
        let frame = Self::new();
        for (name, info) in pairs {
            frame.insert(name, info);
        }
        frame
    }

    pub(super) fn with_binding(binding: Option<(String, ast::Type)>) -> Rc<Self> {
        let frame = Self::new();
        if let Some((name, ty)) = binding {
            frame.insert(name, BindingInfo::local(ty, false));
        }
        frame
    }
}

/// Lexical scope stack, outermost scope first.
#[derive(Clone, Default)]
pub(super) struct Env {
    frames: Vec<Rc<ScopeFrame>>,
}

impl Env {
    pub(super) fn frames(&self) -> &[Rc<ScopeFrame>] {
        &self.frames
    }

    pub(super) fn last(&self) -> Option<&Rc<ScopeFrame>> {
        self.frames.last()
    }

    pub(super) fn from_frames(frames: Vec<Rc<ScopeFrame>>) -> Self {
        Self { frames }
    }

    /// Returns an environment with one fresh innermost scope appended.
    pub(super) fn pushed(&self) -> Self {
        self.with_appended(ScopeFrame::new())
    }

    pub(super) fn with_appended(&self, scope: Rc<ScopeFrame>) -> Self {
        let mut frames = self.frames.clone();
        frames.push(scope);
        Self { frames }
    }

    /// Inserts into the innermost scope (owned by the current walk, created
    /// via `pushed()` or `with_appended()`).
    pub(super) fn insert_last(&self, name: String, info: BindingInfo) {
        if let Some(top) = self.frames.last() {
            top.insert(name, info);
        }
    }

    pub(super) fn get(&self, name: &str) -> Option<BindingInfo> {
        for f in self.frames.iter().rev() {
            if let Some(b) = f.get(name) {
                return Some(b);
            }
        }
        None
    }

    pub(super) fn contains_outer_parameter(&self, name: &str) -> bool {
        let n = self.frames.len();
        self.frames[..n.saturating_sub(1)]
            .iter()
            .any(|f| f.get(name).is_some_and(|b| b.parameter))
    }

    pub(super) fn from_params(params: &[ast::Param]) -> Self {
        let frame = ScopeFrame::new();
        for p in params {
            frame.insert(p.name.clone(), BindingInfo::param(p.ty));
        }
        Self {
            frames: vec![frame],
        }
    }
}
