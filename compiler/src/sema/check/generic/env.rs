//! Persistent lexical environments for generic template precheck.
//!
//! `Env` is a stack of `Rc`-shared scope frames with stable identities and
//! append-only insertion logs. Pushing a scope and `clone()` are O(depth)
//! pointer operations rather than deep copies of every visible binding
//! `HashMap`, and each frame's log lets `PlainBridge` sync only bindings not
//! yet present in its cached ordinary-checker scopes.

use std::cell::{Cell, Ref, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::ast::Type;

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

const EMPTY_FRAME_VERSION: u64 = 0;
const UNCOMPUTED_FRAME_VERSION: usize = usize::MAX;

thread_local! {
    static FRAME_VERSION_INTERNER: RefCell<(HashMap<FrameContentKey, u64>, u64)> =
        RefCell::new((HashMap::new(), 1));
}

/// Canonical binding content of one scope frame: distinct names with their
/// last inserted types, sorted by name, with location-insensitive type keys.
struct FrameContentKey(Vec<(String, Option<FrameTypeKey>)>);

impl PartialEq for FrameContentKey {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for FrameContentKey {}

impl Hash for FrameContentKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FrameTypeKey(Type);

impl Hash for FrameTypeKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self.0 {
            Type::Int => 0u8.hash(state),
            Type::Bool => 1u8.hash(state),
            Type::Record(name, _) => {
                2u8.hash(state);
                name.hash(state);
            }
            Type::Option(inner, _) => {
                3u8.hash(state);
                FrameTypeKey(*inner).hash(state);
            }
            Type::Result(ok, err, _) => {
                4u8.hash(state);
                FrameTypeKey(*ok).hash(state);
                FrameTypeKey(*err).hash(state);
            }
        }
    }
}

fn intern_frame_version(entries: Vec<(String, Option<Type>)>) -> u64 {
    let mut by_name: BTreeMap<String, Option<FrameTypeKey>> = BTreeMap::new();
    for (name, ty) in entries {
        by_name.insert(name, ty.map(FrameTypeKey));
    }
    let key = FrameContentKey(by_name.into_iter().collect());
    FRAME_VERSION_INTERNER.with(|slot| {
        let mut b = slot.borrow_mut();
        if let Some(&id) = b.0.get(&key) {
            return id;
        }
        let id = b.1;
        b.1 += 1;
        b.0.insert(key, id);
        id
    })
}

#[cfg(test)]
pub(crate) fn probe_frame_interner_len() -> usize {
    FRAME_VERSION_INTERNER.with(|slot| slot.borrow().0.len())
}

pub(super) struct ScopeFrame {
    id: u64,
    map: RefCell<HashMap<String, BindingInfo>>,
    log: RefCell<Vec<(String, BindingInfo)>>,
    version: Cell<(usize, u64)>,
}

impl ScopeFrame {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            id: fresh_scope_id(),
            map: RefCell::new(HashMap::new()),
            log: RefCell::new(Vec::new()),
            version: Cell::new((0, EMPTY_FRAME_VERSION)),
        })
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn insert(&self, name: String, info: BindingInfo) {
        self.version.set((UNCOMPUTED_FRAME_VERSION, 0));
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

    /// Immutable version identifier for this frame's current binding state.
    ///
    /// Cached per append-only `log` length, so an unchanged frame answers in
    /// O(1) without scanning names or formatting types. Version numbers are
    /// content-addressed through a thread-local interner: frames with the same
    /// resulting bindings share a version even across distinct temporary
    /// frames, while `0` is reserved for empty frames. When a rebuild happens,
    /// `work_out` receives the number of log entries inspected.
    pub(super) fn version_id(&self, work_out: &mut usize) -> u64 {
        let len = self.log.borrow().len();
        let cached = self.version.get();
        if cached.0 == len {
            return cached.1;
        }
        *work_out += len;
        let entries: Vec<(String, Option<Type>)> = self
            .log
            .borrow()
            .iter()
            .map(|(name, b)| (name.clone(), b.ty))
            .collect();
        let id = if len == 0 {
            EMPTY_FRAME_VERSION
        } else {
            intern_frame_version(entries)
        };
        self.version.set((len, id));
        id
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
