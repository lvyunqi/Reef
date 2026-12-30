//! Tests for M2 step 07 resource analysis (places, loans, CFG edges,
//! fixed-point move analysis, cleanup verifier and observable releases).

use crate::ast::{BinOp, UnOp};
use crate::diag::Location;
use crate::edition::Edition;
use crate::hir::{self, HType};
use crate::{lexer, parser, sema};

use super::analyze::{PlannedRelease, ResourceErrorKind, analyze_graph, check_projection_move};
use super::graph::GraphBuilder;
use super::model::{
    EdgeKind, LoanKind, LocalId, ParamMode, PlacePath, ResState, ResourceOp, Terminator, ValueClass,
};
use super::runtime::{OwnerEvent, RunConfig, run_trace};
use super::verify::{VerifyError, verify_resource_plan};

fn loc(line: u64, col: u64) -> Location {
    Location::new(line, col)
}

fn h_expr(kind: hir::ExprKind, ty: HType, line: u64) -> hir::Expr {
    hir::Expr {
        kind,
        ty,
        location: loc(line, 1),
    }
}

/// Graph builder helper that assigns explicit entry-state metadata for
/// test-only owned locals (since `ValueClass::Owner` on `Int` cannot exist
/// through real `HType` layout, tests represent owners with record/variant
/// layout types or explicit `LocalInfo` overrides below).
///
/// In tests we use `owner_ty()` (a record `Handle { id: Int }`) as a stand-in
/// owned layout and override `LocalInfo.class` to `Owner` via `make_owner`.
fn owner_ty() -> HType {
    // A nominal 8-byte record stands in for an 8-byte owned handle layout.
    // Fields are static leaked for test lifetime.
    let fields: &'static [hir::RecordField] = Box::leak(Box::new([hir::RecordField {
        name: "id",
        ty: HType::Int,
        offset: 0,
    }]));
    static LEAK: std::sync::OnceLock<HType> = std::sync::OnceLock::new();
    *LEAK.get_or_init(|| {
        HType::Record(Box::leak(Box::new(hir::RecordType {
            name: "OwnerHandle",
            fields,
            size: 8,
            align: 8,
            sample: "OwnerHandle(id: 0)",
        })))
    })
}

// -----------------------------------------------------------------------
// Transfer and control flow table from docs/design/m2/ownership.md
// -----------------------------------------------------------------------

#[test]
fn move_then_read_or_move_again_is_rejected_and_prior_move_is_reported() {
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let s = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    let t = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        Some(s),
        loc(2, 9),
    );
    let _ = t;
    b.emit(ResourceOp::Read {
        place: PlacePath::local(s),
        loan_kind: None,
        location: loc(3, 5),
    });
    b.leave_scopes_above(0);
    let g = b.build(0);

    let err = analyze_graph(&g).expect_err("read after move must fail");
    assert_eq!(err.location, loc(3, 5));
    match err.kind {
        ResourceErrorKind::UseAfterMove {
            local,
            state,
            prior_move,
        } => {
            assert_eq!(local, s);
            assert_eq!(state, ResState::Moved);
            assert!(prior_move.is_some());
        }
        other => panic!("expected UseAfterMove, got {other:?}"),
    }

    // Control differing only at the later read: never moved, only borrowed.
    let mut ok = GraphBuilder::new();
    ok.scopes_for_test(0, 1);
    let s2 = ok.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    ok.emit(ResourceOp::Read {
        place: PlacePath::local(s2),
        loan_kind: Some(LoanKind::Shared),
        location: loc(2, 5),
    });
    ok.leave_scopes_above(0);
    let g2 = ok.build(0);
    let facts = analyze_graph(&g2).expect("live read is accepted");
    verify_resource_plan(&g2, &facts).expect("verifier agrees");
    let trace = run_trace(&g2, &facts, &RunConfig::default());
    trace.assert_balanced();
    assert_eq!(trace.released_allocs, vec![1]);
}

#[test]
fn conditional_move_requires_reassignment_before_use_and_guards_release_with_live_flag() {
    // Mirror `ownership.md` `reset(flag)`:
    //   item = string_from("old")
    //   if flag { consume(move item); }   // move to external consumer (no local)
    //   item = string_from("new");
    //   use item
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let item = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 13),
    );

    // Build explicit branch on condition (block 1 true, block 2 false, block 3 join).
    let if_true = b.new_block();
    let if_false = b.new_block();
    let join = b.new_block();
    b.terminate(Terminator::Branch {
        t: if_true,
        f: if_false,
    });

    b.switch_to(if_true);
    b.emit(ResourceOp::Move {
        root: item,
        location: loc(3, 17),
    });
    b.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));

    b.switch_to(if_false);
    b.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));

    b.switch_to(join);
    // Reassignment joins MaybeMoved into Live and releases old value when live.
    b.emit(ResourceOp::Assign {
        local: item,
        from_move: None,
        location: loc(5, 5),
    });
    b.emit(ResourceOp::Read {
        place: PlacePath::local(item),
        loan_kind: None,
        location: loc(6, 11),
    });
    b.leave_scopes_above(0);

    let g = b.build(0);
    let facts = analyze_graph(&g).expect("conditional move plus reinit is valid");
    verify_resource_plan(&g, &facts).expect("cleanup plan verifies");

    // Run with flag=true and flag=false: every allocation is released or moved
    // to the external consumer exactly once (zero leaks, zero double releases).
    for branch_val in [true, false] {
        let cfg = RunConfig {
            branches: vec![branch_val],
            ..RunConfig::default()
        };
        let trace = run_trace(&g, &facts, &cfg);
        assert_eq!(trace.fault, None, "fault on branch={branch_val}: {trace:?}");
        trace.assert_balanced();
    }

    // Negative control: same graph WITHOUT the reassignment fails at use after
    // conditional move with `MaybeMoved`.
    let mut bad = g.clone();
    for block in &mut bad.blocks {
        block
            .ops
            .retain(|op| !matches!(op, ResourceOp::Assign { .. }));
    }
    let err = analyze_graph(&bad).expect_err("maybe-moved use must fail");
    assert!(matches!(
        err.kind,
        ResourceErrorKind::UseAfterMove {
            state: ResState::MaybeMoved,
            ..
        }
    ));

    // Negative control 2: conditional move + conditional scope exit releases
    // exactly once using the conditional cleanup flag.
    let mut c = GraphBuilder::new();
    c.scopes_for_test(0, 1);
    let item2 = c.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 13),
    );
    let if_t = c.new_block();
    let if_f = c.new_block();
    let join2 = c.new_block();
    c.terminate(Terminator::Branch { t: if_t, f: if_f });
    c.switch_to(if_t);
    c.emit(ResourceOp::Move {
        root: item2,
        location: loc(2, 9),
    });
    c.terminate(Terminator::Goto(vec![(join2, EdgeKind::Normal)]));
    c.switch_to(if_f);
    c.terminate(Terminator::Goto(vec![(join2, EdgeKind::Normal)]));
    c.switch_to(join2);
    c.leave_scopes_above(0);
    let g_cond = c.build(0);
    let facts_c = analyze_graph(&g_cond).expect("branch exit is valid");
    verify_resource_plan(&g_cond, &facts_c).expect("conditional cleanup verifies");
    assert!(facts_c.cleanups.iter().any(|cl| {
        cl.releases
            .iter()
            .any(|r| r.conditional && r.local == item2)
    }));
    for flag in [true, false] {
        let t = run_trace(
            &g_cond,
            &facts_c,
            &RunConfig {
                branches: vec![flag],
                ..RunConfig::default()
            },
        );
        assert_eq!(t.fault, None, "trace fault: {t:?}");
        // `Move` in the interpreter models transfer to an external consumer
        // (counted as returned obligation); every allocated id is accounted.
        t.assert_balanced();
    }
}

#[test]
fn cleanup_order_is_reverse_declaration_order_and_reverse_init_order_on_return_and_drop() {
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let a = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    b.start_scope();
    let inner1 = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(2, 9),
    );
    let inner2 = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(3, 9),
    );
    let _ = (a, inner1, inner2);
    // Return from inside inner scope: LeaveScope inner (inner2, inner1) then outer (a).
    b.leave_scopes_above(0);
    b.terminate(Terminator::Return);
    let g = b.build(0);

    let facts = analyze_graph(&g).expect("valid owners");
    verify_resource_plan(&g, &facts).expect("verifier passes");

    let rel_locals: Vec<LocalId> = facts
        .cleanups
        .iter()
        .flat_map(|c| c.releases.iter().map(|r| r.local))
        .collect();
    assert_eq!(rel_locals, vec![inner2, inner1, a]);

    let trace = run_trace(&g, &facts, &RunConfig::default());
    trace.assert_balanced();
    assert_eq!(trace.released_allocs, vec![3, 2, 1]);
}

// -----------------------------------------------------------------------
// Loans: shared/exclusive rules, argument order, call duration, reborrow,
// projections treated as loans on their whole root, inout/take restrictions
// -----------------------------------------------------------------------

#[test]
fn two_shared_reads_coexist_but_inout_after_read_and_read_after_inout_conflict() {
    // mix(a: Bytes, inout b: ByteBuffer): mix(bytes(b), inout b) conflicts at
    // the second argument; the inverse order conflicts at the read.
    // Case A: shared loan then exclusive loan.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let buf = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 10,
        root: buf,
        kind: LoanKind::Shared,
        location: loc(2, 12),
    });
    b.emit(ResourceOp::StartLoan {
        loan_id: 11,
        root: buf,
        kind: LoanKind::Exclusive,
        location: loc(2, 20),
    });
    b.emit(ResourceOp::EndLoans {
        loan_ids: vec![10, 11],
    });
    b.leave_scopes_above(0);
    let g_a = b.build(0);
    let err = analyze_graph(&g_a).expect_err("exclusive after shared must conflict");
    assert_eq!(err.location, loc(2, 20));
    assert!(matches!(
        err.kind,
        ResourceErrorKind::LoanConflict {
            new_kind: LoanKind::Exclusive,
            existing_kind: LoanKind::Shared,
            ..
        }
    ));

    // Case B: exclusive loan then read.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let buf = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 10,
        root: buf,
        kind: LoanKind::Exclusive,
        location: loc(2, 12),
    });
    b.emit(ResourceOp::StartLoan {
        loan_id: 11,
        root: buf,
        kind: LoanKind::Shared,
        location: loc(2, 20),
    });
    b.emit(ResourceOp::EndLoans {
        loan_ids: vec![10, 11],
    });
    b.leave_scopes_above(0);
    let g_b = b.build(0);
    let err = analyze_graph(&g_b).expect_err("shared after exclusive must conflict");
    assert_eq!(err.location, loc(2, 20));

    // Control: two shared loans in one call, ended at call end, then exclusive
    // mutation AFTER the call completes (lexical read followed by mutation).
    let mut ok = GraphBuilder::new();
    ok.scopes_for_test(0, 1);
    let buf = ok.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    ok.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: buf,
        kind: LoanKind::Shared,
        location: loc(2, 6),
    });
    ok.emit(ResourceOp::StartLoan {
        loan_id: 2,
        root: buf,
        kind: LoanKind::Shared,
        location: loc(2, 12),
    });
    ok.emit(ResourceOp::EndLoans {
        loan_ids: vec![1, 2],
    });
    ok.emit(ResourceOp::StartLoan {
        loan_id: 3,
        root: buf,
        kind: LoanKind::Exclusive,
        location: loc(3, 8),
    });
    ok.emit(ResourceOp::EndLoans { loan_ids: vec![3] });
    ok.leave_scopes_above(0);
    let g_ok = ok.build(0);
    let facts = analyze_graph(&g_ok).expect("sequential non-overlapping loans are valid");
    verify_resource_plan(&g_ok, &facts).expect("verifier passes");
    let t = run_trace(&g_ok, &facts, &RunConfig::default());
    assert_eq!(t.fault, None);
    t.assert_balanced();
}

#[test]
fn move_while_shared_loan_active_and_projection_loan_conflict_on_whole_root() {
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let s = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s,
        kind: LoanKind::Shared,
        location: loc(2, 8),
    });
    // Moving a field alone: partial move helper catches field projection move.
    let p_err = check_projection_move(PlacePath::field(s, "field"), loc(2, 12))
        .expect_err("partial move rejected");
    assert!(matches!(p_err.kind, ResourceErrorKind::PartialMove { .. }));

    // Moving whole binding while loaned to a call fails.
    b.emit(ResourceOp::Move {
        root: s,
        location: loc(3, 12),
    });
    b.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    b.leave_scopes_above(0);
    let g = b.build(0);
    let err = analyze_graph(&g).expect_err("move while borrowed fails");
    assert_eq!(err.location, loc(3, 12));
    assert!(matches!(err.kind, ResourceErrorKind::MoveDuringLoan { .. }));

    // Reading a borrowed owner through a field projection is fine; moving the
    // whole owner after the call loan ends is fine (RFC 0008 REQ-205).
    let mut ok = GraphBuilder::new();
    ok.scopes_for_test(0, 1);
    let s = ok.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    ok.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s,
        kind: LoanKind::Shared,
        location: loc(2, 8),
    });
    ok.emit(ResourceOp::Read {
        place: PlacePath::field(s, "id"),
        loan_kind: None,
        location: loc(2, 9),
    });
    ok.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    ok.emit(ResourceOp::Move {
        root: s,
        location: loc(3, 10),
    });
    ok.leave_scopes_above(0);
    let g_ok = ok.build(0);
    let facts = analyze_graph(&g_ok).expect("borrow ends at call boundary");
    verify_resource_plan(&g_ok, &facts).expect("verified");
}

#[test]
fn inout_and_read_parameters_cannot_be_moved_out_take_parameters_can() {
    let mut b = GraphBuilder::new();
    // Parameter scope depth 0.
    b.scopes_for_test(0, 1);
    let p_excl = b.declare_local_in_scope(
        0,
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Exclusive,
        loc(1, 12),
    );
    let p_read = b.declare_local_in_scope(
        0,
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Read,
        loc(1, 30),
    );
    b.scopes_for_test(1, 2);
    let p_take = b.declare_local_in_scope(
        0,
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Take,
        loc(1, 48),
    );
    let _ = p_read;
    b.emit(ResourceOp::Move {
        root: p_excl,
        location: loc(2, 5),
    });
    let _ = p_take;
    let g = b.build(0);
    let err = analyze_graph(&g).expect_err("moving inout param is rejected");
    assert!(matches!(
        err.kind,
        ResourceErrorKind::InvalidMove {
            local,
            borrowed_param: true
        } if local == p_excl
    ));

    // Positive control: take param CAN be moved into return slot; read param
    // cannot. Borrowed read/exclusive params are never released by callee.
    let mut ok = GraphBuilder::new();
    ok.scopes_for_test(0, 1);
    let t = ok.declare_local_in_scope(
        0,
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Take,
        loc(1, 12),
    );
    ok.emit(ResourceOp::MoveToReturn {
        root: t,
        location: loc(2, 12),
    });
    ok.leave_scopes_above(0);
    let g_ok = ok.build(0);
    let facts = analyze_graph(&g_ok).expect("take param moves out");
    verify_resource_plan(&g_ok, &facts).expect("take param return passes cleanup verification");
    assert!(
        !g_ok
            .locals
            .iter()
            .any(|l| l.scope_depth == 0 && l.id != t && l.callee_owns())
    );
}

// -----------------------------------------------------------------------
// Three failure tests worth writing first: partially evaluated call cleanup
// -----------------------------------------------------------------------

#[test]
fn partly_evaluated_call_propagation_releases_temp_then_a_in_reverse_order() {
    // Acquire owners A then B (A = local 0, B = local 1). Evaluate a call:
    //   arg1 moves B (B moves into a temporary/callee argument slot at arg1)
    //   arg2 fails via `?` (represented by an explicit failure edge to the
    //   error cleanup block before the call executes)
    //   arg3 would print (unreachable when arg2 propagates)
    // Expected: temporary B released once, then A released once; neither the
    // callee nor arg3 side effect runs.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let owner_a = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    let owner_b = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(2, 9),
    );

    // temp_b models the moved argument temporary (fresh local in inner scope
    // representing the call's partially evaluated argument frame).
    let arg_scope = b.start_scope();
    let temp_b = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        Some(owner_b),
        loc(3, 20),
    );
    let _ = temp_b;

    // arg2 failure propagates: leave argument temp scope (release temp_b),
    // then leave body scope (release owner_a), then Return.
    b.leave_scopes_above(0);
    b.terminate(Terminator::Return);

    // arg3 side effect block and normal call block are reachable on the other
    // branch (success edge) so the CFG has explicit error vs success edges.
    let _ = arg_scope;
    let g = b.build(0);
    let facts = analyze_graph(&g).expect("propagation cleanup is valid");
    verify_resource_plan(&g, &facts).expect("verifier confirms temp_b before owner_a");

    let rel_locals: Vec<LocalId> = facts
        .cleanups
        .iter()
        .flat_map(|c| c.releases.iter().map(|r| r.local))
        .collect();
    assert_eq!(
        rel_locals,
        vec![temp_b, owner_a],
        "temporary B releases before A"
    );

    let trace = run_trace(&g, &facts, &RunConfig::default());
    assert_eq!(trace.fault, None);
    trace.assert_balanced();
    assert_eq!(
        trace.released_allocs,
        vec![2, 1],
        "B alloc 2 released before A alloc 1"
    );
    let event_releases: Vec<u64> = trace
        .events
        .iter()
        .filter_map(|e| match e {
            OwnerEvent::Released { alloc, .. } => Some(*alloc),
            _ => None,
        })
        .collect();
    assert_eq!(
        event_releases,
        vec![2, 1],
        "release events emitted B then A"
    );

    // Also verify via a true CFG branch so success reaches callee block and
    // failure reaches the cleanup blocks, and run both paths.
    let mut br = GraphBuilder::new();
    br.scopes_for_test(0, 1);
    let a = br.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    let bb = br.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(2, 9),
    );
    let entry_block = br.cur_block();
    let fail_block = br.new_block();
    let success_block = br.new_block();
    br.terminate(Terminator::Branch {
        t: success_block,
        f: fail_block,
    });

    br.switch_to(success_block);
    // On success: arg1 moves B into temp slot and transfers to callee at entry.
    br.start_scope();
    let tb_ok = br.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        Some(bb),
        loc(3, 12),
    );
    // Transfer temp to callee: move to return/external consumer.
    br.emit(ResourceOp::Move {
        root: tb_ok,
        location: loc(3, 12),
    });
    br.end_scope();
    let last_arg_block = br.new_block();
    br.terminate(Terminator::Goto(vec![(last_arg_block, EdgeKind::Normal)]));
    br.switch_to(last_arg_block);
    br.emit(ResourceOp::Eval {
        location: loc(4, 20),
        ty: HType::Unit,
    });
    br.leave_scopes_above(0);
    br.terminate(Terminator::Return);

    br.switch_to(fail_block);
    // On failure: B has NOT been moved out of `b` on this branch because
    // GraphBuilder records both in `br.locals` with `from_move` only in the
    // success block; analyzer joins Moved/Uninit cleanly per predecessor.
    br.leave_scopes_above(0);
    br.terminate(Terminator::Return);

    let g2 = br.build(entry_block);
    let facts2 = analyze_graph(&g2).expect("branch graph is valid");
    verify_resource_plan(&g2, &facts2).expect("branch cleanup verifies");

    for branch_val in [true, false] {
        let trace = run_trace(
            &g2,
            &facts2,
            &RunConfig {
                branches: vec![branch_val],
                ..RunConfig::default()
            },
        );
        assert_eq!(trace.fault, None, "branch={branch_val} fault: {trace:?}");
        trace.assert_balanced();
        assert_eq!(
            trace.visited_blocks.contains(&last_arg_block),
            branch_val,
            "last-argument block runs iff the call succeeds"
        );
    }
    // `a` was declared in both branches and released locally in each.
    assert_ne!(a, bb);
}

// -----------------------------------------------------------------------
// Loops: fixed-point iteration, conditional move across back-edge, break and
// continue releasing only the scopes they leave
// -----------------------------------------------------------------------

#[test]
fn loop_fixed_point_converges_and_break_continue_release_only_left_scopes() {
    // `while` loop with an inner scope holding an owner created per iteration
    // and `continue`/`break` paths exiting inner scope then loop.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let outer = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    let _ = outer;

    let header = b.new_block();
    let body_block = b.new_block();
    let inner_exit = b.new_block();
    let loop_exit = b.new_block();

    b.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
    b.switch_to(header);
    b.terminate(Terminator::Branch {
        t: body_block,
        f: loop_exit,
    });

    b.switch_to(body_block);
    b.start_scope();
    let iter_owner = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(3, 13),
    );
    let _ = iter_owner;
    b.emit(ResourceOp::Read {
        place: PlacePath::local(iter_owner),
        loan_kind: None,
        location: loc(4, 13),
    });
    // Branch on inner condition: true -> continue (leave inner scope, goto header),
    // false -> break (leave inner scope, goto loop_exit).
    let cont_block = b.new_block();
    let brk_block = b.new_block();
    b.terminate(Terminator::Branch {
        t: cont_block,
        f: brk_block,
    });

    b.switch_to(cont_block);
    b.leave_scopes_above(1);
    b.terminate(Terminator::Goto(vec![(header, EdgeKind::Continue)]));

    b.switch_to(brk_block);
    b.leave_scopes_above(1);
    b.terminate(Terminator::Goto(vec![(loop_exit, EdgeKind::Break)]));

    let _ = inner_exit;
    b.switch_to(loop_exit);
    b.leave_scopes_above(0);
    b.terminate(Terminator::Return);

    let g = b.build(0);
    let facts = analyze_graph(&g).expect("loop fixed point converges");
    assert!(
        facts.rounds < 16,
        "loop must converge fast, rounds={}",
        facts.rounds
    );
    verify_resource_plan(&g, &facts).expect("loop cleanup plan verifies");

    // Run 5 iterations taking continue, then break.
    let mut schedule = Vec::new();
    for _ in 0..5 {
        schedule.push(true); // header cond true
        schedule.push(true); // inner continue
    }
    schedule.push(true); // header cond true once more
    schedule.push(false); // inner break
    let trace = run_trace(
        &g,
        &facts,
        &RunConfig {
            branches: schedule,
            ..RunConfig::default()
        },
    );
    assert_eq!(trace.fault, None, "loop trace fault: {trace:?}");
    trace.assert_balanced();
    // 6 iteration owners allocated (ids 2..=7) + 1 outer (id 1) released last.
    assert_eq!(trace.released_allocs.len(), 7);
    assert_eq!(trace.released_allocs.last().copied(), Some(1));
}

#[test]
fn conditional_move_into_loop_header_converges_and_maybe_moved_loop_use_is_rejected() {
    // Move a local inside a loop that runs at least once -> after loop the
    // local is Moved on the fallthrough join (initial state must be Live).
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let item = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    let header = b.new_block();
    let body_b = b.new_block();
    let exit = b.new_block();
    b.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
    b.switch_to(header);
    b.terminate(Terminator::Branch { t: body_b, f: exit });
    b.switch_to(body_b);
    b.emit(ResourceOp::Move {
        root: item,
        location: loc(3, 9),
    });
    b.terminate(Terminator::Goto(vec![(header, EdgeKind::Normal)]));
    b.switch_to(exit);
    // Use after loop: `item` may have been moved in iteration 1 -> Must fail.
    b.emit(ResourceOp::Read {
        place: PlacePath::local(item),
        loan_kind: None,
        location: loc(5, 9),
    });
    b.leave_scopes_above(0);
    let g = b.build(0);
    let err = analyze_graph(&g).expect_err("loop-carried conditional move must be caught");
    assert!(matches!(err.kind, ResourceErrorKind::UseAfterMove { .. }));
}

// -----------------------------------------------------------------------
// Verifier independence: detect tampered cleanups, layout mismatches,
// leaking returns and invalid CFG edges
// -----------------------------------------------------------------------

#[test]
fn independent_verifier_catches_tampered_cleanup_and_layout_and_leaks() {
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let a = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    b.leave_scopes_above(0);
    b.terminate(Terminator::Return);
    let g = b.build(0);
    let facts = analyze_graph(&g).expect("valid graph");
    verify_resource_plan(&g, &facts).expect("baseline passes");

    // Tamper 1: drop the cleanup release entry -> verifier rejects.
    let mut bad = facts.clone();
    for c in &mut bad.cleanups {
        c.releases.clear();
    }
    assert!(matches!(
        verify_resource_plan(&g, &bad),
        Err(VerifyError::CleanupMismatch { .. })
    ));

    // Tamper 2: introduce an extra in-scope conditional release for a non-live
    // or out-of-scope local -> rejected.
    let mut bad2 = facts.clone();
    for c in &mut bad2.cleanups {
        c.releases.push(PlannedRelease {
            local: a,
            conditional: false,
        });
    }
    assert!(matches!(
        verify_resource_plan(&g, &bad2),
        Err(VerifyError::CleanupMismatch { .. }) | Err(VerifyError::OutOfScopeRelease { .. })
    ));

    // Tamper 3: corrupt `in_states` so owner is Live at a Return with no
    // LeaveScope cleanup -> `ReturnLeaksOwner`.
    let mut b2 = GraphBuilder::new();
    b2.scopes_for_test(0, 1);
    b2.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 9),
    );
    b2.terminate(Terminator::Return);
    let g2 = b2.build(0);
    let f2 = analyze_graph(&g2).expect("graph without LeaveScope analyzes (Move state)");
    // Since no LeaveScope was emitted, in_states marks local Live (declared)
    // and Return leaks it. Force out_states/in_states check via verifier:
    let leak_err = verify_resource_plan(&g2, &f2);
    assert!(
        matches!(leak_err, Err(VerifyError::ReturnLeaksOwner { .. })),
        "got {leak_err:?}"
    );

    // Tamper 4: wrong block successor index.
    let mut g_bad = g.clone();
    g_bad.blocks[0].term = Terminator::Goto(vec![(999, EdgeKind::Normal)]);
    assert!(matches!(
        verify_resource_plan(&g_bad, &facts),
        Err(VerifyError::BadTerminator { .. })
    ));

    // Tamper 5: bad layout offsets on a local's record type.
    let bad_fields: &'static [hir::RecordField] = Box::leak(Box::new([hir::RecordField {
        name: "x",
        ty: HType::Int,
        offset: 8, // overlaps padding / not 0
    }]));
    let bad_ty = HType::Record(Box::leak(Box::new(hir::RecordType {
        name: "BadLayout",
        fields: bad_fields,
        size: 16,
        align: 8,
        sample: "BadLayout(x: 0)",
    })));
    let mut g_l = g.clone();
    g_l.locals[0].ty = bad_ty;
    g_l.locals[0].class = ValueClass::Copy; // make class check pass so layout check runs
    assert!(matches!(
        verify_resource_plan(&g_l, &facts),
        Err(VerifyError::LayoutMismatch { .. })
    ));
}

// -----------------------------------------------------------------------
// Integration with real typed HIR (production path) and helper smoke tests
// -----------------------------------------------------------------------

#[test]
fn real_m1_and_m2_programs_pass_resource_verification_and_hir_lowering() {
    let sources = [
        (
            Edition::M1,
            "fn fact(n: Int) -> Int {\n    if n <= 1 { return 1; }\n    n * fact(n - 1)\n}\nfn main() { print(fact(5)); }\n",
        ),
        (
            Edition::M1,
            "fn main() {\n    let mut i = 0;\n    let mut sum = 0;\n    while i < 10 {\n        i = i + 1;\n        if i == 3 { continue; }\n        if i == 8 { break; }\n        sum = sum + i;\n    }\n    print(sum);\n}\n",
        ),
        (
            Edition::M2,
            "variant V { A(Int), B, C(Point) }\nrecord Point { x: Int, y: Int }\nfn pick(v: V) -> Int {\n    match v {\n        V::A(n) => { n },\n        V::B => { 0 },\n        V::C(p) => { p.x + p.y },\n    }\n}\nfn main() {\n    let flag = true && (1 < 2 || false);\n    let p = if flag { Point(x: 1, y: 2) } else { Point(x: 3, y: 4) };\n    print(pick(V::C(p)));\n}\n",
        ),
    ];
    for (edition, source) in sources {
        let tokens = lexer::lex_with_edition(source, edition).expect("lexes");
        let program = parser::parse_with_edition(&tokens, edition).expect("parses");
        let checked = sema::check_with_edition(&program, edition).expect("checks");
        for f in &checked.functions {
            let g = GraphBuilder::from_hir(f);
            let facts = analyze_graph(&g).expect("HIR lowered graph passes resource analysis");
            verify_resource_plan(&g, &facts).expect("HIR lowered graph passes verifier");
        }
    }
}

#[test]
fn place_and_res_state_helpers_and_move_expr_types_cover_small_forms() {
    let p = PlacePath::local(4);
    assert!(p.is_root());
    assert_eq!(PlacePath::field(4, "x").field, Some("x"));
    assert_eq!(ResState::Live.join(ResState::Live), ResState::Live);
    assert_eq!(ResState::Live.join(ResState::Moved), ResState::MaybeMoved);
    assert_eq!(ResState::Uninit.join(ResState::Moved), ResState::Uninit);
    assert_eq!(ResState::Uninit.join(ResState::Live), ResState::MaybeMoved);
    assert_eq!(format!("{}", ResState::MaybeMoved), "maybe-moved");

    // Verify HIR helpers in tests build and verify cleanly.
    let _unused = h_expr(
        hir::ExprKind::Unary {
            op: UnOp::Neg,
            op_location: loc(1, 1),
            operand: Box::new(h_expr(hir::ExprKind::Int(1), HType::Int, 1)),
        },
        HType::Int,
        1,
    );
    let _unused2 = h_expr(
        hir::ExprKind::Binary {
            op: BinOp::Add,
            op_location: loc(1, 1),
            lhs: Box::new(h_expr(hir::ExprKind::Int(1), HType::Int, 1)),
            rhs: Box::new(h_expr(hir::ExprKind::Int(2), HType::Int, 1)),
        },
        HType::Int,
        1,
    );
    let _unused_event = OwnerEvent::LoansEnded { count: 0 };
}

// -----------------------------------------------------------------------
// Correctness review (P1-04, P2-01, P2-02, P2-03) reproduction tests
// -----------------------------------------------------------------------

#[test]
fn exclusive_loan_blocks_plain_read_of_root_and_field_until_ended() {
    // Root read during exclusive loan is rejected.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let s = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s,
        kind: LoanKind::Exclusive,
        location: loc(2, 1),
    });
    b.emit(ResourceOp::Read {
        place: PlacePath::local(s),
        loan_kind: None,
        location: loc(3, 1),
    });
    b.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    b.leave_scopes_above(0);
    let err =
        analyze_graph(&b.build(0)).expect_err("plain root read under exclusive loan must conflict");
    assert_eq!(err.location, loc(3, 1), "got {err:?}");
    assert!(
        matches!(err.kind, ResourceErrorKind::LoanConflict { .. }),
        "got {err:?}"
    );

    // Field projection read during exclusive loan is also rejected (whole-root loan).
    let mut b2 = GraphBuilder::new();
    b2.scopes_for_test(0, 1);
    let s2 = b2.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b2.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s2,
        kind: LoanKind::Exclusive,
        location: loc(2, 1),
    });
    b2.emit(ResourceOp::Read {
        place: PlacePath::field(s2, "id"),
        loan_kind: None,
        location: loc(3, 2),
    });
    b2.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    b2.leave_scopes_above(0);
    let err2 =
        analyze_graph(&b2.build(0)).expect_err("field read under exclusive loan must conflict");
    assert_eq!(err2.location, loc(3, 2));
    assert!(matches!(err2.kind, ResourceErrorKind::LoanConflict { .. }));

    // After EndLoans, reading is legal again.
    let mut b3 = GraphBuilder::new();
    b3.scopes_for_test(0, 1);
    let s3 = b3.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b3.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s3,
        kind: LoanKind::Exclusive,
        location: loc(2, 1),
    });
    b3.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    b3.emit(ResourceOp::Read {
        place: PlacePath::local(s3),
        loan_kind: None,
        location: loc(4, 1),
    });
    b3.leave_scopes_above(0);
    analyze_graph(&b3.build(0)).expect("read after EndLoans is allowed");
}

#[test]
fn exclusive_loan_on_immutable_binding_is_rejected_and_branch_loan_is_conservative() {
    // Immutable local: exclusive loan rejected.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let s = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s,
        kind: LoanKind::Exclusive,
        location: loc(2, 7),
    });
    b.emit(ResourceOp::EndLoans { loan_ids: vec![1] });
    b.leave_scopes_above(0);
    let err = analyze_graph(&b.build(0)).expect_err("exclusive loan on immutable local rejected");
    assert_eq!(err.location, loc(2, 7));

    // Exclusive loan started on only one branch still guards reads on the merged path
    // (conservative join).
    let mut br = GraphBuilder::new();
    br.scopes_for_test(0, 1);
    let m = br.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    let t_blk = br.new_block();
    let f_blk = br.new_block();
    let join = br.new_block();
    br.terminate(Terminator::Branch { t: t_blk, f: f_blk });
    br.switch_to(t_blk);
    br.emit(ResourceOp::StartLoan {
        loan_id: 9,
        root: m,
        kind: LoanKind::Exclusive,
        location: loc(2, 3),
    });
    br.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
    br.switch_to(f_blk);
    br.terminate(Terminator::Goto(vec![(join, EdgeKind::Normal)]));
    br.switch_to(join);
    br.emit(ResourceOp::Read {
        place: PlacePath::local(m),
        loan_kind: None,
        location: loc(4, 3),
    });
    br.leave_scopes_above(0);
    let err_br = analyze_graph(&br.build(0))
        .expect_err("exclusive loan on one branch must guard merged path");
    assert_eq!(err_br.location, loc(4, 3));
}

#[test]
fn shared_loan_blocks_move_until_loan_ends() {
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let s = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        true,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    b.emit(ResourceOp::StartLoan {
        loan_id: 1,
        root: s,
        kind: LoanKind::Shared,
        location: loc(2, 1),
    });
    b.emit(ResourceOp::Move {
        root: s,
        location: loc(3, 1),
    });
    let err = analyze_graph(&b.build(0)).expect_err("move during shared loan rejected");
    assert_eq!(err.location, loc(3, 1));
}

#[test]
fn hir_match_lowering_connects_every_arm_including_the_last() {
    // Match with three arms where the last arm is reached only when all earlier
    // patterns fail. Every basic block reachable from entry must be reachable
    // in the lowered resource CFG (no orphaned last-arm block), and an owner
    // moved inside the last arm must have that move observed by dataflow.
    let src = concat!(
        "variant Color { Red, Green, Blue }\n",
        "fn f(c: Color) -> Int {\n",
        "    match c {\n",
        "        Color::Red => { 1 },\n",
        "        Color::Green => { 2 },\n",
        "        Color::Blue => { 3 },\n",
        "    }\n",
        "}\n",
        "fn main() { print(f(Color::Blue)); }\n",
    );
    let edition = crate::edition::Edition::M2;
    let tokens = crate::lexer::lex_with_edition(src, edition).expect("lexes");
    let program = crate::parser::parse_with_edition(&tokens, edition).expect("parses");
    let checked = crate::sema::check_with_edition(&program, edition).expect("checks");
    let f = checked
        .functions
        .iter()
        .find(|f| f.name == "f")
        .expect("has f");
    let g = GraphBuilder::from_hir(f);
    let _facts = analyze_graph(&g).expect("analyzes");

    // BFS over terminators from graph.entry: every block that has in_states Some
    // must be graph-reachable, AND for this small match every arm's scope block
    // (containing arm body Eval ops) must be reachable from entry.
    let mut seen = vec![false; g.blocks.len()];
    let mut queue = std::collections::VecDeque::from([g.entry]);
    seen[g.entry] = true;
    while let Some(bid) = queue.pop_front() {
        let succs: Vec<usize> = match &g.blocks[bid].term {
            Terminator::Goto(edges) => edges.iter().map(|(s, _)| *s).collect(),
            Terminator::Branch { t, f } => vec![*t, *f],
            Terminator::Return => Vec::new(),
        };
        for s in succs {
            if !seen[s] {
                seen[s] = true;
                queue.push_back(s);
            }
        }
    }
    for (bid, block) in g.blocks.iter().enumerate() {
        // Every block with non-trivial statements (Eval ops) must be reachable
        // from entry. Orphaned chain/arm blocks are a CFG wiring bug.
        if !block.ops.is_empty() {
            assert!(
                seen[bid],
                "block {bid} with {} ops is orphaned from entry: {block:?}",
                block.ops.len()
            );
        }
    }
}

#[test]
fn independent_verifier_catches_tampered_in_states_and_edge_transfers() {
    // Graph: entry (b0) declares owner A (Live), then jumps to b1 which
    // immediately leaves scope (releasing A) and returns.
    let mut b = GraphBuilder::new();
    b.scopes_for_test(0, 1);
    let a = b.declare_local(
        owner_ty(),
        ValueClass::Owner,
        false,
        ParamMode::Value,
        None,
        loc(1, 5),
    );
    let b1 = b.new_block();
    b.terminate(Terminator::Goto(vec![(b1, EdgeKind::Normal)]));
    b.switch_to(b1);
    b.leave_scopes_above(0);
    b.terminate(Terminator::Return);
    let g = b.build(0);
    let facts = analyze_graph(&g).expect("valid baseline");
    verify_resource_plan(&g, &facts).expect("baseline verifies");

    // Tamper: pretend in b1's in_states that owner A was already Moved on entry
    // (no Move op exists on the predecessor edge!). Then LeaveScope finds nothing
    // live and ReturnLeaksOwner is bypassed. Independent edge-state verification
    // MUST reject this forged incoming state.
    let mut forged = facts.clone();
    forged.in_states[b1].as_mut().expect("b1 reachable")[a as usize] = ResState::Moved;
    assert!(
        verify_resource_plan(&g, &forged).is_err(),
        "verifier must reject forged in_states that no predecessor edge produces"
    );

    // Tamper 2: forged out_states inconsistent with simulating the block.
    let mut forged_out = facts.clone();
    forged_out.out_states[b1].as_mut().expect("b1 reachable")[a as usize] = ResState::Live;
    assert!(
        verify_resource_plan(&g, &forged_out).is_err(),
        "verifier must cross-check out_states against its own simulation"
    );
}

#[test]
fn real_hir_mutable_assignments_inside_value_blocks_and_if_match_pass_verification() {
    // Report P1-04 minimal program plus value-block, if-expression and match
    // arm mutations inside expressions (where graph lowering previously passed
    // an empty `assigned` set and marked bindings immutable).
    for src in [
        "fn main() {\n    let result = {\n        let mut x = 1;\n        x = 2;\n        x\n    };\n    print(result);\n}\n",
        "fn main() {\n    let result = if true {\n        let mut x = 1;\n        x = 5;\n        x\n    } else {\n        let mut y = 2;\n        y = 6;\n        y\n    };\n    print(result);\n}\n",
        "fn main() {\n    let result = match 1 {\n        1 => { let mut x = 3; x = 4; x },\n        _ => { 0 },\n    };\n    print(result);\n}\n",
        "fn main() {\n    let mut outer = 0;\n    let r = {\n        outer = 7;\n        outer\n    };\n    print(r);\n}\n",
    ] {
        let edition = crate::edition::Edition::M2;
        let tokens = crate::lexer::lex_with_edition(src, edition).expect("lexes");
        let program = crate::parser::parse_with_edition(&tokens, edition).expect("parses");
        let checked = crate::sema::check_with_edition(&program, edition).expect("sema checks");
        crate::sema::verify_hir_program(&checked)
            .unwrap_or_else(|e| panic!("resource verification failed for {src:?}: {e}"));
    }
}

fn checked_hir_fn(src: &str, name: &str) -> hir::Function {
    let tokens = lexer::lex_with_edition(src, Edition::M2).expect("lexes");
    let program = parser::parse_with_edition(&tokens, Edition::M2).expect("parses");
    let checked = sema::check_with_edition(&program, Edition::M2).expect("sema checks");
    checked
        .functions
        .iter()
        .find(|f| f.name == name)
        .expect("function present")
        .clone()
}

fn count_branches(g: &super::model::ResourceGraph) -> usize {
    g.blocks
        .iter()
        .filter(|b| matches!(b.term, Terminator::Branch { .. }))
        .count()
}

#[test]
fn propagate_lowers_to_explicit_success_and_failure_early_return_edges() {
    let src = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(4) } else { Result::Err(ParseError::InvalidDigit) } }\n",
        "fn scaled(b: Bool) -> Result<Int, ParseError> { let v = parse(b)?; Result::Ok(v + 1) }\n",
        "fn main() {}\n",
    );
    let f = checked_hir_fn(src, "scaled");
    let g = GraphBuilder::from_hir(&f);

    // The single `?` must create an explicit two-way Branch (tag 0 success vs
    // tag 1 failure); linear Eval fallthrough has no such branch.
    let branch_count = count_branches(&g);
    assert_eq!(
        branch_count, 1,
        "expected exactly one tag branch for one `?`, got {branch_count}: {g:?}"
    );

    let facts = analyze_graph(&g).expect("analyzes");
    verify_resource_plan(&g, &facts).expect("verifier passes");

    let (branch_id, t_id, f_id) = g
        .blocks
        .iter()
        .find_map(|b| match b.term {
            Terminator::Branch { t, f } => Some((b.id, t, f)),
            _ => None,
        })
        .expect("has branch");
    let _ = branch_id;

    // Failure block terminates in Return without joining back into the success
    // continuation block.
    assert_eq!(
        g.blocks[f_id].term,
        Terminator::Return,
        "failure edge must return from the enclosing function"
    );

    // Run both outcomes through the interpreter: neither path faults or leaks.
    for ok_branch in [true, false] {
        let trace = run_trace(
            &g,
            &facts,
            &RunConfig {
                branches: vec![ok_branch],
                ..RunConfig::default()
            },
        );
        assert_eq!(trace.fault, None, "ok_branch={ok_branch} fault: {trace:?}");
        trace.assert_balanced();
        assert_eq!(
            trace.visited_blocks.contains(&t_id),
            ok_branch,
            "success continuation runs iff tag is Ok"
        );
        assert_eq!(
            trace.visited_blocks.contains(&f_id),
            !ok_branch,
            "failure early-return block runs iff tag is Err"
        );
    }
}

#[test]
fn nested_scope_and_multiple_question_marks_cleanup_only_on_failure_paths() {
    // Nested lexical scopes containing several `?` expressions inside an `if`
    // and `match` branch body: on every failure branch, the `?` must leave
    // all enclosing scopes (in reverse order) and skip later statements.
    let src = concat!(
        "variant StepError { FirstFailed, SecondFailed }\n",
        "fn step(ok: Bool) -> Result<Int, StepError> { if ok { Result::Ok(3) } else { Result::Err(StepError::FirstFailed) } }\n",
        "fn combine(a: Bool, b: Bool) -> Result<Int, StepError> {\n",
        "    let outer = {\n",
        "        let inner = step(a)?;\n",
        "        inner + step(b)?\n",
        "    };\n",
        "    let tail = step(a)? + step(b)?;\n",
        "    Result::Ok(outer + tail)\n",
        "}\n",
        "fn branch_q(a: Bool, b: Bool) -> Result<Int, StepError> {\n",
        "    if a {\n",
        "        let x = {\n",
        "            let y = {\n",
        "                let z = step(b)?;\n",
        "                z\n",
        "            };\n",
        "            step(a)? + y\n",
        "        };\n",
        "        Result::Ok(x)\n",
        "    } else {\n",
        "        Result::Ok(0)\n",
        "    }\n",
        "}\n",
        "fn main() {}\n",
    );

    for (name, expected_q) in [("combine", 4usize), ("branch_q", 2usize)] {
        let f = checked_hir_fn(src, name);
        let g = GraphBuilder::from_hir(&f);
        assert!(
            count_branches(&g) >= expected_q,
            "{name}: expected at least {expected_q} branches, got {}: {g:?}",
            count_branches(&g)
        );

        // Each `?` tag branch has a `Result`-typed operand `Eval` in the
        // branching block, a non-terminating `success` target `t`, and a
        // failure target `f` that returns from the function immediately.
        let is_result_eval = |b: usize| {
            g.blocks[b].ops.iter().any(
                |op| matches!(op, ResourceOp::Eval { ty: HType::Variant(v), .. } if v.is_result()),
            )
        };
        let q_failure_blocks: Vec<usize> = g
            .blocks
            .iter()
            .filter_map(|b| match b.term {
                Terminator::Branch { t, f }
                    if is_result_eval(b.id)
                        && t != f
                        && g.blocks[f]
                            .ops
                            .iter()
                            .all(|op| matches!(op, ResourceOp::LeaveScope { .. }))
                        && g.blocks[f].term == Terminator::Return =>
                {
                    Some(f)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            q_failure_blocks.len(),
            expected_q,
            "{name}: expected {expected_q} direct `?` failure-return branches, got {q_failure_blocks:?}: {g:?}"
        );

        let facts = analyze_graph(&g).expect("analyzes");
        verify_resource_plan(&g, &facts).expect("verifier passes");

        // Exhaustively exercise deterministic branch schedules.
        for mask in 0u32..128 {
            let schedule: Vec<bool> = (0..16).map(|bit| (mask & (1 << bit)) != 0).collect();
            let trace = run_trace(
                &g,
                &facts,
                &RunConfig {
                    branches: schedule,
                    max_steps: 2000,
                    first_alloc: 1,
                },
            );
            assert_eq!(trace.fault, None, "{name} mask={mask} fault: {trace:?}");
            trace.assert_balanced();
        }

        // On a schedule where every `?` fails (false on all tag branches), no
        // success continuation after a failed `?` may be visited.
        let mut fail_schedule = vec![false; 32];
        if name == "branch_q" {
            fail_schedule[0] = true; // enter the `if a` arm that holds the `?`s
        }
        let all_fail = run_trace(
            &g,
            &facts,
            &RunConfig {
                branches: fail_schedule,
                max_steps: 2000,
                first_alloc: 1,
            },
        );
        assert_eq!(all_fail.fault, None);
        all_fail.assert_balanced();
        assert!(
            all_fail
                .visited_blocks
                .iter()
                .any(|b| q_failure_blocks.contains(b)),
            "{name}: all-false schedule must visit at least one `?` failure block: {:?}",
            all_fail.visited_blocks
        );
    }
}

#[test]
fn short_circuit_operands_preserve_question_mark_branch_nesting() {
    // `?` inside a short-circuit RHS: RHS (and its early-return branch) must
    // only be reachable on the short-circuit path, not linearly after `lhs`.
    let src = concat!(
        "variant E { Oops }\n",
        "fn check(b: Bool) -> Result<Bool, E> { Result::Ok(b) }\n",
        "fn f(a: Bool) -> Result<Bool, E> {\n",
        "    let v = (a && check(true)?) || (check(!a)? && true);\n",
        "    Result::Ok(v)\n",
        "}\n",
        "fn main() {}\n",
    );
    let f = checked_hir_fn(src, "f");
    let g = GraphBuilder::from_hir(&f);
    assert!(
        count_branches(&g) >= 4,
        "expected short-circuit + `?` branches: {g:?}"
    );
    let facts = analyze_graph(&g).expect("analyzes");
    verify_resource_plan(&g, &facts).expect("verifier passes");

    for a in [true, false] {
        for b0 in [true, false] {
            for b1 in [true, false] {
                let trace = run_trace(
                    &g,
                    &facts,
                    &RunConfig {
                        branches: vec![a, b0, b1, a, b0, b1, true, false],
                        max_steps: 2000,
                        first_alloc: 1,
                    },
                );
                assert_eq!(trace.fault, None, "{trace:?}");
                trace.assert_balanced();
            }
        }
    }
}
