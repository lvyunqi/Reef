//! Core data model for M2 resource analysis (step 07).
//!
//! Internal to the compiler: a place identifies a binding (root local or a
//! record field projection of one). Loans borrow a whole root place with
//! shared or exclusive permission and never transfer the release obligation.
//! On a control-flow edge each local has one resource state: `Uninit`, `Live`,
//! `Moved` or `MaybeMoved` (only valid at joins).

use std::fmt;

use crate::diag::Location;
use crate::hir::HType;

/// Monotonic identifier of one local binding in a function.
pub(crate) type LocalId = u32;

/// How a parameter is passed (`docs/design/m2/ownership.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum ParamMode {
    /// Passed by value (Copy type).
    Value,
    /// Plain owner parameter: shared read loan for the whole call.
    Read,
    /// `inout` parameter: exclusive access; cannot be moved out.
    Exclusive,
    /// `take` parameter: ownership transferred to the callee on entry.
    Take,
}

/// Whether a type copies by value or owns resources that must be released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum ValueClass {
    /// Copy value: no release obligation.
    Copy,
    /// Owned value: exactly one live owner must be released.
    Owner,
    /// Borrowed view (`Str`/`Bytes`/`Slice`): call-scoped, never stored.
    View,
}

/// One root place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct Place {
    pub root: LocalId,
    pub ty: HType,
    pub class: ValueClass,
}

/// A root place or a read-only field projection (`root.field`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct PlacePath {
    pub root: LocalId,
    pub field: Option<&'static str>,
}

// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
impl PlacePath {
    pub fn local(root: LocalId) -> Self {
        Self { root, field: None }
    }

    pub fn field(root: LocalId, field: &'static str) -> Self {
        Self {
            root,
            field: Some(field),
        }
    }

    pub fn is_root(self) -> bool {
        self.field.is_none()
    }
}

/// Permission granted by a loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum LoanKind {
    /// Shared read access; coexists with other shared loans only.
    Shared,
    /// Exclusive (`inout`) access; excludes every other loan or move.
    Exclusive,
}

/// One active loan on a root place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct Loan {
    pub id: u32,
    pub root: LocalId,
    pub kind: LoanKind,
    pub origin: Location,
}

/// Local declaration metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct LocalInfo {
    pub id: LocalId,
    pub ty: HType,
    pub class: ValueClass,
    pub mutable: bool,
    pub parameter: bool,
    pub mode: ParamMode,
    pub ordinal: u32,
    /// Scope depth: `0` for parameter scope, `1` for function body block.
    pub scope_depth: u32,
    pub name_loc: Location,
}

impl LocalInfo {
    /// Whether this function (rather than the caller) carries the release
    /// obligation for this binding while it is live. Parameters passed by
    /// `Read` or `Exclusive` borrow caller storage; `take` parameters and
    /// ordinary owned locals are released by the callee if still live.
    pub fn callee_owns(&self) -> bool {
        self.class == ValueClass::Owner && (!self.parameter || self.mode == ParamMode::Take)
    }
}

/// Resource state of one owning binding on an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum ResState {
    /// Not yet initialized (or out of scope on this edge).
    Uninit,
    /// Initialized and owned by this place.
    Live,
    /// Moved out on every path reaching here.
    Moved,
    /// Moved on some predecessors and live on others (join-only state).
    MaybeMoved,
}

// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
impl ResState {
    /// Joins two predecessor states (lattice least upper bound).
    pub fn join(self, other: Self) -> Self {
        if self == other {
            return self;
        }
        if matches!(
            (self, other),
            (Self::Uninit, Self::Moved) | (Self::Moved, Self::Uninit)
        ) {
            Self::Uninit
        } else {
            Self::MaybeMoved
        }
    }

    pub fn is_live(self) -> bool {
        self == Self::Live
    }
}

/// Edge kind in the resource control-flow graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum EdgeKind {
    /// Unconditional fallthrough/jump.
    Normal,
    /// Condition evaluated to true.
    True,
    /// Condition evaluated to false.
    False,
    /// `return` from the enclosing function.
    Return,
    /// Break out of the innermost loop.
    Break,
    /// Continue to the innermost loop header.
    Continue,
}

/// Block index in a resource CFG.
pub(crate) type BlockId = usize;

/// Terminator of a CFG basic block.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum Terminator {
    /// One or more explicit labeled successors.
    Goto(Vec<(BlockId, EdgeKind)>),
    /// Conditional branch on the last evaluated condition.
    Branch { t: BlockId, f: BlockId },
    /// Terminal block: returns from the function.
    Return,
}

/// Atomic resource operation on a block's linear chain.
///
/// Operations are explicit and self-contained: moving, borrowing, declaring,
/// releasing and dropping temporaries never hide inside an HIR expression.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) enum ResourceOp {
    /// Evaluate a side-effecting or value-producing HIR expression without
    /// moving or borrowing any tracked owner local.
    Eval { location: Location, ty: HType },
    /// Introduce a local into `scope_depth`. `from_move` moves from an
    /// existing owner (`let t = move s`).
    Declare {
        local: LocalId,
        scope_depth: u32,
        from_move: Option<LocalId>,
    },
    /// Shared read of a local value (Copy read or argument shared borrow).
    Read {
        place: PlacePath,
        loan_kind: Option<LoanKind>,
        location: Location,
    },
    /// Move an existing live owner out of local `root` (`move s`).
    Move { root: LocalId, location: Location },
    /// Start a call-scoped loan (shared or exclusive) on `root`.
    StartLoan {
        loan_id: u32,
        root: LocalId,
        kind: LoanKind,
        location: Location,
    },
    /// End the loans named in `loan_ids` once a call returns.
    EndLoans { loan_ids: Vec<u32> },
    /// Whole-binding assignment: RHS has already been evaluated. Releases
    /// the old value if live (`MaybeMoved` via live flag), checks no
    /// conflicting loans, and leaves the binding `Live`.
    Assign {
        local: LocalId,
        from_move: Option<LocalId>,
        location: Location,
    },
    /// Return value moved out to the caller's result slot before cleanup.
    MoveToReturn { root: LocalId, location: Location },
    /// Leave a lexical scope, releasing every remaining live owner in it in
    /// reverse declaration order (`MaybeMoved` via its live flag).
    LeaveScope { scope_depth: u32 },
    /// Drop a fresh owner temporary.
    DropTemp { location: Location },
}

/// A basic block in the resource control-flow graph.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct BasicBlock {
    pub id: BlockId,
    pub ops: Vec<ResourceOp>,
    pub term: Terminator,
}

/// Resource control-flow graph for one function body.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct ResourceGraph {
    pub locals: Vec<LocalInfo>,
    pub blocks: Vec<BasicBlock>,
    pub entry: BlockId,
}

/// One planned release in a cleanup list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal step-07 model: fields/methods consumed by tests and later lowering passes.
#[allow(dead_code)]
pub(crate) struct Release {
    pub local: LocalId,
    /// Guarded by a live flag when incoming states disagree (`MaybeMoved`).
    pub conditional: bool,
}

impl fmt::Display for ResState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Uninit => "uninit",
            Self::Live => "live",
            Self::Moved => "moved",
            Self::MaybeMoved => "maybe-moved",
        };
        f.write_str(name)
    }
}
