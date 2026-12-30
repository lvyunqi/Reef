//! Independent cleanup and resource verifier (step 07).
//!
//! Verifies a [`ResourceGraph`] together with the cleanup plans recorded by
//! [`super::analyze::analyze_graph`] without trusting the analyzer's
//! per-operation transitions (`docs/design/m2/compiler.md`):
//!
//! - every placed local's `ValueClass` matches its `HType` and layouts have
//!   consistent offsets, 8-byte alignment and bounded sizes;
//! - every block's terminator has valid successors and block ids match;
//! - each `LeaveScope` release list equals the exact still-live owners in
//!   that scope in reverse declaration order (`ordinal` desc), with
//!   `conditional` set iff a binding is `MaybeMoved`;
//! - after every `LeaveScope`, no owner declared in that scope remains
//!   `Live` or `MaybeMoved` on that path;
//! - reaching a `Terminator::Return` never carries a live or maybe-moved
//!   `callee_owns()` owner (every return path cleaned up or transferred).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::hir::HType;

use super::analyze::{PlannedRelease, ResourceFacts};
use super::model::{LocalInfo, ResState, ResourceGraph, ResourceOp, Terminator, ValueClass};

/// Failure raised by the independent verifier.
#[derive(Debug, Clone, PartialEq, Eq)]
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) enum VerifyError {
    /// A local's declared `ValueClass` disagrees with its `HType`.
    ClassMismatch {
        local: u32,
        ty: HType,
        class: ValueClass,
    },
    /// A record or variant layout has inconsistent offsets or size.
    LayoutMismatch {
        ty_name: &'static str,
        detail: String,
    },
    /// A block terminator jumps to a nonexistent block or has no successors.
    BadTerminator { block: usize, detail: String },
    /// Cleanup plan for a `LeaveScope` does not match expected releases.
    CleanupMismatch {
        block: usize,
        op_index: usize,
        expected: Vec<PlannedRelease>,
        found: Vec<PlannedRelease>,
    },
    /// A local in the exited scope remains `Live` or `MaybeMoved` after exit.
    OwnerNotReleased {
        local: u32,
        state: ResState,
        block: usize,
    },
    /// A function return path still holds a live or maybe-moved owned local.
    ReturnLeaksOwner {
        local: u32,
        state: ResState,
        block: usize,
    },
    /// `LeaveScope` recorded a release for a local outside that scope.
    OutOfScopeRelease { local: u32, scope_depth: u32 },
    /// A reported entry or exit resource state disagrees with the states
    /// independently propagated along control-flow edges from the graph's
    /// initial state.
    StateMismatch { block: usize, detail: String },
}

/// Verifies layout consistency of `HType` (recursively).
// Internal while step 07 exposes no heap source syntax.
#[allow(dead_code)]
pub(crate) fn verify_type_layout(ty: HType) -> Result<(), VerifyError> {
    std::thread_local! {
        static LAYOUT_OK_CACHE: std::cell::RefCell<HashSet<HType>> =
            std::cell::RefCell::new(HashSet::new());
    }
    if LAYOUT_OK_CACHE.with(|c| c.borrow().contains(&ty)) {
        return Ok(());
    }
    let res = verify_type_layout_inner(ty);
    if res.is_ok() {
        LAYOUT_OK_CACHE.with(|c| {
            c.borrow_mut().insert(ty);
        });
    }
    res
}

fn verify_type_layout_inner(ty: HType) -> Result<(), VerifyError> {
    match ty {
        HType::Int | HType::Bool | HType::Unit => Ok(()),
        HType::Record(record) => {
            let mut expected_offset = 0u32;
            let mut names = HashSet::new();
            for field in record.fields {
                if !names.insert(field.name) || field.offset != expected_offset {
                    return Err(VerifyError::LayoutMismatch {
                        ty_name: record.name,
                        detail: format!(
                            "field `{}` offset {} != expected {}",
                            field.name, field.offset, expected_offset
                        ),
                    });
                }
                verify_type_layout(field.ty)?;
                expected_offset = expected_offset.saturating_add(inline_size(field.ty));
            }
            if record.align != 8 || record.size != expected_offset || record.size > 65536 {
                return Err(VerifyError::LayoutMismatch {
                    ty_name: record.name,
                    detail: format!(
                        "record size {} align {} != expected size {}",
                        record.size, record.align, expected_offset
                    ),
                });
            }
            Ok(())
        }
        HType::Variant(variant) => {
            let mut payload_max = 0u32;
            for (index, case) in variant.cases.iter().enumerate() {
                if case.tag != index as u32 {
                    return Err(VerifyError::LayoutMismatch {
                        ty_name: variant.name,
                        detail: format!("case `{}` tag {} != {}", case.name, case.tag, index),
                    });
                }
                if let Some(pt) = case.payload {
                    verify_type_layout(pt)?;
                    payload_max = payload_max.max(inline_size(pt));
                }
            }
            let payload_aligned = payload_max.div_ceil(8) * 8;
            let expected = 8 + payload_aligned;
            if variant.align != 8 || variant.size != expected || expected > 65536 {
                return Err(VerifyError::LayoutMismatch {
                    ty_name: variant.name,
                    detail: format!(
                        "variant size {} align {} != expected {}",
                        variant.size, variant.align, expected
                    ),
                });
            }
            Ok(())
        }
    }
}

fn inline_size(ty: HType) -> u32 {
    match ty {
        HType::Int | HType::Bool => 8,
        HType::Unit => 0,
        HType::Record(r) => r.size,
        HType::Variant(v) => v.size,
    }
}

fn simulate_block(
    graph: &ResourceGraph,
    bid: usize,
    in_res: &[ResState],
    cleanup_map: &HashMap<(usize, usize), Vec<PlannedRelease>>,
) -> Result<Vec<ResState>, VerifyError> {
    let mut state = in_res.to_vec();
    for (op_index, op) in graph.blocks[bid].ops.iter().enumerate() {
        match op {
            ResourceOp::Declare {
                local, from_move, ..
            } => {
                if let Some(src) = from_move {
                    state[*src as usize] = ResState::Moved;
                }
                state[*local as usize] = ResState::Live;
            }
            ResourceOp::Move { root, .. } | ResourceOp::MoveToReturn { root, .. } => {
                state[*root as usize] = ResState::Moved;
            }
            ResourceOp::Assign {
                local, from_move, ..
            } => {
                if let Some(src) = from_move {
                    state[*src as usize] = ResState::Moved;
                }
                state[*local as usize] = ResState::Live;
            }
            ResourceOp::LeaveScope { scope_depth } => {
                let mut expected: Vec<PlannedRelease> = Vec::new();
                let mut members: Vec<&LocalInfo> = graph
                    .locals
                    .iter()
                    .filter(|l| l.scope_depth == *scope_depth && l.callee_owns())
                    .collect();
                members.sort_by_key(|l| std::cmp::Reverse(l.ordinal));
                for info in members {
                    match state[info.id as usize] {
                        ResState::Live => expected.push(PlannedRelease {
                            local: info.id,
                            conditional: false,
                        }),
                        ResState::MaybeMoved => expected.push(PlannedRelease {
                            local: info.id,
                            conditional: true,
                        }),
                        ResState::Uninit | ResState::Moved => {}
                    }
                }
                let found = cleanup_map
                    .get(&(bid, op_index))
                    .cloned()
                    .unwrap_or_default();
                for rel in &found {
                    let info = &graph.locals[rel.local as usize];
                    if info.scope_depth != *scope_depth || !info.callee_owns() {
                        return Err(VerifyError::OutOfScopeRelease {
                            local: rel.local,
                            scope_depth: *scope_depth,
                        });
                    }
                }
                if found != expected {
                    return Err(VerifyError::CleanupMismatch {
                        block: bid,
                        op_index,
                        expected,
                        found,
                    });
                }
                for rel in &found {
                    state[rel.local as usize] = ResState::Uninit;
                }
                for info in graph
                    .locals
                    .iter()
                    .filter(|l| l.scope_depth == *scope_depth && l.callee_owns())
                {
                    if matches!(
                        state[info.id as usize],
                        ResState::Live | ResState::MaybeMoved
                    ) {
                        return Err(VerifyError::OwnerNotReleased {
                            local: info.id,
                            state: state[info.id as usize],
                            block: bid,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    Ok(state)
}

/// Simulates one block's resource-state transitions independently of the
/// analyzer (no loan tracking needed for owner liveness, and no trust placed
/// in the analyzer's `in_states`). Returns `None` only if an op references an
/// invalid local index.
fn simulate_res_only(
    graph: &ResourceGraph,
    bid: usize,
    in_res: &[ResState],
) -> Option<Vec<ResState>> {
    let mut state = in_res.to_vec();
    for op in &graph.blocks[bid].ops {
        match op {
            ResourceOp::Declare {
                local, from_move, ..
            } => {
                let src_ok = match from_move {
                    Some(src) => {
                        let slot = state.get_mut(*src as usize)?;
                        *slot = ResState::Moved;
                        true
                    }
                    None => true,
                };
                if !src_ok {
                    return None;
                }
                *state.get_mut(*local as usize)? = ResState::Live;
            }
            ResourceOp::Move { root, .. } | ResourceOp::MoveToReturn { root, .. } => {
                *state.get_mut(*root as usize)? = ResState::Moved;
            }
            ResourceOp::Assign {
                local, from_move, ..
            } => {
                if let Some(src) = from_move {
                    *state.get_mut(*src as usize)? = ResState::Moved;
                }
                *state.get_mut(*local as usize)? = ResState::Live;
            }
            ResourceOp::LeaveScope { scope_depth } => {
                for local in &graph.locals {
                    if local.scope_depth == *scope_depth && local.callee_owns() {
                        let slot = &mut state[local.id as usize];
                        if matches!(*slot, ResState::Live | ResState::MaybeMoved) {
                            *slot = ResState::Uninit;
                        }
                    }
                }
            }
            ResourceOp::Eval { .. }
            | ResourceOp::Read { .. }
            | ResourceOp::StartLoan { .. }
            | ResourceOp::EndLoans { .. }
            | ResourceOp::DropTemp { .. } => {}
        }
    }
    Some(state)
}

fn join_res(a: &mut [ResState], b: &[ResState]) -> bool {
    let mut changed = false;
    for (dst, src) in a.iter_mut().zip(b.iter()) {
        let joined = dst.join(*src);
        if joined != *dst {
            *dst = joined;
            changed = true;
        }
    }
    changed
}

/// Independently computes the least fixed point of owner states from the
/// graph's initial entry state, never reading `facts.in_states` or
/// `facts.out_states`.
struct IndependentStates {
    in_states: Vec<Option<Vec<ResState>>>,
    out_states: Vec<Option<Vec<ResState>>>,
}

fn compute_expected_states(graph: &ResourceGraph) -> Result<IndependentStates, VerifyError> {
    let n = graph.blocks.len();
    let mut in_st: Vec<Option<Vec<ResState>>> = vec![None; n];
    let mut out_st: Vec<Option<Vec<ResState>>> = vec![None; n];
    if graph.entry >= n {
        return Err(VerifyError::BadTerminator {
            block: graph.entry,
            detail: "entry block out of range".to_string(),
        });
    }
    // Mirror the analyzer's initial state: owner locals start Uninit, Copy locals Live.
    let init_vec: Vec<ResState> = graph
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
    in_st[graph.entry] = Some(init_vec);

    let mut worklist = std::collections::BTreeSet::from([graph.entry]);
    while !worklist.is_empty() {
        let batch: Vec<usize> = worklist.iter().copied().collect();
        worklist.clear();
        for bid in batch {
            let Some(entry) = in_st[bid].clone() else {
                continue;
            };
            let Some(exit) = simulate_res_only(graph, bid, &entry) else {
                return Err(VerifyError::StateMismatch {
                    block: bid,
                    detail: "block op references an out-of-range local".to_string(),
                });
            };
            out_st[bid] = Some(exit.clone());
            let succs: Vec<usize> = match &graph.blocks[bid].term {
                Terminator::Goto(edges) => edges.iter().map(|(s, _)| *s).collect(),
                Terminator::Branch { t, f } => vec![*t, *f],
                Terminator::Return => Vec::new(),
            };
            for s in succs {
                if s >= n {
                    return Err(VerifyError::BadTerminator {
                        block: bid,
                        detail: format!("successor {s} out of range"),
                    });
                }
                match &mut in_st[s] {
                    None => {
                        in_st[s] = Some(exit.clone());
                        worklist.insert(s);
                    }
                    Some(existing) => {
                        if join_res(existing, &exit) {
                            worklist.insert(s);
                        }
                    }
                }
            }
        }
    }
    Ok(IndependentStates {
        in_states: in_st,
        out_states: out_st,
    })
}

pub(crate) fn verify_resource_plan(
    graph: &ResourceGraph,
    facts: &ResourceFacts,
) -> Result<(), VerifyError> {
    verify_locals_and_layouts(graph)?;
    verify_terminators(graph)?;

    // Independently propagate states along control-flow edges from the graph
    // itself, then require the analyzer's reported entry/exit states to equal
    // that independent fixed point.
    let IndependentStates {
        in_states: expected_in,
        out_states: expected_out,
    } = compute_expected_states(graph)?;
    if facts.in_states.len() != graph.blocks.len() || facts.out_states.len() != graph.blocks.len() {
        return Err(VerifyError::StateMismatch {
            block: 0,
            detail: "in_states/out_states length does not match block count".to_string(),
        });
    }
    for bid in 0..graph.blocks.len() {
        if facts.in_states[bid] != expected_in[bid] {
            return Err(VerifyError::StateMismatch {
                block: bid,
                detail: format!(
                    "in_states {:?} != expected {:?}",
                    facts.in_states[bid], expected_in[bid]
                ),
            });
        }
        if facts.out_states[bid] != expected_out[bid] {
            return Err(VerifyError::StateMismatch {
                block: bid,
                detail: format!(
                    "out_states {:?} != expected {:?}",
                    facts.out_states[bid], expected_out[bid]
                ),
            });
        }
    }

    let mut cleanup_map: HashMap<(usize, usize), Vec<PlannedRelease>> = HashMap::new();
    for c in &facts.cleanups {
        cleanup_map.insert((c.block, c.op_index), c.releases.clone());
    }

    for (bid, block) in graph.blocks.iter().enumerate() {
        let Some(in_res) = expected_in[bid].as_deref() else {
            // Unreachable block must not carry cleanup entries.
            if facts.cleanups.iter().any(|c| c.block == bid) {
                return Err(VerifyError::StateMismatch {
                    block: bid,
                    detail: "unreachable block has cleanup entries".to_string(),
                });
            }
            continue;
        };
        let state = simulate_block(graph, bid, in_res, &cleanup_map)?;
        if matches!(block.term, Terminator::Return) {
            for local in &graph.locals {
                if local.callee_owns()
                    && matches!(
                        state[local.id as usize],
                        ResState::Live | ResState::MaybeMoved
                    )
                {
                    return Err(VerifyError::ReturnLeaksOwner {
                        local: local.id,
                        state: state[local.id as usize],
                        block: bid,
                    });
                }
            }
        }
    }

    verify_reachability(graph, facts)
}

fn verify_locals_and_layouts(graph: &ResourceGraph) -> Result<(), VerifyError> {
    for local in &graph.locals {
        // Scalar and unit types are always Copy; record and variant handles
        // may carry ownership (`ValueClass::Owner` in tests and once heap
        // payloads land). `ValueClass::View` has no storable local place.
        let scalar_must_copy = matches!(local.ty, HType::Int | HType::Bool | HType::Unit)
            && local.class != ValueClass::Copy;
        if scalar_must_copy || local.class == ValueClass::View {
            return Err(VerifyError::ClassMismatch {
                local: local.id,
                ty: local.ty,
                class: local.class,
            });
        }
        verify_type_layout(local.ty)?;
    }
    Ok(())
}

fn verify_terminators(graph: &ResourceGraph) -> Result<(), VerifyError> {
    if graph.entry >= graph.blocks.len() {
        return Err(VerifyError::BadTerminator {
            block: graph.entry,
            detail: "entry block out of range".to_string(),
        });
    }
    for (bid, block) in graph.blocks.iter().enumerate() {
        if block.id != bid {
            return Err(VerifyError::BadTerminator {
                block: bid,
                detail: format!("block id {} does not match index {bid}", block.id),
            });
        }
        match &block.term {
            Terminator::Goto(edges) => {
                if edges.is_empty() {
                    return Err(VerifyError::BadTerminator {
                        block: bid,
                        detail: "Goto with no successors".to_string(),
                    });
                }
                for (succ, _) in edges {
                    if *succ >= graph.blocks.len() {
                        return Err(VerifyError::BadTerminator {
                            block: bid,
                            detail: format!("successor {succ} out of range"),
                        });
                    }
                }
            }
            Terminator::Branch { t, f } => {
                if *t >= graph.blocks.len() || *f >= graph.blocks.len() {
                    return Err(VerifyError::BadTerminator {
                        block: bid,
                        detail: format!("invalid branch targets t={t} f={f}"),
                    });
                }
            }
            Terminator::Return => {}
        }
    }
    Ok(())
}

fn verify_reachability(graph: &ResourceGraph, facts: &ResourceFacts) -> Result<(), VerifyError> {
    let mut reachable = vec![false; graph.blocks.len()];
    let mut q = VecDeque::from([graph.entry]);
    reachable[graph.entry] = true;
    while let Some(b) = q.pop_front() {
        let succs: Vec<usize> = match &graph.blocks[b].term {
            Terminator::Goto(edges) => edges.iter().map(|(s, _)| *s).collect(),
            Terminator::Branch { t, f } => vec![*t, *f],
            Terminator::Return => Vec::new(),
        };
        for s in succs {
            if !reachable[s] {
                reachable[s] = true;
                q.push_back(s);
            }
        }
    }
    for (bid, &is_reach) in reachable.iter().enumerate() {
        if facts.in_states[bid].is_some() != is_reach {
            return Err(VerifyError::BadTerminator {
                block: bid,
                detail: "reachability mismatch with facts.in_states".to_string(),
            });
        }
    }
    Ok(())
}
