#![cfg(test)]
//! Test-only owner interpreter with observable releases (step 07).
//!
//! Before any heap API is exposed, resource analysis and cleanup plans are
//! validated by executing a [`ResourceGraph`] over simulated owner values.
//! Each owner value is a distinct `AllocId` allocated on a local or a fresh
//! temporary; every release is logged with its `AllocId` and sequence
//! number so tests can assert exact release counts, uniqueness and order.
//!
//! Execution never panics on resource misuse: violations are returned as
//! `RuntimeFault` and recorded in the trace, which lets negative tests pair
//! the verifier's static report with runtime behaviour.

use std::collections::{BTreeMap, VecDeque};

use super::analyze::ResourceFacts;
use super::model::{BlockId, LoanKind, LocalId, ResourceGraph, ResourceOp, Terminator};

/// Unique identifier of one simulated owner allocation.
pub(crate) type AllocId = u64;

/// One observable event emitted by the test-only owner interpreter.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OwnerEvent {
    Allocated {
        alloc: AllocId,
        local: Option<LocalId>,
    },
    Moved {
        alloc: AllocId,
        from: LocalId,
        to: LocalId,
    },
    Reassigned {
        local: LocalId,
        old_alloc: Option<AllocId>,
        new_alloc: AllocId,
    },
    Released {
        alloc: AllocId,
        local: Option<LocalId>,
        block: BlockId,
    },
    LoanStarted {
        loan_id: u32,
        root: LocalId,
        kind: LoanKind,
    },
    LoansEnded {
        count: usize,
    },
    Return {
        returned_alloc: Option<AllocId>,
        block: BlockId,
    },
}

/// Simulated execution failure (mirrors what would be UB or double-free).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RuntimeFault {
    UseOfMovedOrUninit { local: LocalId, block: BlockId },
    MoveWhileBorrowed { local: LocalId, block: BlockId },
    DoubleRelease { alloc: AllocId },
    LeakAtReturn { alloc: AllocId, local: LocalId },
    BorrowConflict { root: LocalId },
}

#[derive(Debug, Clone)]
pub(crate) struct TraceOutcome {
    pub events: Vec<OwnerEvent>,
    pub released_allocs: Vec<AllocId>,
    pub returned_alloc: Option<AllocId>,
    /// Allocations transferred out by explicit `Move` to a call/callee.
    pub moved_out_allocs: Vec<AllocId>,
    pub fault: Option<RuntimeFault>,
    pub total_allocated: usize,
    pub visited_blocks: Vec<BlockId>,
}

impl TraceOutcome {
    /// Every allocation created must be either released once locally,
    /// transferred out by `Move` once, or returned to the caller once
    /// (never twice, never leaked), unless a `RuntimeFault` stopped it.
    pub fn assert_balanced(&self) {
        if self.fault.is_some() {
            return;
        }
        let mut seen = std::collections::BTreeSet::new();
        for alloc in &self.released_allocs {
            assert!(
                seen.insert(*alloc),
                "allocation {alloc} released twice: {self:?}"
            );
        }
        if let Some(ret) = self.returned_alloc {
            assert!(
                seen.insert(ret),
                "returned allocation {ret} already released"
            );
        }
        for mv in &self.moved_out_allocs {
            assert!(
                seen.insert(*mv),
                "moved-out allocation {mv} duplicated: {self:?}"
            );
        }
        assert_eq!(
            seen.len(),
            self.total_allocated,
            "every allocation must be released, moved out or returned: {self:?}"
        );
    }
}

pub(crate) struct RunConfig {
    /// Sequence of booleans consumed by `Terminator::Branch` (true = `t`).
    pub branches: Vec<bool>,
    /// Maximum block steps before aborting an infinite loop.
    pub max_steps: usize,
    /// Initial `AllocId` counter.
    pub first_alloc: AllocId,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            branches: Vec::new(),
            max_steps: 10_000,
            first_alloc: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotValue {
    Uninit,
    Live(AllocId),
    Empty,
}

struct Interpreter<'a> {
    graph: &'a ResourceGraph,
    facts: &'a ResourceFacts,
    slots: Vec<SlotValue>,
    loans: BTreeMap<u32, (LocalId, LoanKind)>,
    branches: VecDeque<bool>,
    next_alloc: AllocId,
    total_allocated: usize,
    events: Vec<OwnerEvent>,
    released_allocs: Vec<AllocId>,
    released_set: std::collections::BTreeSet<AllocId>,
    returned_alloc: Option<AllocId>,
    moved_out_allocs: Vec<AllocId>,
    fault: Option<RuntimeFault>,
    visited: Vec<BlockId>,
}

impl<'a> Interpreter<'a> {
    fn new(graph: &'a ResourceGraph, facts: &'a ResourceFacts, config: &RunConfig) -> Self {
        let slots = graph
            .locals
            .iter()
            .map(|l| {
                if l.callee_owns() {
                    SlotValue::Uninit
                } else {
                    SlotValue::Live(0)
                }
            })
            .collect();
        Self {
            graph,
            facts,
            slots,
            loans: BTreeMap::new(),
            branches: config.branches.clone().into(),
            next_alloc: config.first_alloc,
            total_allocated: 0,
            events: Vec::new(),
            released_allocs: Vec::new(),
            released_set: std::collections::BTreeSet::new(),
            returned_alloc: None,
            moved_out_allocs: Vec::new(),
            fault: None,
            visited: Vec::new(),
        }
    }

    fn alloc_one(&mut self) -> AllocId {
        let id = self.next_alloc;
        self.next_alloc += 1;
        self.total_allocated += 1;
        self.events.push(OwnerEvent::Allocated {
            alloc: id,
            local: None,
        });
        id
    }

    fn release_alloc(&mut self, alloc: AllocId, local: Option<LocalId>, block: BlockId) -> bool {
        if !self.released_set.insert(alloc) {
            self.fault = Some(RuntimeFault::DoubleRelease { alloc });
            return false;
        }
        self.released_allocs.push(alloc);
        self.events.push(OwnerEvent::Released {
            alloc,
            local,
            block,
        });
        true
    }

    fn fail_use(&mut self, local: LocalId, block: BlockId) {
        self.fault = Some(RuntimeFault::UseOfMovedOrUninit { local, block });
    }

    fn live_owner_slot(&self, local: LocalId) -> Option<AllocId> {
        match self.slots[local as usize] {
            SlotValue::Live(a) if a != 0 => Some(a),
            _ => None,
        }
    }

    fn apply_op(&mut self, op: &ResourceOp, block: BlockId, op_index: usize) {
        if self.fault.is_some() {
            return;
        }
        match op {
            ResourceOp::Eval { .. } | ResourceOp::DropTemp { .. } => {}
            ResourceOp::Declare {
                local, from_move, ..
            } => self.op_declare(*local, *from_move, block),
            ResourceOp::Read { place, .. } => {
                if self.graph.locals[place.root as usize].callee_owns()
                    && self.live_owner_slot(place.root).is_none()
                {
                    self.fail_use(place.root, block);
                }
            }
            ResourceOp::Move { root, .. } | ResourceOp::MoveToReturn { root, .. } => {
                self.op_move(*root, matches!(op, ResourceOp::MoveToReturn { .. }), block);
            }
            ResourceOp::StartLoan {
                loan_id,
                root,
                kind,
                ..
            } => self.op_start_loan(*loan_id, *root, *kind),
            ResourceOp::EndLoans { loan_ids } => {
                for id in loan_ids {
                    self.loans.remove(id);
                }
                self.events.push(OwnerEvent::LoansEnded {
                    count: loan_ids.len(),
                });
            }
            ResourceOp::Assign {
                local, from_move, ..
            } => self.op_assign(*local, *from_move, block),
            ResourceOp::LeaveScope { scope_depth } => {
                self.op_leave_scope(*scope_depth, block, op_index);
            }
        }
    }

    fn op_declare(&mut self, local: LocalId, from_move: Option<LocalId>, block: BlockId) {
        if !self.graph.locals[local as usize].callee_owns() {
            self.slots[local as usize] = SlotValue::Live(0);
            return;
        }
        if let Some(src) = from_move {
            let Some(src_alloc) = self.live_owner_slot(src) else {
                self.fail_use(src, block);
                return;
            };
            if self.loans.values().any(|(r, _)| *r == src) {
                self.fault = Some(RuntimeFault::MoveWhileBorrowed { local: src, block });
                return;
            }
            self.slots[src as usize] = SlotValue::Empty;
            self.slots[local as usize] = SlotValue::Live(src_alloc);
            self.events.push(OwnerEvent::Moved {
                alloc: src_alloc,
                from: src,
                to: local,
            });
        } else {
            let id = self.alloc_one();
            self.slots[local as usize] = SlotValue::Live(id);
        }
    }

    fn op_move(&mut self, root: LocalId, to_return: bool, block: BlockId) {
        let Some(alloc) = self.live_owner_slot(root) else {
            self.fail_use(root, block);
            return;
        };
        if self.loans.values().any(|(r, _)| *r == root) {
            self.fault = Some(RuntimeFault::MoveWhileBorrowed { local: root, block });
            return;
        }
        self.slots[root as usize] = SlotValue::Empty;
        if to_return {
            if self.returned_alloc.replace(alloc).is_some() {
                self.fault = Some(RuntimeFault::LeakAtReturn { alloc, local: root });
            }
        } else {
            self.moved_out_allocs.push(alloc);
        }
    }

    fn op_start_loan(&mut self, loan_id: u32, root: LocalId, kind: LoanKind) {
        for (r, ek) in self.loans.values() {
            if *r == root && !(*ek == LoanKind::Shared && kind == LoanKind::Shared) {
                self.fault = Some(RuntimeFault::BorrowConflict { root });
                return;
            }
        }
        self.loans.insert(loan_id, (root, kind));
        self.events.push(OwnerEvent::LoanStarted {
            loan_id,
            root,
            kind,
        });
    }

    fn op_assign(&mut self, local: LocalId, from_move: Option<LocalId>, block: BlockId) {
        if let SlotValue::Live(old) = self.slots[local as usize]
            && self.graph.locals[local as usize].callee_owns()
            && old != 0
            && !self.release_alloc(old, Some(local), block)
        {
            return;
        }
        if let Some(src) = from_move {
            let Some(src_alloc) = self.live_owner_slot(src) else {
                self.fail_use(src, block);
                return;
            };
            self.slots[src as usize] = SlotValue::Empty;
            self.slots[local as usize] = SlotValue::Live(src_alloc);
            self.events.push(OwnerEvent::Reassigned {
                local,
                old_alloc: None,
                new_alloc: src_alloc,
            });
        } else {
            let new_alloc = self.alloc_one();
            self.slots[local as usize] = SlotValue::Live(new_alloc);
            self.events.push(OwnerEvent::Reassigned {
                local,
                old_alloc: None,
                new_alloc,
            });
        }
    }

    fn op_leave_scope(&mut self, _scope_depth: u32, block: BlockId, op_index: usize) {
        let entry = self
            .facts
            .cleanups
            .iter()
            .find(|c| c.block == block && c.op_index == op_index);
        let release_ids: Vec<LocalId> = match entry {
            Some(plan) => plan.releases.iter().map(|r| r.local).collect(),
            None => Vec::new(),
        };
        for lid in release_ids {
            if let SlotValue::Live(alloc) = self.slots[lid as usize]
                && alloc != 0
                && !self.release_alloc(alloc, Some(lid), block)
            {
                return;
            }
            self.slots[lid as usize] = SlotValue::Uninit;
        }
    }

    fn check_no_leak_at_return(&mut self, block: BlockId) {
        for (idx, info) in self.graph.locals.iter().enumerate() {
            if info.callee_owns()
                && let SlotValue::Live(alloc) = self.slots[idx]
                && alloc != 0
            {
                self.fault = Some(RuntimeFault::LeakAtReturn {
                    alloc,
                    local: info.id,
                });
                return;
            }
        }
        self.events.push(OwnerEvent::Return {
            returned_alloc: self.returned_alloc,
            block,
        });
    }

    fn finish(self) -> TraceOutcome {
        TraceOutcome {
            events: self.events,
            released_allocs: self.released_allocs,
            returned_alloc: self.returned_alloc,
            moved_out_allocs: self.moved_out_allocs,
            fault: self.fault,
            total_allocated: self.total_allocated,
            visited_blocks: self.visited,
        }
    }
}

pub(crate) fn run_trace(
    graph: &ResourceGraph,
    facts: &ResourceFacts,
    config: &RunConfig,
) -> TraceOutcome {
    let mut interp = Interpreter::new(graph, facts, config);
    let mut visited: Vec<BlockId> = Vec::new();
    let mut cur = graph.entry;
    for _ in 0..config.max_steps {
        visited.push(cur);
        for (op_index, op) in graph.blocks[cur].ops.iter().enumerate() {
            interp.apply_op(op, cur, op_index);
            if interp.fault.is_some() {
                break;
            }
        }
        if interp.fault.is_some() {
            break;
        }
        match &graph.blocks[cur].term {
            Terminator::Return => {
                interp.check_no_leak_at_return(cur);
                break;
            }
            Terminator::Goto(edges) => {
                if let Some((next, _)) = edges.first() {
                    cur = *next;
                } else {
                    break;
                }
            }
            Terminator::Branch { t, f } => {
                let take_t = interp.branches.pop_front().unwrap_or(false);
                cur = if take_t { *t } else { *f };
            }
        }
    }
    interp.visited = visited;
    interp.finish()
}
