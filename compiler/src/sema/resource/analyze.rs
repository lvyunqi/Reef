//! Dataflow resource analysis over a [`ResourceGraph`] (step 07).
//!
//! Computes a fixed point of local owner states and active loans over
//! explicit control-flow edges, enforces move/read/loan rules, and records
//! the cleanup release list performed at each `LeaveScope`.
//!
//! Follows `docs/design/m2/ownership.md` ("Transfers and control flow"):
//! - `Uninit`, `Live`, `Moved`, and join-only `MaybeMoved`;
//! - a read or move from `Moved` or `MaybeMoved` fails;
//! - a mutable binding moved on one branch can be reassigned;
//! - shared loans coexist; an exclusive loan excludes every other read,
//!   move or overlapping loan on its root place;
//! - projections borrow their whole root (`PlacePath::root`);
//! - unreachable code is type-checked but contributes no states to joins.

use std::collections::BTreeMap;

use crate::diag::Location;

use super::model::{
    BlockId, LoanKind, LocalId, LocalInfo, ParamMode, PlacePath, ResState, ResourceGraph,
    ResourceOp, Terminator, ValueClass,
};

/// Reason a use of a place is rejected by resource analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) enum ResourceErrorKind {
    /// Use of a moved or maybe-moved binding (`Moved` / `MaybeMoved`).
    UseAfterMove {
        local: LocalId,
        state: ResState,
        prior_move: Option<Location>,
    },
    /// Use of an uninitialized local (`Uninit` inside its declared scope).
    UseBeforeInit { local: LocalId },
    /// Moving out of a binding that cannot be moved (`inout`/borrowed param
    /// or non-owner place).
    InvalidMove {
        local: LocalId,
        borrowed_param: bool,
    },
    /// A loan conflicts with an already active loan on the same root place.
    LoanConflict {
        root: LocalId,
        new_kind: LoanKind,
        existing_kind: LoanKind,
        existing_origin: Location,
    },
    /// A move or assignment conflicts with an active loan on the target.
    MoveDuringLoan {
        local: LocalId,
        loan_kind: LoanKind,
        loan_origin: Location,
    },
    /// Moving only one field out of an aggregate is partial-move splitting.
    PartialMove { root: LocalId, field: &'static str },
    /// Reassigning a local that is not mutable.
    AssignImmutable { local: LocalId },
}

/// First resource error found in deterministic worklist order.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) struct ResourceError {
    pub location: Location,
    pub kind: ResourceErrorKind,
}

/// Cleanup release decision for one local at a `LeaveScope` op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) struct PlannedRelease {
    pub local: LocalId,
    /// True when the predecessor state at this point is `MaybeMoved`.
    pub conditional: bool,
}

/// Record of what a `LeaveScope` at `(block, op_index)` releases.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) struct ScopeCleanup {
    pub block: BlockId,
    pub op_index: usize,
    pub scope_depth: u32,
    /// Ordered last-declared first (reverse declaration order).
    pub releases: Vec<PlannedRelease>,
}

/// Result of a successful resource analysis.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) struct ResourceFacts {
    /// Entry resource state of each block (`None` if unreachable).
    pub in_states: Vec<Option<Vec<ResState>>>,
    /// State after each reachable block's ops (`None` if unreachable).
    pub out_states: Vec<Option<Vec<ResState>>>,
    /// Cleanup plan for every `LeaveScope` operation in reachable blocks.
    pub cleanups: Vec<ScopeCleanup>,
    /// Number of worklist transfers executed (for convergence tests).
    pub rounds: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    res: Vec<ResState>,
    loans: BTreeMap<u32, (LocalId, LoanKind, Location)>,
}

impl State {
    fn initial(graph: &ResourceGraph) -> Self {
        let res = graph
            .locals
            .iter()
            .map(|l| {
                if l.class == ValueClass::Owner {
                    ResState::Uninit
                } else {
                    ResState::Live
                }
            })
            .collect();
        Self {
            res,
            loans: BTreeMap::new(),
        }
    }

    fn join_from(&mut self, other: &Self) {
        for (dst, src) in self.res.iter_mut().zip(&other.res) {
            *dst = dst.join(*src);
        }
        // Loans active on one path only are dropped when merging into an
        // already-seen state unless they are exclusive on either side (an
        // exclusive loan on a predecessor must still guard its root on the
        // merged path until its scope ends). Shared loans surviving on all
        // predecessors remain.
        let mut incoming_ids: Vec<u32> = self.loans.keys().copied().collect();
        incoming_ids.extend(other.loans.keys().copied());
        incoming_ids.sort_unstable();
        incoming_ids.dedup();
        let mut merged = BTreeMap::new();
        for id in incoming_ids {
            let a = self.loans.get(&id);
            let b = other.loans.get(&id);
            if let (Some(&(ra, ka, la)), Some(&(rb, kb, _))) = (a, b) {
                if ra == rb && ka == kb {
                    merged.insert(id, (ra, ka, la));
                }
            } else if let Some(&(r, LoanKind::Exclusive, l)) = a {
                merged.insert(id, (r, LoanKind::Exclusive, l));
            } else if let Some(&(r, LoanKind::Exclusive, l)) = b {
                merged.insert(id, (r, LoanKind::Exclusive, l));
            }
        }
        self.loans = merged;
    }
}

fn conflicts(a: LoanKind, b: LoanKind) -> bool {
    !(a == LoanKind::Shared && b == LoanKind::Shared)
}

struct TransferCtx<'a> {
    graph: &'a ResourceGraph,
    last_move: Vec<Option<Location>>,
    cleanups: Vec<ScopeCleanup>,
}

impl<'a> TransferCtx<'a> {
    fn local(&self, id: LocalId) -> &'a LocalInfo {
        &self.graph.locals[id as usize]
    }

    fn check_live(
        &self,
        state: &State,
        id: LocalId,
        location: Location,
    ) -> Result<(), ResourceError> {
        if id as usize >= state.res.len() {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::UseBeforeInit { local: id },
            });
        }
        match state.res[id as usize] {
            ResState::Live => Ok(()),
            ResState::Uninit => Err(ResourceError {
                location,
                kind: ResourceErrorKind::UseBeforeInit { local: id },
            }),
            other => Err(ResourceError {
                location,
                kind: ResourceErrorKind::UseAfterMove {
                    local: id,
                    state: other,
                    prior_move: self.last_move[id as usize],
                },
            }),
        }
    }

    fn check_no_loan(
        &self,
        state: &State,
        root: LocalId,
        location: Location,
    ) -> Result<(), ResourceError> {
        if let Some((_, (_, kind, origin))) = state.loans.iter().find(|(_, (r, _, _))| *r == root) {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::MoveDuringLoan {
                    local: root,
                    loan_kind: *kind,
                    loan_origin: *origin,
                },
            });
        }
        Ok(())
    }

    fn check_loan_compat(
        &self,
        state: &State,
        root: LocalId,
        kind: LoanKind,
        location: Location,
    ) -> Result<(), ResourceError> {
        for (r, existing_kind, origin) in state.loans.values() {
            if *r == root && conflicts(kind, *existing_kind) {
                return Err(ResourceError {
                    location,
                    kind: ResourceErrorKind::LoanConflict {
                        root,
                        new_kind: kind,
                        existing_kind: *existing_kind,
                        existing_origin: *origin,
                    },
                });
            }
        }
        Ok(())
    }

    fn move_local(
        &mut self,
        state: &mut State,
        root: LocalId,
        location: Location,
    ) -> Result<(), ResourceError> {
        if root as usize >= self.graph.locals.len() {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::UseBeforeInit { local: root },
            });
        }
        let info = self.local(root);
        if info.class != ValueClass::Owner || (info.parameter && info.mode != ParamMode::Take) {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::InvalidMove {
                    local: root,
                    borrowed_param: info.parameter,
                },
            });
        }
        self.check_live(state, root, location)?;
        self.check_no_loan(state, root, location)?;
        state.res[root as usize] = ResState::Moved;
        self.last_move[root as usize] = Some(location);
        Ok(())
    }

    fn apply_op(
        &mut self,
        state: &mut State,
        op: &ResourceOp,
        block: BlockId,
        op_index: usize,
        record_cleanup: bool,
    ) -> Result<(), ResourceError> {
        match op {
            ResourceOp::Eval { .. } | ResourceOp::DropTemp { .. } => Ok(()),
            ResourceOp::Declare {
                local, from_move, ..
            } => self.op_declare(state, *local, *from_move),
            ResourceOp::Read {
                place,
                loan_kind,
                location,
            } => self.op_read(state, place, *loan_kind, *location),
            ResourceOp::Move { root, location } | ResourceOp::MoveToReturn { root, location } => {
                self.move_local(state, *root, *location)
            }
            ResourceOp::StartLoan {
                loan_id,
                root,
                kind,
                location,
            } => self.op_start_loan(state, *loan_id, *root, *kind, *location),
            ResourceOp::EndLoans { loan_ids } => {
                for id in loan_ids {
                    state.loans.remove(id);
                }
                Ok(())
            }
            ResourceOp::Assign {
                local,
                from_move,
                location,
            } => self.op_assign(state, *local, *from_move, *location),
            ResourceOp::LeaveScope { scope_depth } => {
                self.op_leave_scope(state, *scope_depth, block, op_index, record_cleanup);
                Ok(())
            }
        }
    }

    fn op_declare(
        &mut self,
        state: &mut State,
        local: LocalId,
        from_move: Option<LocalId>,
    ) -> Result<(), ResourceError> {
        if local as usize >= self.graph.locals.len() {
            let fallback = self
                .graph
                .locals
                .first()
                .map_or_else(Location::start, |l| l.name_loc);
            return Err(ResourceError {
                location: fallback,
                kind: ResourceErrorKind::UseBeforeInit { local },
            });
        }
        if let Some(src) = from_move {
            self.move_local(state, src, self.local(local).name_loc)?;
        }
        state.res[local as usize] = ResState::Live;
        Ok(())
    }

    fn op_read(
        &self,
        state: &State,
        place: &PlacePath,
        loan_kind: Option<LoanKind>,
        location: Location,
    ) -> Result<(), ResourceError> {
        self.check_live(state, place.root, location)?;
        if let Some(kind) = loan_kind {
            self.check_loan_compat(state, place.root, kind, location)?;
        }
        Ok(())
    }

    fn op_start_loan(
        &mut self,
        state: &mut State,
        loan_id: u32,
        root: LocalId,
        kind: LoanKind,
        location: Location,
    ) -> Result<(), ResourceError> {
        self.check_live(state, root, location)?;
        self.check_loan_compat(state, root, kind, location)?;
        state.loans.insert(loan_id, (root, kind, location));
        Ok(())
    }

    fn op_assign(
        &mut self,
        state: &mut State,
        local: LocalId,
        from_move: Option<LocalId>,
        location: Location,
    ) -> Result<(), ResourceError> {
        if local as usize >= self.graph.locals.len() {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::UseBeforeInit { local },
            });
        }
        let info = self.local(local);
        if !info.mutable {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::AssignImmutable { local },
            });
        }
        self.check_no_loan(state, local, location)?;
        if from_move.is_some_and(|src| src == local) {
            return Err(ResourceError {
                location,
                kind: ResourceErrorKind::InvalidMove {
                    local,
                    borrowed_param: false,
                },
            });
        }
        if let Some(src) = from_move {
            self.move_local(state, src, location)?;
        }
        state.res[local as usize] = ResState::Live;
        Ok(())
    }

    fn op_leave_scope(
        &mut self,
        state: &mut State,
        scope_depth: u32,
        block: BlockId,
        op_index: usize,
        record_cleanup: bool,
    ) {
        let mut in_scope: Vec<&LocalInfo> = self
            .graph
            .locals
            .iter()
            .filter(|l| l.scope_depth == scope_depth && l.callee_owns())
            .collect();
        in_scope.sort_by_key(|l| std::cmp::Reverse(l.ordinal));
        let mut releases = Vec::new();
        for info in in_scope {
            match state.res[info.id as usize] {
                ResState::Live => {
                    releases.push(PlannedRelease {
                        local: info.id,
                        conditional: false,
                    });
                    state.res[info.id as usize] = ResState::Uninit;
                }
                ResState::MaybeMoved => {
                    releases.push(PlannedRelease {
                        local: info.id,
                        conditional: true,
                    });
                    state.res[info.id as usize] = ResState::Uninit;
                }
                ResState::Moved | ResState::Uninit => {}
            }
        }
        if record_cleanup {
            self.cleanups.push(ScopeCleanup {
                block,
                op_index,
                scope_depth,
                releases,
            });
        }
    }
}

fn successors(term: &Terminator) -> Vec<BlockId> {
    match term {
        Terminator::Goto(edges) => edges.iter().map(|(s, _)| *s).collect(),
        Terminator::Branch { t, f } => vec![*t, *f],
        Terminator::Return => Vec::new(),
    }
}

/// Runs forward fixed-point resource analysis on `graph`.
///
/// Iterates in deterministic block-index order inside worklist batches so
/// the first reported error is stable across runs. Loop headers converge on
/// the finite `ResState` lattice.
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) fn analyze_graph(graph: &ResourceGraph) -> Result<ResourceFacts, ResourceError> {
    let n = graph.blocks.len();
    let mut entries: Vec<Option<State>> = vec![None; n];
    let mut move_sites: Vec<Vec<Option<Location>>> = vec![vec![None; graph.locals.len()]; n];
    let mut out_res: Vec<Option<Vec<ResState>>> = vec![None; n];
    entries[graph.entry] = Some(State::initial(graph));

    let mut changed = true;
    let mut rounds = 0usize;
    while changed {
        changed = false;
        for bid in 0..n {
            let Some(entry) = entries[bid].clone() else {
                continue;
            };
            let mut state = entry;
            let mut ctx = TransferCtx {
                graph,
                last_move: move_sites[bid].clone(),
                cleanups: Vec::new(),
            };
            for (op_index, op) in graph.blocks[bid].ops.iter().enumerate() {
                ctx.apply_op(&mut state, op, bid, op_index, false)?;
                match op {
                    ResourceOp::Move { root, location }
                    | ResourceOp::MoveToReturn { root, location } => {
                        ctx.last_move[*root as usize] = Some(*location);
                    }
                    ResourceOp::Declare {
                        from_move: Some(src),
                        ..
                    } => {
                        ctx.last_move[*src as usize] = Some(ctx.local(*src).name_loc);
                    }
                    _ => {}
                }
            }
            out_res[bid] = Some(state.res.clone());
            for succ in successors(&graph.blocks[bid].term) {
                if succ >= n {
                    return Err(ResourceError {
                        location: Location::start(),
                        kind: ResourceErrorKind::UseBeforeInit { local: u32::MAX },
                    });
                }
                for (slot, site) in move_sites[succ].iter_mut().zip(&ctx.last_move) {
                    if site.is_some() {
                        *slot = *site;
                    }
                }
                match &mut entries[succ] {
                    None => {
                        entries[succ] = Some(state.clone());
                        changed = true;
                    }
                    Some(existing) => {
                        let before = existing.clone();
                        existing.join_from(&state);
                        if *existing != before {
                            changed = true;
                        }
                    }
                }
            }
        }
        rounds += 1;
    }

    // Record scope cleanups from fixed-point entry states (reachable only).
    let mut cleanups = Vec::new();
    for (bid, block) in graph.blocks.iter().enumerate() {
        let Some(entry) = &entries[bid] else {
            continue;
        };
        let mut state = entry.clone();
        let mut ctx = TransferCtx {
            graph,
            last_move: vec![None; graph.locals.len()],
            cleanups: Vec::new(),
        };
        for (op_index, op) in block.ops.iter().enumerate() {
            ctx.apply_op(&mut state, op, bid, op_index, true)?;
        }
        cleanups.extend(ctx.cleanups);
    }

    Ok(ResourceFacts {
        in_states: entries
            .iter()
            .map(|e| e.as_ref().map(|s| s.res.clone()))
            .collect(),
        out_states: out_res,
        cleanups,
        rounds,
    })
}

/// Place-path helper for later passes and tests: moving one field out of an
/// aggregate is a partial move, which is rejected.
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) fn check_projection_move(
    place: PlacePath,
    location: Location,
) -> Result<(), ResourceError> {
    if let Some(field) = place.field {
        return Err(ResourceError {
            location,
            kind: ResourceErrorKind::PartialMove {
                root: place.root,
                field,
            },
        });
    }
    Ok(())
}
