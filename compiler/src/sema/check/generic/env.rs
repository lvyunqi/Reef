//! Persistent lexical environments for generic template precheck.
//!
//! `Env` is a stack of `Rc`-shared scope frames with stable identities and
//! append-only insertion logs. Pushing a scope and `clone()` are O(depth)
//! pointer operations rather than deep copies of every visible binding
//! `HashMap`, and each frame's log lets `PlainBridge` sync only bindings not
//! yet present in its cached ordinary-checker scopes.
//!
//! Frame version ids form a prefix chain (persistent trie hash-consing) owned
//! by one `FrameVersionTable` per root `Env`. Each `ScopeFrame::insert` extends
//! the current version node with one `(parent, name, ty)` entry in O(1), so
//! `version_id` is an O(1) read, identical append histories share the same
//! version node across temporary frames, resident version metadata grows in
//! O(inserts) rather than O(inserts²), and dropping the root `Env` frees the
//! entire table (no thread-local interner survives between compilations).

use std::cell::{Cell, Ref, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::ast::Type;

use super::BindingInfo;
use crate::ast;

const EMPTY_FRAME_VERSION: u32 = 0;

/// Location-insensitive structural key for a binding's optional type.
struct FrameTypeKey(Type);

impl Clone for FrameTypeKey {
    fn clone(&self) -> Self {
        *self
    }
}

impl Copy for FrameTypeKey {}

impl PartialEq for FrameTypeKey {
    fn eq(&self, other: &Self) -> bool {
        match (self.0, other.0) {
            (Type::Int, Type::Int) | (Type::Bool, Type::Bool) => true,
            (Type::Record(a, _), Type::Record(b, _)) => a == b,
            (Type::Option(a, _), Type::Option(b, _)) => FrameTypeKey(*a) == FrameTypeKey(*b),
            (Type::Result(a1, b1, _), Type::Result(a2, b2, _)) => {
                FrameTypeKey(*a1) == FrameTypeKey(*a2) && FrameTypeKey(*b1) == FrameTypeKey(*b2)
            }
            _ => false,
        }
    }
}

impl Eq for FrameTypeKey {}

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

#[derive(Clone, PartialEq, Eq, Hash)]
struct VersionNodeKey {
    parent: u32,
    name: Rc<str>,
    ty: Option<FrameTypeKey>,
}

/// Per-compilation prefix-chain version interner shared by all scope frames
/// belonging to one root `Env` (and every `Env` derived from it).
struct FrameVersionTable {
    next_scope_id: u64,
    intern: HashMap<VersionNodeKey, u32>,
    node_count: usize,
}

impl FrameVersionTable {
    fn new() -> Self {
        Self {
            next_scope_id: 1,
            intern: HashMap::new(),
            node_count: 0,
        }
    }

    fn alloc_scope_id(&mut self) -> u64 {
        let id = self.next_scope_id;
        self.next_scope_id += 1;
        id
    }

    fn intern_append(&mut self, parent: u32, name: &str, ty: Option<Type>) -> u32 {
        let key = VersionNodeKey {
            parent,
            name: Rc::from(name),
            ty: ty.map(FrameTypeKey),
        };
        if let Some(&id) = self.intern.get(&key) {
            return id;
        }
        let id = (self.node_count + 1) as u32;
        self.node_count += 1;
        self.intern.insert(key, id);
        #[cfg(test)]
        VERSION_TABLE_NODES_CREATED.with(|c| c.set(c.get() + 1));
        id
    }
}

#[cfg(test)]
std::thread_local! {
    static VERSION_TABLE_NODES_CREATED: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_version_table_work() {
    VERSION_TABLE_NODES_CREATED.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn version_table_nodes_created() -> usize {
    VERSION_TABLE_NODES_CREATED.with(|c| c.get())
}

pub(super) struct ScopeFrame {
    id: u64,
    table: Rc<RefCell<FrameVersionTable>>,
    version: Cell<u32>,
    map: RefCell<HashMap<String, BindingInfo>>,
    log: RefCell<Vec<(String, BindingInfo)>>,
}

impl ScopeFrame {
    fn new(table: &Rc<RefCell<FrameVersionTable>>) -> Rc<Self> {
        let id = table.borrow_mut().alloc_scope_id();
        Rc::new(Self {
            id,
            table: Rc::clone(table),
            version: Cell::new(EMPTY_FRAME_VERSION),
            map: RefCell::new(HashMap::new()),
            log: RefCell::new(Vec::new()),
        })
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn insert(&self, name: String, info: BindingInfo) {
        let next_version =
            self.table
                .borrow_mut()
                .intern_append(self.version.get(), &name, info.ty);
        self.version.set(next_version);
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

    /// Content-addressed version identifier for this frame's binding append
    /// history. Maintained incrementally on `insert`, so reading it is O(1)
    /// and never scans `log`; frames built with the same `(name, ty)` append
    /// sequence share the same id, and `0` is reserved for empty frames.
    pub(super) fn version_id(&self) -> u64 {
        u64::from(self.version.get())
    }

    fn with_binding(
        table: &Rc<RefCell<FrameVersionTable>>,
        binding: Option<(String, ast::Type)>,
    ) -> Rc<Self> {
        let frame = Self::new(table);
        if let Some((name, ty)) = binding {
            frame.insert(name, BindingInfo::local(ty, false));
        }
        frame
    }
}

/// Lexical scope stack, outermost scope first.
#[derive(Clone)]
pub(super) struct Env {
    frames: Vec<Rc<ScopeFrame>>,
    table: Rc<RefCell<FrameVersionTable>>,
}

impl Env {
    pub(super) fn frames(&self) -> &[Rc<ScopeFrame>] {
        &self.frames
    }

    pub(super) fn last(&self) -> Option<&Rc<ScopeFrame>> {
        self.frames.last()
    }

    pub(super) fn with_arm_binding(&self, binding: Option<(String, ast::Type)>) -> Self {
        self.with_appended(ScopeFrame::with_binding(&self.table, binding))
    }

    /// Returns an environment with one fresh innermost scope appended.
    pub(super) fn pushed(&self) -> Self {
        self.with_appended(ScopeFrame::new(&self.table))
    }

    pub(super) fn with_appended(&self, scope: Rc<ScopeFrame>) -> Self {
        let mut frames = self.frames.clone();
        frames.push(scope);
        Self {
            frames,
            table: Rc::clone(&self.table),
        }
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
        let table = Rc::new(RefCell::new(FrameVersionTable::new()));
        let frame = ScopeFrame::new(&table);
        for p in params {
            frame.insert(p.name.clone(), BindingInfo::param(p.ty));
        }
        Self {
            frames: vec![frame],
            table,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_version_table_freed_with_root_env_and_shared_with_derived_envs() {
        let env = Env::from_params(&[]);
        let weak = Rc::downgrade(&env.table);
        assert!(weak.upgrade().is_some());

        let inner = env.pushed();
        inner.insert_last("x".to_string(), BindingInfo::local(Type::Int, false));
        let twin = env.pushed();
        twin.insert_last("x".to_string(), BindingInfo::local(Type::Int, false));
        assert_eq!(
            inner.last().expect("frame").version_id(),
            twin.last().expect("frame").version_id(),
            "identical append sequences must share content-addressed version ids"
        );

        drop(twin);
        drop(inner);
        assert!(weak.upgrade().is_some(), "root env still holds the table");
        drop(env);
        assert!(
            weak.upgrade().is_none(),
            "table must be freed with the last Env"
        );
    }
}
