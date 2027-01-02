# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html)
for releases. Before 1.0.0, breaking changes are expected and are listed here.

## [Unreleased]

### Fixed
- Template call post-inference validation now checks sibling arguments after all deferred `E1021` errors resolve instead of returning early, and also validates arguments against parameter types inferred symbolically (`inf.symbolic`, such as `U = Option<T>` from a caller type parameter), closing uncalled-template escapes where `Option` branch tails disagreed with the inferred `Option<U>` context. No diagnostic codes change (still 72).
- `TypeState` scope-frame versions are now maintained incrementally by a prefix-chain hash-consing table owned by each root `Env` and shared by derived scopes, replacing per-change `O(log)` scans, sorted-key rebuilding and a thread-local interner that never released entries across compilations. Version reads are O(1), resident version nodes grow linearly with binding insertions (covering symbolic `let v = t` chains), identical append histories still share version ids, and dropping the last `Env` frees the whole table. No diagnostic codes change (still 72).
- Symbolic and context-pending branch tail type recovery (`tail_symbolic_type`, `contextual_option_tail_type`) no longer stops after 32 levels and silently drops a `Pending` `Option::None` branch tail from agreement checks. `Paren` and completing `Block` chains are traversed iteratively and recursive branching budget is aligned with the parser nesting limit, so parser-accepted deep branch tails are always checked. No diagnostic codes change (still 72).
- Monomorphization (`ensure_instance`) failures during generic expansion, such as `E1137` for a non-`Copy` inferred type argument (and unresolved type or `E1140` instance-limit errors), are now deferred as internal call sentinels to the ordinary checker instead of being raised immediately during AST rewriting. Unknown outer callees (`E1002`), argument-count mismatches (`E1103`), and earlier statement or left-to-right argument errors in source order now take precedence as required by `docs/spec/diagnostics.md`, while standalone non-`Copy` calls still report their original `E1137` diagnostic. No diagnostic codes change (still 72).
- Generic template argument rechecks after type-parameter inference now skip re-inferring and re-rechecking already-checked nested template calls, eliminating exponential `2^depth` walks when nested call arguments end in non-literal expressions such as binary operators, blocks, `if` values, or ordinary function calls. No diagnostic codes change (still 72).
- Differential oracle tests now enforce explicit validity floors on `main` (`compiler/tests/generic_aot/differential_validity.rs`): each batch tracks valid controls, control compile failures, control runtime failures, control timeouts, generic compile/runtime failures, timeouts and semantic divergences in separate counters, and fails when the batch is empty, any control fails to compile or run cleanly, zero valid controls complete, the valid-control count or ratio falls below its threshold, or any generic divergence is detected. Previously generative differential probes failed only on divergences among valid controls, so runs where all controls failed to compile (for example shared prelude code rejected with `E1130`, yielding 280 control failures and 0 valid comparisons) still reported green CI. Self-check tests verify the gate rejects the all-controls-failed scenario, zero-valid cases with `min_valid = 0`, control runtime/timeout failures and low ratios. Adds 240 deterministically generated cross-feature generic-versus-handwritten native differential cases across 6 gated batches (with placeholder substitution fixed so no undefined `b_flag` variables occur) plus 12 verified corpus pairs promoted to explicit mainline native assertion tests. No diagnostic codes change (still 72).
- Template precheck `TypeState` cache keys now use immutable content-addressed scope-frame version ids (`ScopeFrame::version_id`) together with location-free `StateTypeKey` types, instead of collecting every visible variable name and type, deduplicating by linear name search, sorting names, and formatting the whole environment and `return_ty` into `Debug` strings on every lookup. Each `ScopeFrame` caches its version id per append-only log length (`insert` is the only writer), so unchanged frames return their version in O(1) with no string allocation or scanning, while content-addressed interning ensures temporary frames with identical bindings share one version and frames with different bindings never collide (preserving memoization hit rates and avoiding stale hits on shadowing or rebinding). Adds regression tests for shadowing and rebinding and cost measurements at 64, 128 and 256 bindings. No diagnostic codes change (still 72).
- Template precheck now resolves nested `if`/`match` tails in `contextual_option_tail_type` so their contextual `Option` container shape participates in `branch_tail_types` joins. Previously only `Paren`, completing `Block` tails and `Option` constructors were unwrapped; an inner `if` or `match` whose branches are `Option::None` has `TypeState::Pending` and was omitted from `branch_tail_types`, hiding its outer `Option<T>` shape from sibling tails of type `T` (for example `if b { if c { Option::None } else { Option::None } } else { x }` or `match` equivalents in an uncalled `-> Option<T>` template, which passed precheck with `OK` and only failed at instantiation with `E1114`/`E1129`). Nested completing branches now contribute their contextual option-resolved tail type (`E1137` on `Option<T>` vs `T` disagreement), while legal `Option<T>` combinations keep passing both uncalled and instantiated. No diagnostic codes change (still 72).
- Template precheck now keeps every deferred argument diagnostic (`E1021`, `E1105`, `E1111`, `E1130`, `E1131`, `E1135`) in source order rather than overwriting or dropping later ones behind the first `Option<Diagnostic>`. Previously `check_call_bound_args` kept only the earliest deferred diagnostic and discarded subsequent deferrable failures; `finish_call_bound` then returned `Ok(())` as soon as an initial `E1021` recheck passed under the inferred `Option` substitution, silently swallowing a later deferred `E1111` (for example `first(Option::None, print(1), Option::Some(x))` in a `-> Option<T>` template). Deferred entries are now stored as `(arg_index, Diagnostic)` pairs, each `E1021` entry is rechecked individually against the inferred parameter type (`recheck_deferred_none_arg`), and the first deferral that still applies is reported in source order. Calls without deferred errors still run the concrete inferred-argument recheck, and inference `E1137`/`E1138`/`E1139` precedence is unchanged. No diagnostic codes change (still 72).
- Template precheck no longer re-walks a generic call argument subtree after inferring the callee's type parameter when the argument's already-computed `expr_state` is a concrete type matching the substituted parameter. Previously `recheck_concrete_inferred_args` always re-ran `check_expr_bound_opt` on non-plain-safe arguments, so nested generic calls like `id(id(id(id(1))))` in a template body re-entered the same subtree twice per nesting level (`2^depth` visits; 20 levels would be ~524k). `can_skip_recheck_walk` skips the redundant walk only for skip-safe arguments (literals, non-`T` variables and generic-call trees whose arguments are equally skip-safe) whose concrete type equals the substituted parameter type, so context-sensitive arguments (blocks, branches, `Option`/`Result` cases, `print`, operators) keep their full recheck path and deferred-error precedence is preserved. Adds a test-only semantic visit counter (`GENERIC_EXPR_VISITS`) and depth 4/8/12/16 tests asserting linear growth, plus inner-error and inference-conflict regression checks. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Explicit `discard expr;` now keeps value rules inside nested blocks and `if`/`match` branches instead of treating them as implicitly discarded statement positions. Previously `untyped_forward_context` mapped `ResultUse::Discard` to `Context::Discarded`, which `is_statement_like_context` classifies as statement-like, so an untyped branch or block tail inside `discard` (for example `discard { { let a = 5; a } };`, `discard if b { return 1; } else { { let a = 5; a } };`, or `discard if b { to } else { { let a = to; a } };` in an uncalled `T: Copy` template where branch one has the symbolic type `Option<T>`) was walked as a discarded statement and rejected with `E1112` even though the value is explicitly consumed; in a template the same expression also failed for every monomorphized substitution. `untyped_forward_context` now maps both `ResultUse::Discard` and `ResultUse::Store` to `Context::Value` because statement-like handling is decided from `is_statement_like_context` before `branch_tail_plan` runs; explicit `discard` value blocks, nested branch tails and unit-return `return` branch operands now match the ordinary checker's value-block rules and diagnostics, while implicit expression statements and block tails keep `E1112` and `E1131`. No diagnostic codes change (still 72).
- Template precheck now keeps an earlier deferred argument diagnostic (`E1105`, `E1111`, `E1130`, `E1131`, `E1135`) ahead of a later non-deferrable argument error when the call's inference succeeds with a purely symbolic substitution (no concrete `U`). Previously `check_call_bound_arg_at` only consulted `earlier_concrete_arg_error`, which requires a concrete `Copy` substitution, so in a template call whose callee inferred `U` from a symbolic `T` sibling (for example `gpick(b, gopt(gun_u(to), gpick(b, tv, Result::Ok(1))), { return n; })` where `U` becomes `Option<T>`), the earlier argument's deferred `E1135` was dropped and a later argument error (`E1101`) was reported instead of the plain checker's `E1135`. A new `earlier_arg_error` helper keeps the concrete recheck first and falls back to the retained earlier deferred diagnostic when inference succeeds symbolically; `E1021` remains with the post-inference `Option` container recheck, and inference failures and `E1138`/`E1139` conflict contracts are unchanged. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Branch expressions (`if`/`match`) inside symbolic type-parameter positions (`Context::SymbolicParam`, such as template call arguments for a generic callee's type parameter or `-> T` tails) now check later branch tails against the concrete join type fixed by an earlier completing branch. Previously `walk_if_branch` forced `expected = None` for every branch in a `SymbolicParam` position, so after the first concrete branch set `join.current`, later branches were still walked untyped: an untyped block tail (`if b {b} else { {n} }`, expected `Bool`), an `Option::Some` payload (`Option::Some(1)` where `Option<Option<Int>>` is expected), or a `match` arm tail (`{b}` where `Int` is expected) reported only the outer join mismatch (`E1114`/`E1129`/`E1105`) instead of the ordinary checker's inner `E1101` (for example `type mismatch: expected Int, found Bool`). `PosSpec::with_tail_expected` now forwards a concrete expected type as `Context::Expected` even in a `SymbolicParam` position, and `walk_if_branch` uses `join.current` as the expected type for every branch (symbolic `T` tails still report no concrete `HType`, so a symbolic first branch leaves later branches untyped and concrete sibling branch mismatches keep reporting `E1114`/`E1129`). Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now defers every deferrable symbolic type-parameter argument error (`E1021`, `E1105`, `E1111`, `E1130`, `E1131`, `E1135`) on a generic call instead of only the first one. Previously `check_call_bound_args` passed `defer_none_err && deferred.is_none()` to `defer_symbolic_arg_to_inference`, so a second deferrable argument error (`E1130`/`E1135`) returned immediately as a non-deferred error and preempted the call's inference diagnostic (`E1138`/`E1139`/`E1137`), whereas the ordinary checker's `infer_deferred_generic` ignores all six deferrable codes and reports the inference fallback. For an uncalled `T` template calling `gpick` with two `U` positions, for example `gpick(b, Point(x: 1, y: u()), !(parse_res(b)))`, precheck now matches the plain checker's `E1139` (type parameter inferred as both `Point` and `Bool`) at the same location instead of reporting `E1130` at the second argument. Every matching deferrable argument is still deferred while only the first deferred diagnostic is retained, preserving source-order errors when inference succeeds or a later non-deferrable failure occurs; ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now rechecks arguments whose value still mentions the caller's `T` parameter against a generic callee's inferred concrete parameter type instead of skipping them. Previously `recheck_concrete_inferred_args` only rechecked arguments that were `plain_expr_ok`, i.e. free of any reference to a visible `T`-typed local, so in an uncalled template calling `gpick<U: Copy>(c: Bool, a: U, b: U) -> U` or `gopt<U: Copy>(o: Option<U>, d: U) -> Option<U>` with one argument containing `T` (for example `gpick(b, (tv) || (print(1)), !(o))` or `gopt(Option::Some(print(n)), -(b))` in a `T` template), the argument was never rechecked after `U` was inferred from the concrete sibling argument. The earlier argument's error was either reported with the wrong code/location from symbolic parameter checking (`E1104`, `E1105`, `E1135`, `E1139`) or silently dropped, while plain callers and every monomorphized instance report `E1111` or `E1021` at the argument. Once `infer_template_call` fixes the callee type parameter to a concrete substitution that does not mention the caller's `T`, non-plain-safe argument slots now run `check_expr_bound_opt` in the substituted concrete parameter context (including the `Option` inner context for `Option<...>` parameters) followed by `check_single_param_concrete_fit`, and report the first failing diagnostic with `call_argument_error` wrapping against the substituted return type. The same recheck is used by `earlier_concrete_arg_error` so these errors also keep left-to-right precedence over later non-deferrable argument errors. Substituted parameters that still mention the caller's `T` keep their symbolic handling; ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now preserves left-to-right argument error precedence for a generic call whose callee type parameter is inferred to a concrete `Copy` type from its arguments (for example `gopt(Option::Some(print(n)), -(b))` with `gopt<U: Copy>(o: Option<U>, d: U) -> Option<U>`). Previously `check_call_bound_args` deferred a deferrable error on an earlier argument (`E1021`, `E1105`, `E1111`, `E1130`, `E1131`, `E1135`) and then returned a later argument's non-deferrable error immediately (here `E1104` on `-(b)`), discarding the earlier failure; once `rewrite_call` rewrites the call to a monomorphized instance, `Checker::check_call` checks arguments strictly left to right and reports the earlier argument's diagnostic instead (here `E1111` on `print(n)`), giving uncalled templates different diagnostics than plain callers and every monomorphized instance. When a later argument fails with a non-deferrable error, the precheck now rechecks the earlier arguments (`earlier_concrete_arg_error` via `recheck_concrete_inferred_args` limited to the prefix before that argument) whenever the full call's `infer_template_call` yields a concrete `Copy` substitution consistent with any symbolic argument; if an earlier argument fails under the substituted parameter type, its diagnostic is reported in place of the later error. Calls whose inference fails, stays symbolic, disagrees with a concrete substitution, or chooses a non-`Copy` type keep the deferred-call `E1137`/`E1138`/`E1139` contracts, and ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now rechecks `Option<U>` / `U` parameter arguments against the concrete callee parameter type after `U` has been inferred to a concrete type by sibling arguments (for example `gopt(if b { Option::None } else { o }, Option::Some(1))` with `o: Option<Int>` and `gopt<U: Copy>(o: Option<U>, d: U) -> Option<U>`). Previously `check_call_bound_args` checked such arguments under `Context::SymbolicParam` before `U` was known, leaving `if` branch expectations unset (`expected = None`) and bare `Option::None` as `Pending`, so the branch mismatch against `o` was never reported at definition and uncalled templates passed precheck even though `rewrite_call` rewrites the call to a concrete monomorphized instance that fails with `E1114` (`` `if` branch has type `Option<Int>`, expected `Option<...>` ``) for every `T` substitution. Once `check_template_call_bound` succeeds with a concrete `inf.concrete`, plain-safe arguments whose parameter type mentions the callee type parameter (and does not still mention the caller's own `T`) are rechecked through `PlainBridge::expected` against the substituted parameter `HType`, reporting the same ordinary-checker diagnostic (`code`, `message`, location and call wrapping) as the monomorphized call. Deferred argument errors, `E1137`/`E1138`/`E1139` inference and Copy-bound precedence, symbolic-`T` argument positions and non-plain-safe arguments are unchanged, and ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now rejects implicit discard of `Option::Some` values whose payload never completes normally (for example `if b { Option::Some({ return tv; }) }` or a `{ Option::Some({ loop {} }) }` discarded block tail in an uncalled `-> T` template) with `E1112`. Previously `expr_state` classified the `Option::Some` result as `Pending` because its payload state was `Never`, so `tail_concrete_htype` and `expr_type` both returned `None` in the unbridged discard walker and the non-unit `Option` container escaped definition-site checking until monomorphization. After inner payload checks pass, the precheck now reports the same `E1112` (`discarded_value_with_return_hint` on `Option<Int>` fallback, matching `Checker::check_option_case` + `Checker::discarded`, with identical code, message, help and location) as the ordinary checker; explicit `discard`, `let` bindings and matching return positions are unchanged. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Fix code generation for a `match` expression whose scrutinee never completes normally (for example `match ({ return 7; }) { _ => { 1 } }`): `completes` is false so `join_block` is never entered, but `emit_match_arm` still emitted a jump from a completing arm to that unentered block (with a `BlockArg::Value` in value positions), which Cranelift rejects as an invalid block reference. Arms now stop at an unreachable trap when `completes` is false; valid control flow and runtime results (including aggregate matches and matches whose scrutinee `break`s out of a loop) are unchanged.
- Fix template precheck conflating the callee's type parameter with the enclosing template's parameter when both are spelled `T` (for example `keep_opt<T: Copy>(o: Option<T>, d: T)` called inside `fn outer<T: Copy>(...)` with `keep_opt(Option::Some(delta), delta)`): `opt_inner` context forwarded from callee parameter types is now tagged with `OptInnerCtx.belongs_to_outer_tp = false`, so symbolic `Option` payload checks treat it as a callee parameter context (checking inner errors and unit shape while leaving type-argument unification to `infer_template_call`) instead of forcing concrete payloads to be the outer `T` (`E1137`). Enclosing-template `Option` expectations keep `belongs_to_outer_tp = true` and behave unchanged; no diagnostic codes change (still 72).
- Share the non-binding variable reference rule (`non_local_variable_error` in `checker/stmts.rs`: record `E1121` `record_as_value`, variant `E1018` `variant_as_value`, otherwise undefined-name `E1001` `undefined_variable`) and the concrete unary operand type rule (`check_unary_operand_htype`: `bad_unary_operand` at `op_loc` with `is_parenthesised(operand)` and `operand.span`) between `Checker` (`infer_variable` and `infer_unary` in `checker/exprs.rs`) and template precheck (`check_var_reference_bound` in `generic/bindings.rs` and `check_concrete_unary_htype` in `generic/concrete.rs`), removing the now-unused `record_as_value`, `undefined_variable`, variant_as_value` and `bad_unary_operand` imports from the two template files. Local and callable name lookups still run first in each caller; behaviour and diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the non-function callee resolution rule (`non_function_callee_error` with `NonFunctionCalleeSite` in `checker/exprs.rs`, re-exported via `checker.rs`: record `E1115` `missing_fields` on empty positional call or `E1120` `positional_record` otherwise, variant `E1018` `variant_as_value`, visible local `E1007` concrete or symbolic `variable_called_as_function`, otherwise unknown function `E1002` `unknown_callee`) and the non-template function call arity rule (`check_plain_call_arity` building `E1103` `wrong_argument_count` with `function_return_type`, `ctx`, `parenthesised` and explicit `edition`) between `Checker::check_call` and template precheck (`check_plain_call_concrete` in `generic/concrete.rs` and `check_call_bound` in `generic/expr.rs`). Callers still resolve declared functions and generic templates before calling the shared helpers, and symbolic `T` locals keep `variable_called_as_function_symbolic` via `local = Some(None)`; behaviour and diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the `print` argument value-type check rule (`check_print_value_type` in `checker/exprs.rs`, re-exported via `checker.rs`): after string-literal and M2 `Result` discard checks, a `Unit` value reports `E1105` (`unit_where_value_parenthesised` in `Context::Value`) and a non-`Result` record or variant value reports `E1108` (`print_argument_type`), while `Int`/`Bool` pass. Used verbatim by `Checker::print_arguments` and template precheck (`check_concrete_print_arg_htype` in `generic/concrete.rs`), removing the now-unused `print_argument_type` import from `generic/concrete.rs`. Behaviour and diagnostics are unchanged; no diagnostic codes change (still 72).
- Share the `Result::Ok`/`Result::Err` constructor header resolution rule (`resolve_result_case_header` in `case_match.rs`, re-exported via `checker.rs`): unknown case names report `E1019` (`unknown_case`) first, then the enclosing context must be `Context::Return` or `Context::Tail` of a concrete `Result<T, E>` type, otherwise `E1135` (`result_constructor_unresolved`) at the expression location; returns the resolved variant, case and payload type. Used verbatim by `Checker::check_result_case` and template precheck (`check_result_case_header_bound` in `generic/results.rs`), removing the duplicate inline match and unused `unknown_case`/`result_constructor_unresolved` imports from `generic/results.rs`. Behaviour and diagnostics are unchanged; no diagnostic codes change (still 72).
- Share the non-binding assignment target name rule (`assign_non_binding_target_error` in `checker/stmts.rs`: record `E1121` `record_as_value`, variant `E1018` `variant_as_value`, declared function or generic template `E1008` `function_as_assignment_target`, otherwise undefined-name `E1001` `undefined_assignment_target`) between `Checker::assign_statement` and template precheck (`check_assign_non_binding_target` in `generic/bindings.rs`). Both callers still resolve the target name before mutability or RHS checks so target errors keep precedence and report at `name_loc`; behaviour and diagnostics are unchanged. No diagnostic codes change (still 72).
- Reuse the shared `result_mode_for_context` helper (`case_match.rs`) in `Checker::expected_tail` and `Checker::return_value` instead of open-coding `if is_result_type(...) { ResultUse::Forward } else { ResultUse::Discard }`. `Context::Tail(expected)` and `Context::Return(self.return_type)` resolve to the exact same `Forward` (for `Result` types) or `Discard` (otherwise) `ResultUse` via `result_mode_for_context`, which template precheck (`PosSpec::from_context` and `check_return_bound`) already uses; behaviour and diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the value-block expected-type extraction (`block_value_wanted`: non-`Unit` `Return`/`Expected`/`ExpectedInit`/`Tail` contexts yield `Some(ty)`, otherwise `None`) and value-block tail type check (`block_tail_mismatch` in `checker/exprs.rs`: `block_unit_value` `E1105` for `Unit` tails before `type_mismatch` `E1101` against `Some(expected)`) between `Checker::infer_block` and template precheck `walk_block` (`generic/branch.rs`), removing the duplicate `type_mismatch` import from `generic/branch.rs`. Missing-tail reporting, `ResultUse::Store` repair stripping on untyped tails and `check_result_exit` stay with each caller; ordinary checker diagnostics and goldens are unchanged. No diagnostic codes change (still 72).
- Share the statement-like position predicate (`is_statement_like_context` in `case_match.rs`, matching `Context::Discarded`, `Context::Expected(Unit)` and `Context::Tail(Unit)`) across `Checker::infer_block`, `Checker::infer_if`, `Checker::check_match` and template branch precheck (`PosSpec::statement_like` in `generic/branch.rs`), replacing four identical inline `matches!` expressions. Pure predicate deduplication with zero behaviour change; ordinary checker diagnostics and goldens are unchanged. No diagnostic codes change (still 72).
- Share the concrete expected-value mismatch rule (`expected_value_mismatch` in `checker/stmts.rs`: `E1105` `unit_where_value_parenthesised` for a `Unit` value first, then an optional caller-specific site mismatch, then `E1101` `type_mismatch`) across `Checker::expected`, `Checker::expected_let_init` and template case payload precheck (`check_case_payload_value` in `generic/expr.rs`). Site-specific rules (`let` binding-use mismatch help, `Unit`-expectation `unit_value_mismatch` for `main`/bare-return, `print` `E1111` and branch/tail handling) stay in each caller via a lazy site callback so they are never evaluated for `Unit` operands; ordinary checker diagnostics and goldens are unchanged. No diagnostic codes change (still 72).
- Share the single-branch tail type check (`branch_tail_check` in `checker/exprs.rs`, covering `branch_unit_value` `E1105` and `branch_type_mismatch` `E1114` / `match_branch_type_mismatch` `E1129` with `change_others`) across `Checker::if_branch`, `Checker::match_arm_body` and template precheck (`JoinState::accept` in `generic/branch.rs`). Diverging branch handling, missing-tail reporting, `ResultUse::Store` repair stripping on untyped first branches and running join-type advancement stay with each caller as before; ordinary checker diagnostics and goldens are unchanged. No diagnostic codes change (still 72).
- Reuse the ordinary checker `Result` consumption rule (`check_result_exit` in `check.rs`) in template precheck instead of duplicating its `ResultUse` match in `generic/branch.rs::check_value_exit` and `generic/results.rs::check_result_exit_bound` (also removing the redundant private `ExitMode` enum and conversion). `Store` reports `E1130`, `Discard` reports `E1131`, and `Forward`/`Consume` allow forwarding, exactly as in the ordinary checker; ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Share the postfix `?` operand and enclosing-return type rule (`propagate_type_rule` in `result_diagnostic.rs`, covering `E1132` non-`Result` operand, `E1133` non-`Result` enclosing function and `E1134` error-domain mismatch) between `Checker::infer_propagate` (`case_match.rs`) and template precheck (`check_propagate_htype` in `generic/returns.rs`). Inner operand expression evaluation, `main` gating and template symbolic `T` return labels (`question_in_non_result_fn_with_label`) stay in each caller as before; ordinary checker diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the `Unit`-expectation mismatch choice (`unit_value_mismatch`: `type_mismatch_in_main`, `type_mismatch_in_unit_tail_with_bare_return` for bodies containing `return;`, or `type_mismatch`) and the non-`Unit` function-tail mismatch choice (`tail_value_mismatch` in `checker/stmts.rs`: `mismatch_in_operator_position` for binary operands or `type_mismatch_in_tail` with body return facts) between `Checker` (`Checker::expected` unit tail branch and `Checker::expected_tail`) and template precheck (`tail_mismatch_help` in `generic/returns.rs`). Non-tail `Checker::expected` mismatches (`type_mismatch`), unit operands (`E1105`), `print` (`E1111`), `let` initializer mismatch help and `T` `Copy`-bound rules (`E1137`) stay in each caller as before; ordinary checker diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the field-projection shape rule (`check_field_projection_shape` in `checker/exprs.rs`, covering `E1117` unknown field on a record and `E1119` projection on a non-record base) between `Checker::check_field` and template precheck (`generic/concrete.rs::check_field_bound`). Base expression evaluation order and `T`-base `E1137` Copy-bound handling remain in each caller; ordinary checker diagnostics are unchanged. No diagnostic codes change (still 72).
- Share the non-`main` `return expr;` type-mismatch rule (`return_operand_mismatch` in `checker/stmts.rs`, selecting `type_mismatch_in_unit_return`, `mismatch_in_operator_position` for binary return operands, or `type_mismatch_in_return` with body return facts) between `Checker::return_value` and template precheck (`return_mismatch_help` in `generic/returns.rs`). Unit-valued return operands (`E1105`) and `main` return rules stay in each caller as before; ordinary checker diagnostics and `E1137`/`E1101` template rules are unchanged. No diagnostic codes change (still 72).
- Share the record-construction per-field shape rule (`check_construct_field_shape` in `checker/exprs.rs`, covering `E1117` unknown field, `E1118` duplicate initializer/surplus slot, and `E1116` declaration-order mismatch) between `Checker::check_construct` and template precheck (`generic/expr.rs::check_construct_bound`), replacing the duplicate `Specializer::check_construct_field_shape` method in `generic/concrete.rs`. Constructor-name resolution and `missing_fields` at the closing parenthesis keep their existing positions and precedence in each caller; ordinary checker diagnostics are unchanged. No diagnostic codes change (still 72).
- Report non-call uses of generic template names and calls to `__mono_`-shaped names in non-generic functions through the ordinary `Checker` after monomorphization instead of pre-monomorphization syntax pre-scans (`reject_non_call_template_names` and `reject_internal_instance_calls` in `generic/rewrite.rs`). The pre-scans reported errors in later statements ahead of earlier `E1101`/`E1001`/`E1002` source errors and hardcoded `Context::Value`/`parenthesised=false` helps (e.g. `let x: Bool = id_g;` or `if ab__mono_1(1) { }`). Ordinary `Checker` now recognizes source-level template names via an owned symbol table (respecting local and declared-function shadowing, `Context`, `parenthesised`, and never faking `Int` `0` samples for type-parameter parameters), while `Specializer` reserves all identifiers appearing in source function bodies in `used_names` so compiler-minted `__mono_` instance names never collide with source callees and source `__mono_` calls surface as normal unknown functions (`E1002`) with position-appropriate help. No diagnostic codes change (still 72).
- Share the `E1017` case-constructor payload presence and surplus-parenthesis rule (`check_case_payload_presence` in `case_match.rs`) between `Checker::check_case_payload_shape`, user-variant precheck (`check_concrete_case_bound`) and `Result` precheck (`check_result_payload_shape_bound`), and remove a stale misleading comment about `Option` surplus payload in precheck (whose real `Option` checks live in `check_option_case_bound`). Ordinary checker diagnostics and precedence (`E1135`/`E1017` before payload expression errors) are unchanged. No diagnostic codes change (still 72).
- Shared the `E1009` `let`-shadowing and `E1106` immutable-assignment rules between `Checker` (`checker/stmts.rs`) and generic template precheck (`generic/bindings.rs`), and fixed a false `E1009` rejection in template precheck when a `match` payload binding had already hidden a parameter of the same name and an inner block then wrote `let` of that name (`check_binding_shadowing` previously scanned all outer frames for a parameter instead of checking only the innermost visible binding like `Checker::lookup`). `check_immutable_assign` now also evaluates collision-free `fresh_local` names lazily (skipping name-collection walks for non-parameter `let` bindings). Ordinary checker behavior and `E1009`/`E1106` diagnostics for genuine parameter shadows are unchanged. No diagnostic codes change (still 72).
- `match` expressions in symbolic type-parameter positions (such as a template argument `id(match ...)` or a `-> T` tail) now reject concrete arm tails of different types with `E1129` (`match_branch_type_mismatch`) at definition time, matching plain callers. Previously `check_match_arm_join` only compared against `expected` (which is `None` in `Context::SymbolicParam` so `T`-typed tails are not forced against a concrete `HType`) and never consulted `join.current`, letting `match o { Option::Some(v) => { 1 }, Option::None => { true } }` pass inside `id(...)` and fail later during monomorphization. Later arms that still differ from an already-recorded concrete `join.current` now report `E1129`; `T`-typed tails (whose `tail_concrete_htype` is `None`) still participate in symbolic `T` agreement checks without imposing an `Int` placeholder. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template call arguments whose deferred precheck error is `E1021` (bare `Option::None`, or an `Option::None` nested inside `Option::Some` without an outer `Option` element type) on a bare type-parameter parameter slot (`U`) are now rechecked after `check_template_call_bound` against the parameter type with the call's inferred `U` substituted. Previously, when another argument fixed `U` to an `Option<...>` type (for example `unopt(Option::Some(Option::None), Option::Some(o))` in an `Option<Option<T>>` template, where `unopt` takes `(o: Option<U>, d: U)` and `U` is inferred as `Option<Option<T>>`), the first argument was checked before `U` was known to be an `Option` container and failed early with `E1021` even though every monomorphized instance passes the ordinary checker. Arguments whose substituted parameter is still a non-`Option` (`U = T` or concrete non-`Option`) keep `E1021`, arguments when `U` cannot be inferred keep `E1138` (`id(Option::None)`), non-`E1021` deferrals (`E1105`/`E1130` etc.) are unchanged, and multiple deferred `E1021` arguments with no other inference source report `E1138` (matching plain callers) while recheck diagnostics use the same `call_argument_error` wrapping. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Bare `Option::None` branch tails in an `if`/`match` value now inherit the `Option` container shape from an earlier completing branch (left-to-right, mirroring `Checker` `branch_ty`) whose type is `Option<...>` when the surrounding position does not itself fix an `Option` container, and still reports `E1021` for a leading `Option::None` without outer context (matching `Checker`) (for example a generic `U` parameter of a template call). Previously `fn outer<T: Copy>(t: T, o: Option<T>, b: Bool) -> T { let v = id_t(if b { o } else { Option::None }); t }` was falsely rejected with `E1021` (`cannot infer the element type of Option::None`) even though the sibling branch `o: Option<T>` fixes the `if` expression's container shape to `Option<T>` and the same code passes in plain callers for every `Copy` type. Surrounding positions that already fix `opt_inner` (such as `-> Option<T>`) keep their existing context, a bare `T` sibling branch still provides no `Option` container (`E1021` in bare `T` positions per #643), and outer `-> T` positions still reject an `Option<T>` branch expression via position type fit (`E1137`). Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template calls written inside generic template bodies now report the same `E1137` Copy-bound diagnostic as the same calls written in plain callers (`main` or non-generic functions) when passing unit-returning calls or concrete `Result` values into a type-parameter position. Previously `check_call_bound_args` checked `U`/`Option<U>` parameter positions under `Context::SymbolicParam(ResultUse::Store)` before `check_template_call_bound`/`infer_template_call` ran, so `id_t(u())` in a template body failed early with `E1105` and `id_t(parse_res(b))` failed early with `E1130` (`Result` cannot be stored here), whereas plain callers report `E1137` per RFC 0006 (`Copy` bound rejects unit and `Result` substitutions). Position-level unit/`Result`/`print` codes (`E1105`, `E1111`, `E1130`, `E1131`, `E1135`) on type-parameter parameter slots are now deferred until after `check_template_call_bound`, and `check_template_call_bound` explicitly validates `inf.concrete` with `is_copy_substitution` (`non_copy_substitution`, `E1137`) just like `ensure_instance`. Inner argument errors (`E1001`/`E1002`/`E1119` etc.) and bare `Option::None` (`E1021`/`E1138`) precedence remain unchanged, as do concrete non-`T` parameter positions. Ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Symbolic `T`-dependent positions (`Context::SymbolicParam`, such as `-> Option<T>` tails, `return` operands and `let v: Option<T>` initializers) no longer hand whole value blocks or `if`/`match` expressions to `PlainBridge`. Previously a `PlainBridge` run over an entire block such as `{ let z = 1; Option::None }` inferred its untyped tail under `Context::Value` and falsely rejected the valid `-> Option<T>` template with `E1021` (whereas bare `Option::None` and `(Option::None)` passed), and a `match` arm containing no `T` reference such as `Option::None => { { Option::None } }` lost its sibling `Option` context when bridged. Branch expressions in symbolic positions now stay on the symbolic branch walker (`generic/branch.rs`) so `opt_inner` and `T`-branch agreement rules (`E1137`) reach every nested block tail, and `is_bare_option_none` also looks through completing block tails so `{ Option::None }` paired with `t` in an `Option<T>` branch position still reports `E1137` at definition. Unit values in symbolic value positions still report `E1105` without `Int` placeholders, bare `T` positions still reject block-wrapped `Option::None` with `E1021`, and ordinary checker behavior is unchanged. No diagnostic codes change (still 72).
- Template precheck now rejects bare `Option::None` in symbolic branch tails and bare type-parameter call arguments when the surrounding position does not supply an `Option` container, instead of letting them pass definition checking and fail after monomorphization. Previously `branch_tail_types` skipped `Option::None` branch tails because their `TypeState` is `Pending`, so templates like `fn f<T: Copy>(t: T, b: Bool) -> Option<T> { if b { Option::None } else { t } }` (and `match` equivalents, or a branch containing `let` statements before `Option::None`) were accepted at definition even though every `T: Copy` instantiation fails (`E1114`/`E1129`); such sibling branches now record `Option::None`'s contextually expected `Option<inner>` type and report `E1137` via `check_types_agree_on_param`, with `opt_inner` forwarded from `check_expr_bound_at_outer` into `PosSpec` so non-tail branch positions receive the same context. Likewise `check_call_bound_args` no longer treats a bare type-parameter parameter (`U`) as an `Option` container for `Option::None`, and defers argument `E1021` until after `check_template_call_bound` so `id(Option::None)` still reports `E1138` (cannot infer `U`) while `unopt(o, Option::None)` (where `o` already fixes `U = T`) reports `E1021` matching instantiated checking. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Inner semantic errors inside template call arguments now take precedence over outer `E1138` (cannot infer type parameter) failures during monomorphization rewriting. Previously `rewrite_call` only rewrote nested generic calls and scanned for unknown variables via `UnknownScan` before calling `infer_template_call`, so a plain caller or `main` writing `id(missing_function(1))`, `id(u().x)` or `id(gi(1)?)` reported `E1138` at the outer call before the ordinary checker ever ran. `rewrite_call` now checks each already-rewritten argument in `Context::Value` with the ordinary `Checker` (via a temporary `PlainBridge` whose function table includes non-generic functions and already-created monomorphized instances, never templates) before returning `E1138`, and surfaces the inner diagnostic (`E1002`, `E1119`, `E1132`/`E1133`, etc.) at its own source position with no `__mono_` name leakage. Unit/`print` positions (`E1105`/`E1111`), context-dependent `Option::None`/`Result` constructors (`E1021`/`E1135`) and `Result` storage rules (`E1130`/`E1131`) stay with `infer_template_call` and instantiation so template `Copy` and inference contracts are unchanged. Also fixed `expr_state`/`expr_is_unit` losing unit-ness of already-rewritten unit template instance calls (such as `gu(1)` rewritten to `gu__mono_0(1)`), which previously turned a unit argument into a `Pending` expression and misreported `E1138` instead of `E1137`. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Template precheck now rejects unit (`()`) values in `T`-returning templates' `return` operands and function tails (`return gu(1);`, tail `gu(1)` or `u()`, including parenthesised forms) with `E1105` instead of silently accepting them because `check_return_concrete_value` skipped symbolic return types. Likewise `Option::Some(...)` payloads whose expected element type is symbolic `T` (for example `Option::Some(gu(1))` in an `-> Option<T>` function or `let v: Option<T>` binding) now report `E1105` at definition time via `unit_where_value` (never substituting an `Int` type label), matching ordinary non-`Option` payload positions and post-monomorphization checking. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Template precheck now enforces structural `Option` element context matching and parenthesis transparency (`REQ-011`) for `Option::None` in symbolic positions. Previously `Context::SymbolicParam` allowed bare `Option::None` even where the expected type was bare `T` rather than an `Option` container (for example `Option::Some(Option::None)` in an `-> Option<T>` template), and `check_option_payload_type` accepted `T` values in `Option<T>` payloads (or `Option<T>` values in `T` payloads) whenever both mentioned `T`. Now `Option::None` is only inferred from a surrounding `Option` context (`Option<T>` return/let/assignment targets or explicit `Option<...>` call parameter annotations, so `unopt(Option::None, t)` still passes while `f(Option::None)` still reports `E1138` when `T` cannot be inferred); bare `T` positions without an `Option` container expectation report `E1021`, and `Some` payload types are compared structurally against `T`/`Option<T>` via `same_type` (`E1137`) without an `Int` placeholder. Parenthesised `(Option::None)` in `-> Option<T>` return/tail positions now bypasses `bridge_symbolic_value` just like unparenthesised `Option::None`, preserving its `T` element context instead of falsely reporting `E1021`. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Template precheck and monomorphization AST rewriting now compute `expr_state` once per `let` initializer visit (`unannotated_init_type_from_state`) instead of calling `expr_state` twice (once directly for `Never` and once inside `expr_type`), eliminating the exponential re-inference on nested unannotated block initializers (which also ran in non-generic functions whenever any template was declared). Annotated `let` initializers that never complete normally (`Never`, such as `let y: T = { return x; };`) now keep their declared annotation as the binding type and skip the `Int` `Never` stand-in when comparing against `T` (which wrongly rejected them with `E1137`), while still checking real inferred initializer types against annotations, matching `Checker::let_statement` (`expected_let_init` binds the annotation). Adds AST-visit complexity regression tests and annotated-`Never` regression coverage. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Operator sibling peer probing now agrees with `Checker` on unit-returning functions and generic template calls in unbridged positions. `Checker::probe_callable_return` in a type-parameter checker (`PlainBridge`) previously returned `None` for functions with no return type (`return_type: None`, producing `()`) instead of `Some(HType::Unit)`, and template names are absent from `PlainBridge`'s `names` table so sibling template calls such as `gu(1)` probed as `None`. As a result, expressions like `(missing_v) == gu(1)` or `(print(1)) == gu(1)` inside templates with non-`PlainBridge` operands omitted the sibling-`()` repair step (`replace the `()` operand with a value of the same type` / `call the unit function as a statement too`) and differed on `sibling_operand`. Sibling peer probing now resolves `()` return types for unit functions and non-`T` template return types directly. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Unannotated `let` bindings initialized by a never-completing expression (for example `let a = { let k = ...; return 5; };` in a template precheck position that cannot use `PlainBridge`) now record `fallback_value_type(Context::Init)` (`Int`) for the new binding via `Specializer::init_binding_type` instead of leaving its type unknown, matching `Checker::let_statement` so later reads, conditions, operators and parameter fits of `a` report the same diagnostics. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- `Option::None(inner)` without an expected `Option<T>` in template precheck now reports `E1021` at the `Option::None` constructor start before inspecting the surplus `inner` expression, matching `Checker::option_none_layout` (which resolves `None`'s element type before calling `check_case_payload_shape`). Previously precheck checked `inner` first, surfacing inner errors or inner `E1021` locations ahead of the outer unresolved-`Option` error. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Differential parity test matrices now assert that both the plain and template sources pass lexing and parsing before comparing diagnostics, and previously malformed test-only fragments (unbraced `match` arms, unqualified `Option`/`Result` patterns, non-statement `expr;` or `if ...;` statements, and placeholder `E` replacement corrupting `Result::Err`) are rewritten as valid Reef M2 syntax so those combinations exercise semantic checking rather than parser rejection.
- Template precheck for non-bridged branch operands in `return expr;` statements now runs `check_branch_pos` directly in `Context::Return` and rejects non-unit branch values returned from a unit-returning template with the shared `type_mismatch_in_unit_return` (`E1101`) diagnostic at the operand start, matching `Checker::return_value`.
- Template precheck for non-`T` annotated `let` initializers now shares `Checker`'s binding-use-driven `let_init_use_mismatch` help (`let_init_use_mismatch_for` in `checker/let_init.rs`) in unbridged positions, keeping `T`-dependent bindings and return types opaque (`None`) so placeholder `Int` layouts never leak into help.
- Template precheck now checks user-variant and `Result` constructor payloads against their declared `HType` in `Context::Expected` after `E1019`/`E1135`/`E1017` header checks (mirroring `Checker::check_case_payload_shape` and `Checker::expected`), aligning inner error order, `print` `E1111` context, branch `E1114` joins and unit payload `E1105` diagnostics in unbridged positions.
- Template precheck now gives non-completing (`Never`) value-position branch expressions the same context fallback type as the ordinary checker (`fallback_value_type` shared in `operand_context.rs`), aligning `?` (`E1132` vs `E1133`), unary/binary operand (`E1104`), field base (`E1119`) and `match` scrutinee diagnostics when the surrounding expression is not delegated to `PlainBridge`; `Result`-typed operands reaching unary/binary operator checks now report the same `E1104` instead of being skipped by an extra precheck exemption.
- Template precheck now checks field projection bases (`base.name`) in `Context::Value` and resolves record, scalar, unit, variant and branch base types (including nested field projections) so unbridged template expressions report the same `E1119`/`E1117` errors as ordinary functions.
- Shared `print_condition_arg_error` between `Checker::condition` and template condition precheck so invalid `print(...)` conditions report the move-to-statement repair step after inner argument errors on both paths.
- Aligned generic template precheck binary operator checks on unbridged expressions with `Checker::check_binary`: share `name_wrong_sibling` help for non-equality operators and pass checked left-operand types into right comparison peer contexts.
- Fixed template precheck reporting undefined variables inside call arguments with the wrong position/operator context (or extra enclosing-step help) due to an eager `UnknownScan` pre-pass that bypassed expression context propagation.
- Fixed generic template precheck reporting `E1130`/`E1131` `Result` exit errors and parenthesised discard locations at inner leaf expressions instead of the outermost position (`result_outer_loc`), and aligned outer `PlainBridge` forwarding positions.
- Share `check_call` argument-error wrapping (`E1008` unit-function value hint and enclosing position step via `call_argument_error`) between the ordinary `Checker` and template precheck for concrete non-`T` parameter and return positions, without fabricating `Int` return types for `-> T` template calls.
- Check subexpressions of `if`/`while` conditions involving `T` for their own inner errors (`E1001`, `E1103`, etc.) before reporting the `Copy`-bound `E1137` condition error, matching `Checker::condition` and the operator walkers.
- Reject implicit discard of `T` and `Option<T>` values (discarded block/`if`/`match` tails `{ t }` and unreachable tails after infinite loops `loop { continue; } t`) at definition-site precheck with `E1112` (naming the symbolic type label, never an `Int` placeholder, and offering `return` help only when it matches the symbolic return type), instead of letting uncalled templates pass until instantiation.
- Place each `match` arm's pattern payload binding and top-level `let` statements in the same precheck scope frame (as in `Checker::match_arm_body`), so `Some(v) => { let v = ...; }` reports duplicate binding `E1009` instead of silently treating it as nested-block shadowing.
- Preserve non-call uses of a generic template's name (`E1008` as value or assignment target, `E1120` as named-field constructor) in non-generic functions before monomorphization erases template declarations, instead of misreporting `E1001`/`E1002`, while respecting local shadowing and never faking an `Int` `0` sample for type-parameter parameters.
- Align template definition precheck order with the ordinary checker for assignment targets and mutability (`E1106`/`E1001` before right-hand side, collision-free local suggestions), record constructor names and per-field shape before values, `missing_fields` at the closing parenthesis, case payload shape before payload expressions, and positional record calls, without faking `Int` samples or types in `E1120`/`E1007` help.

- Generic precheck now resolves local `let` type annotations before checking (or bridging) their initializers, matching `Checker::let_statement` ordering after `E1009` shadow checks: unknown record names (`E1011`), bare `Result`, and `Result<T, E>` stored in `let` (`E1130`) on annotations like `let u: UnknownRec = t;` are reported on the annotation itself rather than being skipped when the initializer mentions `T` and falling through to `E1137`/`E1138`. Annotations mentioning the template's `T` (`T`, `Option<T>`) validate their remaining concrete shape with `T` temporarily mapped to `Int` (never substituting `Int` into expression type inference), so valid symbolic annotations still pass. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Generic precheck's `PlainBridge` plain-safety rule for variable references (`expr_plain_safe`) now distinguishes local bindings from unbound names: names present in `env` must still have a known concrete non-`T` layout (so symbolic `T` or unknown-type locals with bridge placeholder layouts are never delegated), whereas names **absent** from `env` (undefined variables, function names, record/variant names used as values) are also absent from the bridge's synced scopes and are now delegated to the ordinary `Checker` verbatim. Previously any expression mentioning an undefined variable fell back to the symbolic precheck's duplicated operator/call walker, losing ordinary checker's sibling-operand repair hints (for example `missing + true` or `true + missing` omitted "and replace the other operand of the enclosing operator with an `Int` expression"). Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Generic precheck now resolves a call's callee and argument count before checking argument subexpressions and checks arguments in per-parameter order (inner errors then parameter-type fit), matching `Checker::check_call` (REQ-024). Previously an `E1103` arity mismatch on a template or plain call lost to inner errors in its arguments, and `f(true, missing)` reported argument 1's `E1001` before argument 0's `E1101`. Template-call `E1103` (`check_template_arity`) and bare template-name `E1008` (`function_used_as_symbolic_return`) no longer coerce a `T`-dependent return type into a placeholder `Int` (`ast_type(T)`) or `Unit` (`resolve_type_pos` fallback), so help never claims a `-> T` template returns `()` or fabricates `Int` results, and `parenthesised` is honored on template `E1103` helps. `Context::SymbolicParam` is split out from `ConsumeResult`/`PropagateResult` in `E1008`/`E1007`/`E1002` help builders so type-parameter positions never recommend declaring or calling a `Result`-returning function. Argument undefined-name pre-checks now use `UnknownScan` (aware of template names so bare templates are `E1008`, never `E1001`) with the argument position context (never claiming `Int`/`Bool` for `T` parameters), keeping `E1001` ahead of `E1138` inference failures. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Generic precheck no longer treats `PlainBridge`-synced placeholder `Int` local layouts as real `Int` types inside diagnostic helpers. Placeholder bindings (`T` or unknown-typed locals synced into `PlainBridge` scopes for shadowing/mutability identity) now carry an explicit `placeholder_ty` flag on `Checker`'s `Binding` (`Binding::known_type()` returns `None` for them), and `Checker` carries the template's `type_param` name so `probe_type` (equality/operator peer types and `==` operand context), `let_init_use_mismatch` (`VisibleScope`), and `name_use_in` (`syntactic_type`, `binding_type_hint`, template call argument positions, and sibling equality operands) never infer `Int` from a symbolic `T` local, annotation, parameter or return type. In particular, `let mut b: Bool = 1; b = t; if b { ... }` in a `T`-returning template no longer suggests changing `b`'s annotation to `Int` from the symbolic write `b = t`. Ordinary checker behavior and M1 golden help strings are unchanged. No diagnostic codes change (still 72).
- Generic precheck no longer leaks `PlainBridge` placeholder layouts or placeholder `Int` return types into diagnostics. A visible local variable whose type is symbolic `T` or unknown (`BindingInfo.ty == None`) that is called (`x()`) or written as a constructor now reports `E1007` (`variable cannot be called`) instead of `E1002` (unknown function) or a bridge `E1007` help claiming it has type `Int`, and local names shadowing plain callees are no longer delegated to the bridge. Concrete local-variable-call (`E1007`), argument-count (`E1103`) and unknown-callee (`E1002`) checks in templates now use the actual position `Context` rather than hardcoded `Context::Value`. `discarded_value` (`E1112`) and `let` initializer use-mismatch (`name_use_in`) skip `return it` / return-type read hints when the enclosing return type is symbolic (placeholder `Int` in `PlainBridge`), so helps never propose returning a concrete value from a `T`-returning function. `name_use_in` now takes `Option<HType>` for the return-type hint (ordinary checker behavior unchanged). No diagnostic codes change (still 72).
- Generic precheck no longer delegates statement subtrees containing `return` or postfix `?` to `PlainBridge::statement` when the template return type mentions `T` (where the bridge holds an `HType::Int` placeholder return layout). Previously a nested block such as `{ return 1; }` in an uncalled `fn bad<T: Copy>(t: T) -> T` bypassed return checking against `T` (silently passing even under `T = Int`), and `{ return Option::None; }` in `-> Option<T>` was wrongly checked against placeholder `Int`. Statements hitting a placeholder return type now always run through the symbolic precheck walker; top-level `Stmt::Return` is never bridged. Regression tests cover uncalled and instantiated error codes/locations plus valid nested symbolic returns. No diagnostic codes change (still 72).
- Generic template precheck now classifies value types through an explicit five-state `TypeState` (`Concrete`, `Symbolic`, `Unit`, `Never`, `Pending` in `generic/type_state.rs`) shared by `T` inference, `Copy` bound assignment/let checks and return completeness checks, removing the remaining `HType::Int`/`Type::Int` placeholders (`htype_to_type`, `-> T` return/bare-return/`?` labels that previously reported `Int` or `()` now name the written type such as `T` or `Option<T>`). Fixes a PR #610 regression where `find_unknown_var` treated unannotated `let` locals (whose temporary scan `BindingInfo.ty` is `None`) as undefined `E1001` by checking binding existence (`env_has`) rather than known type. Adds the three-suite generic precheck test matrix (legal definitions, illegal definitions with exact code + line/column, instantiation consistency across `Copy` types) and never-vs-unit argument differential tests. No diagnostic codes change (still 72).
- Generic template precheck now uses persistent lexical scope frames (`generic/env.rs`) with append-only insertion logs and incrementally syncs only new bindings into the cached `PlainBridge` instead of clearing and re-inserting every visible scope (`O(N)` total bridge insertions for N bridge statements rather than `O(N^2)`), and `statement()` bridge calls run in a dedicated temporary innermost scope so their declarations never touch synced persistent frames. Scope pushes and clones are pointer-only instead of deep-copying `HashMap`s, unannotated `let` bindings whose initializer type is not independently known are recorded as unknown (`Option<Type>`) rather than `Int`, and bridge safety checks never read or assign to `T`-typed or unknown-type locals through a placeholder layout. No diagnostic codes change (still 72).
- Generic `Copy`-bound template precheck and `if` control-flow consistency fixes: symbolic `T` tail types can no longer escape concrete return or branch expectations through nested blocks, `if` or `match` (`E1137`); symbolic `T` positions no longer pass an `Int` placeholder into the plain-checker bridge (`id(true)` inside a template is no longer rejected with `E1101`), while unit values and inner concrete errors are still caught and parameter shadowing (`E1009`) is checked before bridge delegation; `Option<T>` assignment from `Option::None` uses the target container type rather than an `Int` fallback; never-completing blocks passed to `T` parameters are no longer classified as unit; and `if_flow` now respects `cond_flow.next` so a condition that always exits (such as `if ({ return 7; }) { ... } else { ... }`) stops branch/`else` reachability and unreachable `break` propagation. Plain-checker bridge instances now reuse the template's cached `BodySummary` instead of rescanning the whole function body, and generic soundness tests assert legal templates are never silently rejected at definition time. No diagnostic codes change (still 72).
- Operator type-error help (`E1104`) no longer hardcodes `Int` or `Bool` as the required position type when an operator sits in a record or closed-variant position (such as `let p: Point = -true`, `!1` or `1 && 2`, or a `-> Point` tail/`return`): unary and binary position help now name the actual expected type (`operand_article`/`type_article`), offer no partial mechanical operand replacement, and `outer_need_step` generalizes its position-replacement clauses beyond scalar `Int`/`Bool` (REQ-072). No diagnostic codes or M1 scalar golden help strings change (still 72 codes).
- Diagnostic help composition now routes through one shared sentence-join rule (`HelpJoin` / `join_help` in `diag.rs`) for `and`, `then`, and pre-connected comma clauses. Appending an empty, whitespace-only or bare-period clause with `append_help`/`append_then_help` no longer produces malformed text such as `, then .` or trailing double spaces, and leaves the diagnostic (including its structured repair actions) unchanged; nonempty clauses trim surrounding whitespace and trailing periods so the sentence still ends with one period. Rewritten binary-operator help now carries a `Diagnostic` through context composition (`push_then_help` / `push_instead`) instead of re-trimming and re-formatting `help` strings locally, and `sema/check/operator_diagnostic.rs` is split by role into `operator_diagnostic/{unary,operand,binary,record,position}.rs` (below the 1200-line cap, removed from `file_caps`). No diagnostic codes or golden help strings change (still 72 codes).
- Semantic `E1101` call-result position help no longer hardcodes `use an Int expression ... because the call returns a Bool` (or `compare its result` for non-`Int` results) for every non-`Bool` position: the appended step now names the actual needed expression type (`operand_article(needed)`) and the call's real result type (`result.name()`), so record and `Option` mismatches do not produce contradictory repair advice (REQ-072). No diagnostic codes or locations change (still 72).
- M2 generic template precheck now delegates concrete non-`T` subexpressions nested inside `T`-dependent contexts (value block tails, branch tails, call arguments, `let` initializers, field receivers and `print` arguments) to the ordinary checker bridge. Previously such subexpressions could escape definition-site checking (for example `main(x: 1)` inside `{ let k = main(x: 1); t }` in a `-> T` template) or trigger misleading symbolic type errors such as `Option<main>`; `E(1)` now reports `E1018` (variant name used as a value) and named-field construction of a function name reports `E1120`. Generic instance cache keys also resolve `T` to its `TypeId` without falling back to `Int` on unresolved types and substitute the original `Type` locations. No diagnostic codes change (still 72).
- M2 bounded generic type parameter names can no longer reuse `Copy`, `Option`, `Result`, `_` or the name of a `record`/`variant` declared in the same file: such names are rejected with `E0201` at the type parameter name so written type references and monomorphized `T` substitution cannot be confused. Ordinary value bindings (such as `let T = 1;`) are unaffected. No diagnostic codes are added or removed (still 72).
- Internal M2 resource CFG lowering for postfix `?` (`sema::resource`): `?` now lowers to an explicit success/failure branch after evaluating its operand once, with the failure branch leaving all open lexical scopes in reverse declaration order and returning early instead of falling through linearly to subsequent statements; nested scopes, short-circuit operands and multiple `?` expressions are covered through the analyzer, independent cleanup verifier and trace interpreter. Internal model only: no source syntax or diagnostic codes change (still 68).
- M2 step 08 follow-up correctness fixes: malformed `Result<T...` type arguments containing nested `<` (such as `Result<Int<Option<Bool>`) no longer loop forever in the parser's wrong-arity recovery; an explicit `return { Result::Ok(...) };` (and grouped `if`/`match`/parenthesised expressions in `return` or function tail positions of a `Result`-returning function) now forwards the declared `Result` return type to `Result::Ok`/`Result::Err` instead of reporting `E1135`; and AST spans of `.field` projections now end at the end of the field name (not at `.`) so repair actions and span-based tools cover the whole projection. No diagnostic codes change (still 68).
- Record, variant and `Option<T>` layout nodes (and their field/case arrays) as well as AST `Option<T>` inner types are now canonically interned by structure: repeated compilations or parses of the same types reuse one process-wide static instance instead of calling `Box::leak` on every run (P2-05). Public language and diagnostic codes are unchanged (still 61).
- Backend return lowering never synthesizes a default `0` (or returns from an aggregate `sret` function without initializing its destination buffer) when a non-unit path has not produced a value: non-unit `return;` IR nodes and function exits where `completes_normally` is false lower to a trap, while unit-returning fallthrough is unchanged. No diagnostic codes change (still 61).
- M2 and M1 correctness fixes for step 04-06 semantics: control-flow analysis now evaluates the operand of `return expr;` before treating the statement as returning, so a `break` or `continue` inside an `if` or block expression operand (such as `return if stop { break; } else { 7 };`) reaches the enclosing loop rather than being reported as function exit (rejecting such non-returning loop paths in non-unit functions with `E1107`, while keeping `continue` paths legal); under M1, functions and other identifiers named `Option` are no longer rejected with M2's `E1016` (`Option` is reserved only for record and variant declarations under `--edition=m2`); `Option<T>` pre-collection no longer builds an extra `Option<Option<T>>` wrapper (which wrongly produced `E1014` near the 65536-byte layout limit); and `E1103` argument-count help no longer suggests printing a record or variant result (which would fail with `E1108`), naming `discard` or binding instead. No diagnostic codes change (still 61).
- Resource analysis and verification correctness fixes (internal step 07 model): HIR `Stmt::Let` now records the checked `mutable` flag so resource analysis no longer infers immutability from assignment scans (fixing false `internal error` rejections of valid `let mut` assignments inside value blocks, `if` expressions and `match` arms); `match` resource CFG lowering now connects every arm including the last into the branch graph and avoids orphan cleanup blocks after early exits; plain reads conflict with active exclusive loans and exclusive loans on immutable bindings are rejected; the independent resource verifier now computes its own fixed-point owner states along control-flow edges and checks reported `in_states`/`out_states` and cleanups against them; and per-scope declaration ordinals, sparse move-site tracking, worklist iteration and type-class/layout caches remove repeated full scans. Public language and diagnostic codes are unchanged (still 61).
- Code generation of M2 aggregate values and nested `print` calls (RFC 0006 value-copy semantics): call arguments of record or variant type are now copied into their own storage at the moment they are evaluated (instead of passing the binding's address and observing later arguments' mutations); record constructors evaluate and store each field in order before evaluating the next field; `match` case payload bindings copy aggregate payloads into independent local storage so reassigning the scrutinee inside an arm cannot mutate the bound payload; and `print` argument staging slots are now shared per simultaneously active `print` nesting depth rather than one slot per function, so a nested `print` inside an outer `print`'s argument no longer overwrites the outer `print`'s already-evaluated arguments. Sequential `print` sites at the same depth still share one slot. No diagnostic codes or M1 rules change.

### Added
- M2 design decisions for step 09 (text and collections) are recorded in RFC 0005, RFC 0007 (`REQ-010`) and the delivery plan: call-scoped loans with `inout`, `take` and `move`, view non-storage rules, text/byte/array/vector value classes and layouts, `Utf8Error::InvalidSequence(Int)` decoding, and non-unwinding status-70 runtime traps for bounds, text boundary, byte range and allocation failures (all under `--edition=m2` only, owner decision 2027-01-02 without comment period). No diagnostic codes change (still 72).
- Add cross-feature native AOT differential tests (compiler/tests/generic_recursion_bool_aot.rs) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64 (expected stdout verified offline with a standalone Reef subset interpreter and an independent AST monomorphizer): non-generic recursive helpers (`fib`, `gcd`) interleaved with generic `Int`/`Bool` pass-through templates under short-circuit `&&`/`||` guards with observable `print` side effects; simultaneous `T = Bool` and `T = Option<Bool>` instantiation of selection templates producing `Option<Option<Bool>>` peeled by nested `match`; and three-stage generic `Result` accumulation bridges mixing `?` and explicit `match`/`return Result::Err(...)` into `Result<Acc, StepErr>`.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_option_dual_instant_aot.rs`) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64. (expected stdout cross-checked offline with a standalone Reef subset interpreter and an independent AST monomorphizer): simultaneous `T = Int` and `T = Option<Int>` instantiation building two-level `Option` values through `flatten` and `merge_opt`; cross-domain `Result` error mapping (`ParseErr` and `IoErr` bridged into a user variant error hierarchy) inside generic templates combining `?` with explicit `match` and `return Result::Err(...)`; and diverging `continue`/`return` exits inside generic loops combined with `match` literal/wildcard value joins and nested block scopes.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_record_variant_aot.rs`) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64 (expected stdout cross-checked offline with a standalone Reef subset interpreter and an independent AST monomorphizer): nested concrete records (`Rect` of `Point`) and user variants (`Shape`) built and matched alongside generic `T: Copy` pass-through helpers; `T` itself instantiated as a user variant (`Node` carrying `Point` payloads) through builder templates with field projections and `match`; and integer/boolean literal patterns with wildcards in generic selection loops.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_option_loop_bridge_aot.rs`) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64 (expected stdout cross-checked offline with a standalone Reef subset interpreter and an independent AST monomorphizer): two-level nested `Option<Option<T>>` construction inside branch joins and peeling through nested `match` arms across `Int`/`Bool`/`Pair` instantiations; bridging `Option<T>` into `Result<Item, EKind>` through chained templates and consuming with immediate `match` across `Ok`, `NotFound`, `Retry` and `Invalid(n)` outcomes; and nested `loop`/`while` control flow combining `break`/`continue` with generic value selection.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_result_branch_aot.rs`) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64 (expected stdout cross-checked offline with a standalone Reef subset interpreter and an independent AST monomorphizer): direct `Result` forwarding from `return`, function tails and value-block tails through nested `if`/`match` branches across `NetErr`/`IoErr` mapped into `AppErr`; mixing postfix `?` propagation with explicit `match`/`return Result::Err` paths in loops covering `Ok`, `AppErr::KE(KErr::K1)`, `AppErr::KE(KErr::K2)` and `AppErr::Limit`; and side-effect evaluation order across call arguments, binary operands, short-circuiting `&&`/`||` conditions and value-block tails.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_template_chain_aot.rs`) comparing generic `T: Copy` programs against zero-generic monomorphic counterparts on Linux x86-64 (expected stdout cross-checked offline with a standalone Reef subset interpreter and an independent AST monomorphizer on both sources): nested calls between multiple templates with `Option<Option<T>>` construction and peeling across `Int`/`Bool`/`Pair`/`State`/`Option<Int>` instantiations; a multi-domain `Result` pipeline translating `AErr`/`BErr` into `Dom` and propagating through `?` inside a loop alongside `T: Copy` state accumulation across `Ok`, `A(Denied)`, `B(Broken)`, `B(Full)` and `Dom::Overflow` outcomes; and short-circuit `||`/`&&` side-effect ordering combined with `match` payload bindings hiding parameter names and inner-block `let` bindings hiding those payloads.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_option_nesting_aot.rs`) comparing generic `T: Copy` programs against handwritten zero-generic monomorphic counterparts on Linux x86-64 (expected stdout cross-checked offline with a standalone Reef subset interpreter on both sources): `loop`/`break`/`continue` state machines combining nested `match` on user variants with early `return` inside value `match` arms; `T` instantiated as `Option<Int>` or `Option<Point>` so generic `Option<Option<U>>` positions become three-layer nested `Option` layouts; and three- versus four-level nested `Option` peeling across `match` joins.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_namespace_tree_aot.rs`) comparing generic `T: Copy` programs against handwritten zero-generic monomorphic counterparts on Linux x86-64, with expected stdout verified offline by a standalone Reef subset interpreter: function/variable namespace separation (`REQ-024`) with local bindings sharing function names and nested `let` block shadowing (`REQ-023`); recursive generic `Option<T>` search trees with `match` joins and short-circuiting; and nested user-variant payload `match` inside templates combined with `discard` of `T` values and `Result` `?` propagation across `Ok`, `Limit`, `Timeout` and `Refused` outcomes.
- Add three cross-feature native AOT differential tests (`compiler/tests/generic_option_result_state_aot.rs`) comparing generic `T: Copy` programs against zero-generic handwritten monomorphic specializations and independent reference-simulated stdout: `Option<T>` state-machine loops with `match` payload bindings shadowing parameter names and nested-block shadowing, multi-domain `Result` `?` chains translating `NetErr`/`DiskErr` into nested `AppErr` variants with side-effecting short-circuit conditions, and nested `Option<Option<T>>` context joins.
- Add three cross-feature native AOT differential tests (`compiler/tests/generic_flow_combos_aot.rs`) comparing generic `T: Copy` programs with zero-generic monomorphic equivalents and independent Python-simulated stdout: loop-carried `T`/`Option<T>` banks with `break`/`continue` and inner-block shadowing across four `T` types, concrete `Result` `?` propagation with `NetErr` -> `AppErr` error-domain translation and short-circuit side effects inside a generic function, and recursive generic `Option<T>` swapping composed with user-variant constructors and `match` scorers.
- Add cross-feature native AOT differential tests (`compiler/tests/generic_scope_result_flow_aot.rs`) comparing generic `T: Copy` programs with handwritten zero-generic specializations on native Linux x86-64 executables and an independent reference simulator: side-effecting short-circuit operands (`&&`/`||`) wrapping `Option<T>` helper templates across `Int`/`Bool`/record/variant instantiations, loop-carried `Option<T>` state with nested `match` and integer-scrutinee branching over four type shapes, concrete `Result` `?` propagation and `match`-based error-domain translation inside a generic function, and inner-block shadowing of aggregate `Option`/`T` locals recovering outer `T` bindings.

- Add native AOT differential tests covering type-preserving generic self-recursion, namespace and value shadowing across functions/records/variants, generic template calls composed with Result propagation, and recursive calls wrapping nested Option<T> values through multiple templates.
- Added native Linux x86-64 AOT differential tests (`compiler/tests/generic_layout_scope_aot.rs`) covering `T` instantiated as `Option<Int>`/`Option<Point>` (nested `Option<Option<...>>` tag and payload separation), inner-block and `match` payload-binding shadowing of outer locals with `Point`/`Shape` `T` instantiations, `Result` forwarding through `if`/`match`/block tails with `?` on a value `if` operand, and short-circuit `&&`/`||` loop control flow across generic instantiations against pure monomorphic equivalents. No diagnostic codes change (still 72).
- Add native AOT differential execution tests (`compiler/tests/generic_aggregate_aot.rs`) comparing generic `T: Copy` programs instantiated with 3-field records, nested records, multi-payload variants, `Int` and `Bool` against handwritten monomorphic specializations on exit status, stdout and stderr. Cases cover nested `Option<T>` / `Option<Option<T>>` branch selection, loop-carried mutable `T` state with `continue`/`if` joins, and `Result` propagation (`match` plus `?`) with exact side-effect ordering on early error return. No compiler behavior or diagnostic codes change (still 72).
- Add native AOT differential execution tests (`compiler/tests/generic_precheck_aot.rs`) comparing generic `T: Copy` programs against handwritten monomorphic specializations on exit status, stdout and stderr, exercising the definition-precheck rules aligned in #651 (symbolic block `Option::None` tails), #655 (left-to-right sibling `Option` context in branch joins) and #658 (deferred `Option::None` template argument recheck after type inference). No compiler behavior or diagnostic codes change (still 72).

- M2 bounded functions with a single `Copy` type bound under `--edition=m2` (RFC 0006 step 10 decision, `compiler.md` `### Generic functions`, RFC 0008 `REQ-208`): `fn name<T: Copy>(...)` declares one `Copy`-bounded type parameter, inferred by structural agreement across `T`/`Option<T>` argument positions (never from the return position) and checked once at the definition against only what `Copy` guarantees. Concrete instances are monomorphized before ordinary type checking (reusing repeated calls, omitting unused candidates, capped at `MAX_GENERIC_INSTANCES` = 1024 per program). Adds M2-only diagnostic codes `E1137` through `E1140` (registry grows from 68 to 72 codes; M1 corpus `CASES` stays 143). M1 rejects `<` after a function name with `E0201`.
- M2 `Result<T, E>` typed failure and postfix `?` propagation under `--edition=m2` (RFC 0006 step 08 decision and RFC 0007 `REQ-008`): `Result<T, E>` in function return types with cases `Result::Ok(v)` (tag 0) and `Result::Err(e)` (tag 1), exhaustive `match` over `Result`, postfix `?` returning `T` on success and returning `Err(e)` early on failure when the enclosing non-`main` function returns `Result` with the same error type `E`, forwarding of identical `Result` values in `return` and tail positions (including value blocks and `if`/`match` branch tails), and must-use rules rejecting `Result` storage, implicit or explicit `discard` and `print`. Adds M2-only diagnostic codes `E1130` through `E1136` (registry grows from 61 to 68 codes; the M1 corpus `CASES` stays 143 cases). Under M1, `?` remains `E0101` and `Result` an ordinary identifier.
- M2 step 07, internal resource analysis and cleanup verification (`docs/design/m2/ownership.md`, delivery plan step 07): new internal module `sema::resource` with root places and field projections (`PlacePath`), shared/exclusive loans (`LoanKind`), explicit control-flow graph blocks and labeled edges, forward fixed-point move-state analysis (`Uninit`/`Live`/`Moved`/`MaybeMoved`) and loan-conflict checking, reverse-declaration-order scope cleanups (with `conditional` live-flag releases for `MaybeMoved` owners), an independent cleanup/layout/CFG verifier, and a test-only owner interpreter with unique allocation ids and observable release traces. Wired into the build pipeline for checked HIR functions. This step adds no source syntax, reserves no keywords, adds no diagnostic codes (still 61) and changes no M1 behaviour; public heap types and borrowing syntax remain subject to RFC 0005.
- M2 step 06, closed variants, `Option<T>` and exhaustive `match` for the M2
  edition (RFC 0006 `REQ-002` to `REQ-005` and `REQ-006` scrutinee part, and
  RFC 0007 `REQ-009`, accepted for `--edition=m2` on 2026-12-30):
  `variant Name { Case, Case(Type), ... }` declares a nominal closed sum
  sharing the function/record name namespace (`E1010`, `Option` name
  reserved `E1016`), with unique cases (`E1015`), acyclic layouts (`E1020` for
  cycles through variants or `Option`; pure record cycles remain `E1013`),
  1024-case and 65536-byte limits (`E1014`) and layout `8-byte tag + aligned
  payload`. Cases are constructed as `Variant::Case` or `Variant::Case(v)`
  (`E1017` wrong payload shape, `E1019` unknown case, `E1018` variant name as
  value, `E1128` non-variant qualifier). Built-in `Option<T>` has `None` (tag 0)
  and `Some` (tag 1), written `Option::None` (requires expected `Option<T>`,
  else `E1021`) and `Option::Some(v)` (infers `T` or checks against expected).
  `match scrutinee { pattern => { ... }, ... }` works as an expression with
  typed joins (`E1129` arm type mismatch, `E1105` unit arm) or as a statement.
  Patterns cover case paths (`Variant::Case` or one identifier binding for
  the payload), `true`/`false`, integer literals and `_` (only final on
  `Int`). Patterns and coverage are checked before arm bodies: wrong pattern
  type `E1122`, redundant case/literal `E1123`, missing cases / missing `Int`
  `_` `E1124` at `match` listing missing cases, wildcard on closed type
  `E1125`, unreachable arm after `_` on `Int` `E1126`, and payload pattern
  shape errors `E1127`. At runtime the scrutinee runs once and only the
  matching arm executes, with payload locals scoped to their arm. Variant
  and `Option` values copy by value, pass/return through caller-owned
  storage, and reject operators (`E1104`) and `print` (`E1108`). `variant` and
  `match` are reserved under M2 only, and `::` and `=>` are tokens under M2
  only; the M1 edition is unchanged. The registry grows from 46 to 61 codes
  (all 15 new codes exercised by `every_registered_code_is_exercised`; corpus
  `CASES` stays at 143). Tests: `lexer::tests::m2_edition_lexes_double_colon_and_fat_arrow`,
  `parser::tests::m2_edition_parses_variants_options_and_match`,
  `sema::tests::m2_variants_resolve_layout_and_option`,
  `sema::tests::m2_variant_declaration_and_construction_errors`,
  `sema::tests::m2_match_coverage_unreachable_and_types`,
  `tests/cli.rs::edition_option_selects_a_profile` and
  `tests/e2e.rs::m2_closed_sums_and_exhaustive_match_through_aot`,
  `m2_match_scope_and_diverging_arms_through_aot`.

- M2 step 05, nominal records for the M2 edition (RFC 0006 `REQ-001`,
  `REQ-006` and `REQ-007` for records, accepted for the M2 edition on
  2026-12-30): under `--edition=m2`, `record Name { field: Type, ... }`
  declares a nominal record type whose fields are `Int`, `Bool` or other
  declared records; values are constructed by naming fields in declaration
  order (`Name(x: 1, y: 2)`, one trailing comma allowed) and read with
  `base.field`. Layout is inline in declaration order with natural 8-byte
  alignment; scalar-only records copy by value on `let`, whole-record
  assignment, argument passing and return (through a caller-owned hidden
  destination pointer). A record name shares the function namespace
  (`E1010`), unknown types are `E1011`, duplicate fields `E1012`,
  recursive layouts `E1013`, and field/size limits `E1014`. Construction
  and projection errors are `E1115` (missing fields), `E1116` (field out
  of order), `E1117` (unknown field), `E1118` (duplicate field),
  `E1119` (field access on a non-record), `E1120` (positional record
  arguments or named function arguments) and `E1121` (record type name
  used as a value). Same-shaped records with different names mismatch as
  `E1101`; records have no operators (`E1104`) and cannot be printed
  (`E1108`, now reachable under M2 and exercised by the binary; still
  unreachable in M1). `record` is a reserved word under M2 and `.` is
  lexed as a token only under M2 (via `lexer::lex_with_edition`); the M1
  edition is unchanged (`record` is an ordinary identifier, `.` is
  `E0101`, record syntax is `E0201`, and `E1108` is unreachable).
  Paired tests: `lexer::tests::m2_edition_lexes_dot_and_m1_rejects_it`,
  `parser::tests::m2_edition_parses_record_declarations`,
  `parser::tests::m2_edition_parses_record_construction_and_fields`,
  `sema::tests::m2_records_resolve_nominal_types_and_layout`,
  `sema::tests::m2_record_declaration_errors_are_reported`,
  `sema::tests::m2_record_cycles_are_rejected`,
  `sema::tests::m2_record_field_limit_is_enforced`,
  `sema::tests::m2_record_size_limit_is_enforced`,
  `sema::tests::m2_record_construction_checks_fields`,
  `sema::tests::m2_record_field_access_and_print_are_checked`,
  `sema::tests::m2_record_operators_and_type_names_are_checked`,
  `sema::tests::m2_record_values_copy_and_assign_as_a_whole`,
  `tests/cli.rs::edition_option_selects_a_profile`,
  `tests/diagnostics.rs::every_registered_code_is_exercised`, and
  `tests/e2e.rs::m2_records_pass_and_return_through_aot`,
  `m2_nested_records_evaluate_fields_left_to_right`,
  `m2_records_flow_through_loops_ifs_and_returns`,
  `m2_record_traps_stop_field_evaluation_in_order`. Docs:
  `docs/spec/diagnostics.md`, `docs/spec/lexical.md`, `docs/spec/io.md`,
  `docs/spec/semantics.md`, `docs/spec/conformance.md`,
  `docs/spec/cli.md`, `docs/rfcs/0006-m2-records-variants-matching.md`,
  `docs/development/m2-delivery.md`.

- M2 step 04, the grouping rule for the M2 edition (RFC 0007 `REQ-011`,
  accepted for the M2 edition on 2026-12-30): under `--edition=m2`
  parentheses affect grouping only, never validity. A parenthesised `print`
  or call is an expression statement like the bare call (`(print(1));`,
  `((print(1)));`, `(g());`), a string literal wrapped directly in
  parentheses is still a direct `print` argument (`print(("x"))`,
  `print((("x")))`), and a block-like `if` or block keeps its statement
  rule and its `E0201` semicolon rejection through outer parentheses
  (`(if true { print(1); });`, `({ 1 });`). A non-call expression statement
  stays `E0202`, a grouped value discarded implicitly is still `E1112` at
  the outermost parenthesis, and a grouped unit call or grouped string
  outside `print` keeps `E1105` and `E1109`. The M1 edition keeps
  rejecting `(print(1));` as `E0202` and `print(("x"))` as `E1109`
  unchanged. The parser and checker tests
  (`parser::tests::m2_edition_grouping_preserves_statement_validity`,
  `sema::tests::m2_edition_grouping_preserves_validity`),
  `tests/cli.rs::edition_option_selects_a_profile` and
  `tests/e2e.rs::m2_grouped_calls_are_statements_and_print_strings` pair the
  editions; docs: `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 04, value blocks for the M2 edition (RFC 0007 `REQ-001`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2` a block
  `{ ... tail }` is an expression wherever a value is expected (a `let`
  initializer, an assignment, a `return` operand, an argument, an operand,
  a condition, a branch tail and a block tail). The checker requires a
  value block to produce a value (a block without a tail or with a unit tail
  is `E1105` at its opening `{` or at the unit tail, a tail of another type
  is `E1101` at that tail), keeps the discarded rules for a block in a
  discarded or unit-expected position (a non-unit tail is `E1112`), and
  makes an expression that contains an always-exiting value `if` or block
  never complete normally unless it is a skipped short-circuit right
  operand. Code generation emits the block's statements and tail. The M1
  edition keeps a block a statement and rejects it where a value is
  expected; every M2 rule is paired with the M1 control and the CLI
  (`parser::tests::m2_edition_parses_value_blocks`,
  `sema::tests::m2_edition_checks_value_blocks`,
  `sema::tests::m2_diverging_expressions_do_not_require_a_tail_value`,
  `tests/cli.rs::edition_option_selects_a_profile`). Docs:
  `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 04, the explicit `discard expr;` statement for the M2 edition
  (RFC 0007 `REQ-002`, accepted for the M2 edition on 2026-12-29): under
  `--edition=m2` `discard` is a reserved word, so it cannot name a
  function, a parameter, a `let` binding or an assignment target, nor be
  read as an expression or a `print` argument, and such a use is `E0201`
  at the word. `discard expr;` is a simple statement, so it ends with `;`
  even directly before `}`; its expression is checked as a value position,
  so a non-unit value is evaluated and dropped, a `print` expression is
  `E1111`, and a unit expression is `E1105` (with a help that removes
  `discard`, and the parentheses of a grouped call). The implicit-discard
  help (`E1112`) and the M2 discarded-call help (`E1103`) also name
  `discard expr;`. Code generation emits the expression and drops its
  result. The M1 edition keeps `discard` an ordinary identifier; every M2
  check is paired with the M1 control, the CLI build and the e2e run
  (`parser::tests::m2_edition_parses_discard_statements`,
  `sema::tests::m2_edition_accepts_explicit_discard`,
  `tests/cli.rs::edition_option_selects_a_profile`,
  `tests/e2e.rs::m2_discard_statement_evaluates_and_drops_the_value`). Docs:
  `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 04, `if` as an expression for the M2 edition (RFC 0007 `REQ-001`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2` the
  parser accepts `if cond { ... } else if ... { ... } else { ... }` in
  every value position (a `let` initializer, an assignment, a `return`
  operand, an argument, an operand, a condition, a branch tail and a block
  tail), and a bare `if` without `else` used where the value is discarded
  stays a statement. The checker requires a value `if` to have an `else`
  branch (`E1113` at the `if`, whose help names the required type when the
  surrounding position or a checked branch fixes it), requires every
  continuing branch to produce the same type (`E1114` at the branch's tail
  expression, or `E1105` at its opening brace or unit tail when the branch
  produces no value), and ignores branches that always `return`, `break`
  or `continue`; the surrounding position or the first continuing branch
  fixes the type. A discarded `if` keeps the statement rules, so a non-unit
  branch tail is `E1112` and a semicolon directly after a bare `if`
  statement is `E0201` at that semicolon. Code generation joins the
  continuing branches in one Cranelift block parameter. The M1 edition keeps
  `if` a statement and rejects `if` as a value as syntax; every M2 check is
  paired with the M1 control, the CLI build and a dynamic diagnostic probe
  (`parser::tests::m2_edition_parses_if_expressions`,
  `sema::tests::m2_edition_makes_if_an_expression`,
  `tests/cli.rs::edition_option_selects_a_profile`,
  `tests/diagnostics.rs::every_registered_code_is_exercised`). Docs:
  `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 03, the discard rule for the M2 edition (RFC 0007 `REQ-002`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2`, the
  checker rejects a non-unit value discarded implicitly by an expression
  statement, by the discarded tail of an `if`, `while`, `loop` or bare
  block, or by the tail of a function body that cannot complete normally,
  with the new diagnostic `E1112` at the first token of the discarded
  expression (its outermost parenthesis when it is parenthesised). The help
  names the legal fixes — bind it with `let`, print it with `print(...)`,
  remove it, or return it when the enclosing function returns the discarded
  type (removing the function's tail if that return would leave it
  unreachable). A unit call, `print` and a unit tail stay accepted; the M1
  edition keeps discarding the value. The explicit `discard` statement
  named by `REQ-002` stays open for a later slice. Tests pair each M2
  rejection with the M1 control, the CLI build and a dynamic diagnostic
  probe (`sema::tests::m2_edition_rejects_implicitly_discarded_values`,
  `tests/cli.rs::edition_option_selects_a_profile`,
  `tests/diagnostics.rs::every_registered_code_is_exercised`). Docs:
  `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- The [source complexity baseline](docs/development/complexity.md) was
  refreshed to `606f8c2`: 29 files, 24,772 lines, 758 functions, and 3
  functions at or over 100 lines (all `#[test]` functions in `link.rs`);
  no production function is at or over the threshold.

- M2 step 03, the binding rule for the M2 edition (RFC 0007 `REQ-005`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2`, the
  checker rejects a `let` whose name is already bound in the same block and
  a `let` that shadows a function parameter, both with the new diagnostic
  `E1009` at the `let` name; a local in an inner block may still hide an
  outer local, and different functions may reuse names. The M1 edition keeps
  accepting both forms. `sema::check_with_edition` carries the selected
  edition, and the driver pipeline passes it to the checker. Tests pair each
  M2 rejection with the M1 control and a CLI build
  (`sema::tests::m2_edition_rejects_duplicate_and_parameter_shadowing`,
  `tests/cli.rs::edition_option_selects_a_profile`). Docs:
  `docs/spec/diagnostics.md`, `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 03, the comparison rule for the M2 edition (RFC 0007 `REQ-004`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2`, a
  comparison operator that is the direct operand of another comparison
  operator without parentheses is rejected with the new diagnostic
  `E0206` at the second comparison operator, and the help names the
  parenthesised grouping or the `&&` form without duplicating a call
  operand. `(a == b) == c` and `a == b && b == c` pass; the M1 edition
  keeps its left-associated comparisons and rejects `a < b < c` with
  `E1104`. `E0206` is registered in `docs/spec/diagnostics.md` and covered
  by `parser::tests::m2_edition_rejects_chained_comparisons` and
  `tests/cli.rs::edition_option_selects_a_profile`, with `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md` and
  `docs/development/m2-delivery.md` updated.

- M2 step 03, the semicolon rule for the M2 edition (RFC 0007 `REQ-003`,
  accepted for the M2 edition on 2026-12-29): under `--edition=m2`,
  `return`, `break` and `continue` must end with `;` even directly
  before `}`, so `fn f() -> Int { return 1 }` is rejected with `E0201`
  at the closing brace and a help that names the insertion. The M1 edition
  keeps accepting the omitted semicolon with unchanged diagnostics, and
  every other statement keeps its existing rule in both editions. Tests
  pair each M2 rejection with the M1 control and a CLI build of the same
  source (`parser::tests::m2_edition_requires_semicolon_before_closing_brace`,
  `tests/cli.rs::edition_option_selects_a_profile`). Docs:
  `docs/spec/cli.md`, `docs/rfcs/0007-language-consistency-pass.md`,
  `docs/development/m2-delivery.md`.

- M2 step 03, the first M2 language rule (RFC 0007 `REQ-006`, accepted
  for the M2 edition on 2026-12-29): under `--edition=m2` the parser
  accepts one trailing comma in a nonempty parameter list or call argument
  list (`fn f(a: Int,) {}`, `f(1,)`, `print(1,)`), including the
  declaration pre-scan the end-of-file completions read. The M1 edition
  keeps rejecting the same sources with the unchanged `E0201` diagnostics;
  an empty list (`f(,)`) and a second trailing comma stay rejected in both
  editions. The CLI pipeline now passes the selected edition to the parser.
  Tests pair each M2 acceptance with an M1 control, including a CLI build
  that fails without the flag, fails with `--edition=m1` at the same
  diagnostic and runs with `--edition=m2`. Docs: `docs/spec/cli.md`,
  `docs/rfcs/0007-language-consistency-pass.md`, `docs/development/m2-delivery.md`.

- M2 step 03, edition selection: `reef build` accepts
  `--edition=m1|m2`, one explicit language profile per invocation
  (`compiler/src/edition.rs`, `Edition::M1` default, `Edition::M2` for
  the profile of RFC 0008). RFC 0008 was accepted by the owner on
  2026-12-29 without a comment period because no external users depend on
  the project; the RFC index and `docs/spec/cli.md` (`REQ-080`,
  `REQ-085`, `REQ-089`) record the option, and the usage line and help
  text now name it. Both profiles share the frozen M1 front end, so
  `--edition=m2` currently changes no diagnostic or output. Unknown,
  empty, bare or repeated values are usage errors. New tests cover the
  accepted values before and after the input path and each usage error;
  `conformance.md` traces them to `REQ-085` and `REQ-089`.

- M2 step 03, source trivia (first slice): `compiler/src/lexer.rs` adds
  `TriviaKind` (`Whitespace`, `LineComment`), `Trivia { kind, span }` and
  `Lexed { tokens, trivia }`, and `lex_with_trivia(source)` returns the
  token list together with the whitespace runs and `//` comments between
  them in source order. Every byte of the source belongs to exactly one
  token span or one trivia span, so a formatter can reproduce the original
  text; `lex()` now delegates to it and returns the identical token list
  and first lexical error, leaving M1 behavior unchanged. Unit tests check
  token equality with `lex()`, gapless byte coverage, merged whitespace
  runs, comment spans ending before the line feed, CRLF trivia, and that a
  `//` inside a string literal is token text rather than a comment.

- The [source complexity baseline](docs/development/complexity.md) was
  refreshed to `12136b5`: 28 files, 22,485 lines, 699 functions, and 3
  functions at or over 100 lines (all `#[test]` functions in `link.rs`);
  no production function is at or over the threshold.

- M2 step 02, repair facts: the structured repair action set now includes
  `RepairAction::Replace { start, end, text }`, a half-open UTF-8 byte
  range replaced with text, and `ast::Expr` carries the `Span` from its
  first token to the end of its last token. Two diagnostics record their
  mechanical edits from the same computation as their help sentence, and
  tests apply the recorded actions and recheck the program: the
  end-of-file `let` initializer whose literal type differs from the
  annotation records the initializer replacement over `init.span` plus the
  `;` and closer append derived from the same owed-closer walk that
  renders the sentence (withheld when the shared tail and declaration
  rules refuse to append), and a unary operator whose operand has the
  wrong type records the literal replacement over the operand's span when
  the sentence names only that edit. Actions stay internal and out of the
  rendered text and JSON; every M1 diagnostic is unchanged.

- M2 step 02, binding facts: `hir::Function` now carries `binding_count` and
  `uses`, one `BindingUse` per resolved parameter, `let`, read and
  assignment in source order. Each entry records the `BindingId` of the
  declaration it resolves to (a shadowing `let` gets its own id, independent
  of the codegen slot), whether the use declares, reads or writes the
  binding, and the one-based location of the name. A test-only counter
  confirms each reference resolves once and the scope visits stay linear in
  the number of bindings (50, 100, 200 and 400 used bindings).

- M2 step 01, source identity: `compiler/src/source.rs` adds `Span` (a
  half-open `[start, end)` byte range) and `LineIndex` (the byte offset of
  every line start, mapping an offset back to the same one-based line and
  Unicode scalar column REQ-002 defines). `Token` in `compiler/src/lexer.rs`
  now carries the `span` of the bytes it was lexed from, and the end-of-file
  token has a zero-width span at the end of the source; `location` is
  unchanged, so M1 diagnostics and trap columns keep their values for tabs,
  CRLF, UTF-8 and end of file. New unit tests slice every token out of its
  source and check the line index against the lexer's own locations on those
  inputs.

- `scripts/measure_complexity.py` and `docs/development/complexity.md`:
  a reproducible, observational baseline for source size and function
  length (files, lines, functions and the functions at or over 100 lines,
  with the current numbers and the command to regenerate them). Linked
  from the development index and the navigation map.

- `docs/development/m1-review.md`: the M1 milestone review the delivery
  plan asks for. It names the reviewed revision (`f2ae8df`), records each
  M1 order's evidence as that revision had it, and lists the open gaps
  (other hosts, link-time determinism, the unreachable `E1108`, the
  observational measurement and the prose-only gap record) with what
  keeps each visible; later changes are recorded separately in its
  maintenance note. It cites no CI run link and makes no claim about a
  run's result, and says which checks run on every push or pull request
  and which only on manual dispatch. Linked from the delivery plan and
  the development index.
- M1 delivery-plan order 4: `docs/guide.md` now carries a repeatable task
  set. Each row names a fixture, the standard output the contract
  requires where the program builds and runs, and the test that produces it
  in CI; a `No stdout` row defers to its test instead. `repo-checks` fails
  when a named fixture or test stops existing, when fewer than eight rows
  remain, when a row is malformed or repeats a fixture-and-test pair, or
  when a row's expected bytes differ from every literal the named test
  asserts for that fixture's run through the supported source patterns. The
  ownership scan is a lexical model of the handled forms (a simple `let`
  initializer binds, a pattern `let` shadows, a header block is split from
  its body by a completed value, tuple and array assignment targets clear
  the name, and a loader counts only as the whole initializer); a construct
  outside them can still receive credit, so the scan checks the covered
  patterns rather than proving execution.
- Documentation index, M1 programming guide, design 0002, compiler
  development workflow, delivery plan and build measurement guide.
  Repository checks cover requirement references in the M1 guide and
  links to RFC records in the decision index.
- CI summaries for Rust test build time and disk use. Manual CI runs
  compare two profiles and check the Rust front end for Windows x86-64.

- Design document `docs/design/0001-initial-proposal.md`: goals, principles,
  open design questions with recommendations, development roadmap M0-M4,
  verification strategy, and review record for the initial design.
- Repository governance, contribution rules, and standards adopted on
  2026-12-20: `GOVERNANCE.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`,
  `SECURITY.md`, and `docs/STANDARDS.md`.
- RFC process and template under `docs/rfcs/`.
- Issue and pull request templates.
- `repo-checks` CI workflow validating repository files and pull request
  titles.
- The M1 vertical slice: specification under `docs/spec/`, and the `reef`
  compiler with lexer, parser, type checker, Cranelift-based code generator,
  system linker driver, and command line interface under `compiler/`.
- `compiler` CI job building the workspace and running the test suite on
  `ubuntu-latest`.
- Integration test suite under `compiler/tests/`: command line tests, a
  diagnostic corpus with text and JSON goldens, and end-to-end tests for the
  M1 language semantics, checked arithmetic traps, and print output.

### Fixed

- Each recorded repair action now carries an applicability: `RepairAction::Append`
  is `Applicability::MachineApplicable` (it only adds missing closing text)
  while `RepairAction::Replace` is `Applicability::RequiresReview` (it rewrites
  an expression and may drop a call's side effects even though the type
  checker proved the replacement fits). No automated applier runs yet; the
  classification keeps a future one from silently deleting behaviour
  (`diag::tests::repair_applicability_distinguishes_append_from_replace`).
  Design 0003 records the rule.

- Recorded mechanical repair actions no longer survive a further help step:
  `Diagnostic::push_help`, `append_help` and `append_then_help` drop the
  actions recorded so far when a nonempty clause is appended, because the
  edit the sentence first named is then only part of the repair and applying
  it alone would still fail (`fn main() { print(-true + false); }` no longer
  records only `true` -> `0` beside a help that names two edits). The M1
  rendered text and JSON are unchanged; tests pin the dropped action, the
  single-sentence action that stays, and the prose-only nested case
  (`diag::tests::help_appended_clause_drops_incomplete_repair_actions`,
  `sema::tests::appended_help_step_drops_the_partial_repair_action`).

- The test-only scope-visit counter now counts the scope entries a name
  lookup actually examines (it is charged inside the lookup loop) instead of
  charging the whole scope-stack depth before the walk starts. A name found
  in the innermost scope costs one entry however many nested blocks are
  open; the existing linear-growth test still passes, and a new test
  (`sema::tests::scope_visits_count_only_examined_scopes`) pins the exact
  count for an innermost binding, a body binding and a parameter under 12
  nested blocks.

- Ordinary compilation no longer allocates the trivia list: `lex` now runs the
  shared lexer loop in a tokens-only mode (`skip_trivia_only`) that consumes
  the same whitespace and line comments without recording them, so token
  positions and the first lexical error are unchanged while the normal build
  path allocates no `Trivia` items. `lex_with_trivia` keeps the full
  whitespace and comment list for a formatter.

- Under `--edition=m2` the `E1103` help and the end-of-file completions
  no longer move a value-returning call to a statement whose result would
  be discarded with `E1112` (RFC 0007 `REQ-002`): the statement, unit tail,
  unit `return` and unit-expected branches name printing or binding the
  result, and the argument-list completions for a value-returning call in
  those positions add that step and withhold the mechanical append. The M1
  edition keeps its wording and append actions unchanged; tests pair the
  M2 help with the M1 control (`sema::tests::m2_argument_count_help_names_consuming_a_value_result`,
  `parser::tests::m2_eof_help_consumes_a_value_returning_call`).

- The end-of-file append for a statement-position `zero(`, `print(` or
  `print` is now offered only when the program declares exactly one legal
  `main`. The pre-scan counts top-level `main` declarations, so a program
  with two of them (E1003), one with parameters or a return type (E1006), or
  none (E1005) stays prose-only: those declaration checks fail before any
  body is looked at, so closing the call could not make the program legal.
  The `fn main` and `fn main(` header appends follow the same rule from the
  other side: they are recorded only when the pre-scan has seen no `main`
  declaration yet, since appending a second one would fail E1003. The generic
  expected-token completion in `eof_completion()` now gates its append on the
  same `program_declares_legal_main()`: `fn other() { let v: Int = 1` stays
  prose-only until the program has one legal `main`. The same rule now also
  covers the other declaration checks the checker runs before any body: a
  repeated function name or a `print` declaration (E1003), a repeated
  parameter name (E1004) and a parameter list past the limit (E0205) all
  keep every end-of-file append prose-only.

- A `RepairAction::Append` applier now writes the text on a new line when
  the file ends inside a `//` comment (`fn zero() {} fn main() { zero( //
  note`), where text appended on the commented line would become part of
  the comment instead of completing the program. The action's contract and
  the test-side applier `RepairAction::apply()` in `diag.rs` now say so
  explicitly; the parser tests apply their recorded action through it
  instead of formatting the text by hand.

- The append action `RepairAction::Append` for a zero-parameter call cut off
  right after `(` is now recorded only when closing the call completes the
  whole edit: the call must be the statement-like expression itself
  (`Closer::Stmt` directly below its argument list), its result must fit its
  position, and no enclosing call or condition may be open. A unit call in a
  `let` initializer, an operator operand, another call's argument or a
  condition, and a call whose result is poured into a binary chain, all stay
  prose-only because the appended closers would not make them legal. Rendered
  help is unchanged.

- `codegen.rs` declares `memcpy` after the string-literal and trap-message
  data items again: the `generate()` split in #488 had moved `memcpy` ahead
  of them, which can change the symbol order and so the object bytes. The
  declaration order now matches the pre-split code (no behavior change
  intended; object bytes are back to the original order).

- A `let` that shadows a removed `main` parameter now hides it: a body
  whose only uses are the shadow needs no replacement binding, and an
  assignment to the shadow does not mark the removed parameter mutable
  (`fn main(x: Int) { let mut x = x; x = 2; }` names `let x = 0;`). The
  shadowing initializer still reads the parameter and a shadow inside a
  nested block ends with that block. One repair row joined the table (97
  rows in total) with one sema test.

- A `print` cut off before its `(` (`let x: Bool = print`) now names the
  move to a statement and the value the position needs, instead of only
  suggesting `()` which leaves `E1111`; a standalone `print` statement
  keeps the empty-argument completion, and `print(` in a value position
  reuses the same completion. One repair row joined the table (96 rows in
  total) with one parser test.

- A recursive call whose result feeds an operator inside a discarded
  nested-block tail (`if n > 0 { f(n - 1) + 1 }`) now keeps the return
  type: finishing the nested block's tail still requires `f` to produce a
  value. A bare call in a discarded tail (`{ f() }`) still names removing
  the return type. One sema test covers both cases.

- A whole-argument replacement now names the declared parameter type
  rather than an operator operand type: `pair(true != 1,` used to name
  `Bool` for the `Int` slot, which would still fail the check. The
  replacement is an `Int` value (`0`) as the slot requires, matching
  `pair(1 != true,`. One repair row joined the table (95 rows in total)
  with one parser test.

- An assignment to a parameter now names a mutable local that shadows it
  (`let mut a = a;`) at the start of the function body instead of asking to
  declare the binding as `let mut a = ...;`, which a parameter list cannot
  carry. Placing the shadow at the start keeps a loop that assigns the
  parameter terminating, where a per-iteration binding would reset every
  pass. One repair row joined the table (94 rows in total).

- An enclosing call frame past its declared arity now names removing the
  extra argument (`let z = n2(1, 2, n(1` with two parameters), and an
  enclosing unit call that feeds another call's argument list names its
  move to a statement and the value that slot needs (`take(u(n(1`,
  `let z: Bool = u(u(u(1`). Both were found by an expanded 200,000-program
  random scan; a replaced enclosing frame still names only its own edit.
  Three repair rows joined the table (93 rows in total) with one parser
  test.

- A trailing comma after an operand whose comparison result mismatches the
  parameter (`pair(1 != true, `) now names the argument replacement once:
  the operand-mismatch and argument-mismatch branches no longer both emit
  the same edit. One repair row joined the table (90 rows in total) with
  one parser test.

- Trailing-comma completion inside a condition names the move and the
  condition replacement once (`if 1 + u(1,` now matches the non-trailing
  path instead of saying to move the call before the statement), and a
  nested `print` inside such a condition no longer repeats the condition
  step. A nested unit call in a value position names the move before the
  enclosing call and the value that position owes (`let z: Bool = u(u(1,`),
  an over-full unit call in a value position names the move and the value
  (`let z: Bool = u(1, true`), a `print` inside a conflicting operator
  names the outer position's type (`let z: Bool = 1 + print(1`), and a
  trailing-comma nested argument names its type fix before the move
  (`print(u(true,`). Six repair rows joined the table (89 rows in total)
  with one parser test.

- A completion inside nested calls no longer repeats an inner step when an
  enclosing call frame is replaced as a whole: `b(b((1`, `b(b(true,` and
  `n(b(b(1` name the replacing frame once, and the frames outside it still
  check their positions against the replacement value (`let z: Bool =
  n(b(b(1` keeps the outer compare step, `if n(b(b(1` keeps the condition
  step). Two repair rows joined the table (83 rows in total) with one parser
  test.

- The fixed-seed random program generator in
  `compiler/tests/help_invariants.rs` now also draws `else` branches, nested
  blocks, `loop`, extra declarations and parameters, and runs 20,000
  programs; every rejected program still has to keep the diagnostic field
  rules.

- `compiler/tests/help_invariants.rs` gains a declaration-prefix matrix over
  function, parameter, return-type, body and statement prefixes cut off at
  end of file, checked against the same help invariants as the other
  matrices.

- `compiler/tests/help_invariants.rs` gains a fixed-seed random program
  generator (half the programs truncated at a character boundary): every
  rejected program must carry a registered code, a non-empty message and
  reason with the required punctuation, and help text without repeated
  phrases, misplaced punctuation or unbalanced code spans.

- The `REQ-072` conformance row now names the completion and checker tests
  added since the review33 pass: the operator-conflict, unit-call, value-tail
  and grouped-tail parser tests, the wrong-sibling and comparison unit-peer
  sema tests, and the three `help_invariants.rs` matrices.

- `compiler/tests/help_invariants.rs` gains a checker-side matrix over
  operator and comparison positions and nested shapes (calls, groups, unit
  calls, argument lists, value and tail positions), checked against the same
  repeated-edit, contradiction, punctuation and code-span invariants as the
  end-of-file matrices.

- A comparison whose unit operand's inner operator failed now rewrites the
  statement alternative with both edits: the moved call supplies a value of
  the inner operand type and the unit sibling is called as a statement and
  replaced too (`g() == g() + 1`, `g() + 1 == g()`, `let x: Bool = g() == 1 + g()`,
  and a parenthesised unit sibling is unwrapped first). One sema test covers
  the shapes.

- When a non-equality operator's operand fails and the sibling operand has
  another non-unit type, the checker help now also names replacing that
  other operand (`1 + g() + true` and `print(1 + g() < true)` name both
  edits, while `1 + g() + 2` and a help that already names the other operand
  are unchanged). One sema test covers the shapes.

- M2 preparation: RFC 0007 is opened as a draft for a language consistency
  pass before M2: `if` as an expression, rejecting implicitly discarded
  non-unit values, one semicolon rule, rejecting unparenthesised chained
  comparisons, limiting shadowing, trailing commas, fixed-width types and
  conversions, a closed result type, value-producing `match`, ownership
  markers at the call site, parentheses that only group, and an idempotent
  formatter. Each item is separately decidable; no M1 rule changes.

- `compiler/tests/help_invariants.rs` adds two combinatorial invariants over
  end-of-file completion help: a matrix of declarations, statement heads and
  cut-off tails is compiled and each rejected help is checked for a repeated
  or contradictory edit (a call, argument, comparison or operand write beside
  a whole-expression replacement, a doubled inner replacement, a repeated
  end-of-file phrase), misplaced punctuation and unbalanced code spans. A
  second matrix covers tail and group shapes the repair rows do not pin.

- A grouped value tail names its inner replacement once: the tail text already
  names replacing the value inside the parentheses (or the unfinished
  parenthesised expression) when the inner value does not fit the declared
  return type, so the prefix is not repeated (`fn f() -> Bool { (1` and
  `(n(1)` name the replacement once, `(print(1)` and `(u(1)` name the
  `print(...);` replacement once). One parser test covers the shapes.

- A completion inside an enclosing operator whose result conflicts with the
  value position now names only the whole-expression replacement: the inner
  call replacement, comparison or argument replacement repairs an expression
  that the replacement discards, so it is dropped (`1 + b(1` with a `Bool`
  call in a `Bool` slot names `true`, `!n(1` in an `Int` slot names `0`,
  `1 + n(1 + true` drops the argument step), and a value tail is checked
  against the declared return type the same way (`fn f() -> Bool { 1 + n(1`).
  A unit call inside such an operator names the outer position's type rather
  than the operand type (`let z: Bool = 1 + u(1` replaces the expression with
  `Bool` after moving `u(1)`), and an enclosing call frame that is itself
  replaced drops the steps inside it. Three repair rows joined the table
  (81 rows in total) with three parser tests.

- The three review33 progress markers that had been added back to compiler
  comments (`review33 P2-07` and `P2-08` in
  `compiler/src/parser/argument_help.rs`, `review33 P2-09` in
  `compiler/src/sema/check/binding_use.rs`) were dropped; the explanations
  around them stay in place and the review round remains recorded in this
  file. No behavior change.

- M2 preparation: RFC 0006 is opened as a draft for the first M2 data types
  (nominal records, closed variants, explicit option and exhaustive
  `match`) following roadmap order 1 and design 0002, with no M1 rule
  changed.

- M1 engineering pass: `docs/development/navigation.md` indexes the
  compiler modules and maps common changes to the files and tests that
  own them, and RFC 0005 is opened as a draft describing the M2 memory
  safety and value-semantics obligations (ownership, borrowing, release,
  bounds and allocation-failure outcomes) without changing any M1 rule.

- M1 engineering pass: the dependency-cache key now covers the lockfile, both
  manifests and optional Cargo configuration (plus the toolchain pin and
  cache generation) instead of the whole workflow file, so editing unrelated
  CI steps or docs no longer invalidates the cache. The build summary also
  records the cache hit state and restored target size. The six unused
  `PermissionsExt` imports in the CLI tests are gone, so the Linux test
  build is warning-free.

- recheck28 follow-up P2: the failure cleanup after a failed link restores the
  owner access bits over the whole scratch tree before removing a directory,
  and `remove_scratch_dir` does the same, so a nested directory a `cc`
  wrapper left at mode 0500 holding a file no longer blocks cleanup. New
  `link` unit test and `cli` test cover a failed link with such a nested
  directory.

- recheck28 P3-02 and P3-03: the measurement listing step enumerates the
  measurement directory and each `attempt-*` directory with `os.scandir`,
  reports a directory it cannot read as a scan error instead of treating it as
  empty, and inspects only `report.json` and `summary.md` candidates so an
  unrelated file is never probed and cannot block listing. Failures to create
  or remove the temporary rendering directory and a deeply nested report that
  raises `RecursionError` are reported in the same problem summary, and after
  a failed staging step removal is attempted even when the existence probe
  could not inspect the staging tree. `docs/development/builds.md` and
  `docs/spec/diagnostics.md` qualify the mount fallback and the remaining
  completion gaps (recheck28 P3-04), and `docs/guide.md` and
  `docs/development/m1-review.md` describe the shared XID table, raw
  identifiers and control-statement block tails.

- recheck28 P2-12, P2-13, P2-14, P2-15, P2-16 and P2-17: both evidence
  scanners now treat a loop label and its block (`'x: { ... }`, `'x: loop`),
  an open-ended range (`0..`) and a qualified path (`<Option<bool>>::None`)
  as parts of a conditional header, so a disabled header hides its body and
  a live block after it is counted. A let chain is split at `&&` only after a
  complete expression, so a reference pattern or borrowed initializer stays
  with its `let`, and a struct-pattern field label is not a binding. An
  index place's subexpressions are scanned in order before the written base
  is invalidated, and repeated field and index suffixes after a grouped place
  are recognised. Raw identifiers (`r#name`) bind and compare as the plain
  name while the token stays distinct from a keyword, so `r#if!` is still a
  macro, a write or shadow to `r#run` ends the `run` binding, and a raw
  loader or assertion name is recognised. Both scanners read one versioned
  Unicode XID table from `scripts/xid_ranges.txt` (generated from the
  unicode-ident crate, Unicode 18.0.0), so a combining mark such as U+05B0
  continues an identifier in both, and a block tail after a control
  statement (including an `else` chain) is the literal argument or assertion.
  Python's self-check and the Rust scanner tests cover each form with a live
  sentinel.

- recheck27 P2-01 through P2-05 and P3-01 (partial): for the tested
  positions, enclosing steps in the type checker use the call's actual
  result, so a unit callee is called as a statement instead of printed (a
  direct argument in a call, a unit tail, a unit return, a comparison with a
  unit result, a parenthesised or `!`-wrapped condition and a nested
  comparison operand), and a unit result already matching a unit position
  adds no print step. A unit sibling in `==`/`!=` is replaced with the
  enclosing operator's result type instead of the operand type, and an
  identical-type clause is omitted instead of repeating the same type. The
  `main` signature help makes a removed-but-written parameter mutable,
  replaces a used `main()` result with a value in a `let` initializer or
  expression, and keeps the binding. The recursive guard reaches explicit
  `return` values, a recursive bare return with a completing fallthrough
  adds the missing tail, and the annotated-`let` mismatch help classifies
  the binding's real uses in scope (condition and Bool operands, arithmetic
  and ordering operands, shadowing bindings excluded) so a value-only edit is
  chosen when the declared type fits the uses and the annotation change when
  the uses require it. Samples in operator help use `0 < 1` instead of an
  unbound `x`. A new sema test checks each corrected message against checked
  repairs. recheck28 P2-02 keeps the inner operator's own result type when
  an operand inside a comparison is repaired, so `g() == (missing + 2)`
  names an `Int` sibling while `g() == (missing < 2)` keeps the `Bool` one,
  and the same choice reaches a function name and an argument count.
  recheck28 P2-04 gives a consumed `main` result the sample its use needs
  (the `let` annotation, `if` condition, `print` argument or call parameter
  type), keeps an unannotated or unconstrained use on the former return
  type, leaves a discarded statement and a unit tail call without a
  replacement, and makes only a parameter the body assigns to mutable in
  its replacement local. recheck28 P2-05 and P2-06 start the annotated-`let`
  mismatch help at the declaring block, follow the shadowing initializer,
  condition, argument, return, tail, equality peer and assignment uses of
  the binding, name the additional edits when uses conflict, and keep the
  recursive guard for a call whose result is discarded but whose arguments
  are consumed; a bare return with other value returns names the tail the
  completing path still needs. recheck28 P2-07 checks a group cut off at
  end of file against the type its enclosing operator operand or call
  argument slot requires (with visible parameter types), naming the
  replacement before the closer while a matching value still closes
  unchanged. recheck28 P2-08 carries the destination through an
  unfinished `return` (a string, a mismatched parameter or a group), a
  condition that is a unit call or `print`, and a `let` initializer that
  is a group or `print`, naming the replacement, the statement move and
  the condition step. recheck28 P2-10 keeps the enclosing call frame while
  a nested argument list is cut off, naming the enclosing parameter type
  for a moved `print`, the remaining parameters and each closing `)`, and
  an `Int` or unit result as a condition. review29 P2-01 drops every `)` a
  nested completion already names from the owed closer list, so a two-level
  call is not closed twice. review29 P2-02 and P2-03 keep the enclosing
  parser constraints in one source-order stack, so an inner operator's
  operand requirement applies before the outer call slot and an `==`/`!=`
  operand takes its sibling's syntactic type; the `main` signature help
  names an `Int` sample when the comparison sibling is an `Int` literal.
  review29 P2-04 records each `let` binding's type in its block scope, so a
  shadowing `let` decides a completion inside that block and an inner block
  restores the outer names. The follow-up fix records each enclosing
  operator's outer requirement alongside its result, so a comparison whose
  result cannot satisfy the enclosing call slot, `let` annotation or
  condition names replacing the whole expression (`accept(true == (true`
  or `let x: Int = 1 < (2`), and a `Bool` condition replaces a mismatched
  operand inside its group instead of rewriting the whole condition; the
  condition branch also checks a nested operator whose result conflicts
  with its operand position, such as `if 1 < (2 == (3`. review29 P2-05 removes the parentheses of a
  removed `return` value from the owed closer list. review29 P2-06 walks
  every function for calls to `main`, so the signature help names a
  pass-argument call and a consumed result; after the follow-up fix, a
  `main()` tail call is named only in a function that declares a return
  type (a unit function's tail becomes a legal unit call), an equality
  operand whose sibling has no syntactic type still counts as consumed,
  and a parameter, a visible local binding or a value-returning call on
  the sibling side selects the `Bool` or `Int` sample, with each `let`
  initializer read before its binding and a shadowing binding hiding the
  outer name. A nested block's discarded tail still visits an operator
  inside it, so a consumed `main()` result there is named while a bare
  unit tail call stays unreplaced. An unannotated binding initialized by
  `main()` takes the type its uses in the block require, so
  `let x = main(); x == true` names `false` rather than the former
  return type. The binding-use walk now takes operator result types from
  `HType::binary_result`/`unary_result`, so a comparison sibling is `Bool`
  (`x == (1 < 2)` names `false`), and a nested block keeps the enclosing
  function's return type for a `return` inside it and does not treat its
  discarded tail as returned. Its operand and sibling types come from the
  same shared `HType` operand rule and one syntactic-type helper that
  resolves variables, parameters, local bindings and calls, so an equality
  sibling such as a `Bool` parameter (`let x = main(); x == b`) names
  `false`. A binding that shadows an outer parameter masks its outer
  type, so `x == x` names no type while `print(x + 1)` still selects `0`,
  and an explicit `return main();` in a value function names the
  function's return type. An assignment's `main()` value takes the target
  binding's type, so `b = main()` with `b: Bool` names `false` even under
  an `Int` former return type; one shared target lookup serves both the
  signature help and the binding-use walk, so copying an initialized
  binding (`let x = main(); b = x`) also names `b`'s sample. When one
  group of uses needs both `Bool` and `Int`, the clause names `false` for
  the `Bool` uses and `0` for the `Int` uses instead of picking one sample
  that fails for the other. A used `main()` call in `main`'s own body or
  in another function is named by the one shared clause, so the help no
  longer adds a second "used in another function" clause when no other
  function uses it. Copying a `main()`-initialized binding into another
  binding (or assigning it later) makes that binding an alias whose uses
  count for the tracked binding until a reassignment or shadowing, so
  `let x = main(); let y = x; y == true` names `false`. Every control is a
  distinct legal program (not the repaired program itself), and two rows
  cover the mixed `Bool`/`Int` samples and the alias use. The parser now
  pushes the visible binding's type as the constraint of an assignment's
  value, so `x = (true` with `x: Int` names the `Int` replacement
  (review30 P2-04). Each parser constraint now also records its origin
  (`let` initializer, assignment, `return` value, operator operand or call
  argument), so a `print` cut off in a `return` value or assignment names
  moving it before that construct and returning or assigning the required
  type instead of calling it a `let` initializer (review30 P2-05). A call
  cut off inside a condition now takes its comparison step from the position
  it fills: an `Int` result in a `Bool` operand or parameter is compared (in
  parentheses for an operand), only a top-level operator in the condition or
  the outermost call with an `Int` result asks to compare the condition
  itself, and a condition that is already `Bool` adds no comparison, so an
  inner `Int` call feeding an outer `Bool` call's parameter no longer asks to
  compare its own result (review30 P2-01). A trailing comma in a nested call
  closes the current call before naming the enclosing calls' remaining
  parameters, and the condition step follows those closers (review30 P2-02).
  The binding mismatch help's conflicting-use and assignment-conflict
  branches end with a period, so every branch is a complete sentence
  (review30 P3-02). The parameter limit constant moved to `ast` (re-exported
  from `sema`), and an end-of-file parameter list that already reached 1024
  parameters now names removing the trailing comma or the started extra
  parameter instead of completing a 1025th parameter that `E0205` rejects
  (review30 P3-01). `main_call_shape` looks up the `main` declaration once
  before walking the other functions, so an illegal `main` signature in a
  large program no longer scans every function quadratically (review30
  engineering item 8). The binary operator arm in `sema/check.rs` now reads
  the operand type from `HType::binary_operand` instead of keeping its own
  operator table, so the checker and parser share one rule (review30
  engineering item 9). The repair-verification table in
  `compiler/tests/diagnostics.rs` gains six review30 rows: the assignment
  value constraint, the `return print` origin, the nested condition and
  nested trailing comma completions, and the two binding-conflict help
  branches, each with a distinct legal control (review30 task 10). The
  parameter-limit completion keeps the message of the position it stopped
  at (parameter name, `:`, type or `)`), and a new CLI test pins the exact
  text and JSON forms for each position with a checked repaired program.
  The parser stores each open call once in a `CallFrame` stack (callee and
  argument index) instead of three parallel stacks, so a completion reads
  one frame per call (review30 engineering item 3), with a three-level
  call test covering each frame's argument index. Each frame also stores
  the call's result type, so the separate enclosing-call-result stack is
  gone and a group inside an argument reads the innermost known result
  from the frame (review30 engineering item 3). The end-of-file completion
  methods moved from `parser/mod.rs` to a child module `parser/eof.rs`, so
  the parser implementation file keeps only parsing and the completion
  helpers read it through `pub(super)` methods; behavior is unchanged.
  `docs/development/navigation.md` points end-of-file completion work at
  the new module. The `main` signature diagnostic and its shape walk
  moved from `sema/check.rs` to `sema/check/main_signature.rs`, with the
  three helpers the rest of the checker still calls exported to the
  parent module; behavior is unchanged. The 21 diagnostic constructors at
  the end of `sema/check.rs` moved to `sema/check/diagnostic.rs`, with
  the builders the checker calls exported to the parent module; the
  wording of every message, reason and help is unchanged. The
  binding-use walk (`NameUses` and `name_use_in`) moved from
  `sema/check.rs` to `sema/check/binding_use.rs`, so a binding's type
  constraints are collected by one module; behavior is unchanged. The statement
  parsing methods (blocks, `let`, assignment, `if`/`while`/`loop`,
  `return`/`break`/`continue`) moved from `parser/mod.rs` to
  `parser/statements.rs`, leaving `parser/mod.rs` with expression and
  call parsing; behavior is unchanged. The argument-list parser and its
  completion helpers (`arguments`, `eof_argument_list_help`,
  `eof_help_with_outer`, `condition_steps`, `enclosing_argument_tail`,
  `enclosing_slot_value`, `remaining_argument_samples`,
  `next_argument_sample` and `slot_sample`) moved to
  `parser/arguments.rs`, so `parser/mod.rs` keeps only expression and
  top-level declaration parsing; behavior is unchanged. The expression
  parser (`expression`, `expression_height`, `expression_at`,
  `enter_nesting_at`, `binary`, `unary` and `primary`) moved to
  `parser/expressions.rs`, so `parser/mod.rs` now keeps only functions,
  declarations and shared helpers; behavior is unchanged. The misplaced
  doc comments that had accrued on `fresh_function_name` since the module
  split moved back to `next_argument_sample` and `arguments` in
  `parser/arguments.rs`; no behavior change. Development progress markers
  such as `recheck28 P2-10`, `review30 P2-01` and `reopened` were removed
  from the compiler and script comments, leaving the rules and boundaries
  they explained in place; the review rounds stay recorded in this file
  and the review records. No behavior change. The operand and position
  context helpers (`outer_value_need`, `enclosing_position_step`,
  `call_result_step`, `enclosing_operand_step`, `unary_operand_context`,
  `unary_source`, `binary_source`, `operand_context`,
  `comparison_operand_context` and `required_type`) moved from
  `sema/check.rs` to `sema/check/operand_context.rs`; behavior is
  unchanged. The operator operand diagnostics (`lower_first`,
  `bad_unary_operand`, `rewrite_statement_alternative`,
  `statement_operand_type`, `bad_binary_operands`,
  `mismatch_in_operator_position`, `type_mismatch_in_tail`,
  `type_mismatch_in_return` and
  `type_mismatch_in_unit_tail_with_bare_return`) moved to
  `sema/check/operator_diagnostic.rs`; behavior is unchanged. Three
  misplaced doc comments were restored to the function each describes
  (`outer_need_step`, `lower_first`, `enclosing_operand_step`); no
  behavior change.
  The name and call diagnostics (`undefined_variable`,
  `undefined_assignment_target`, `function_return_type`,
  `function_used_as_value`, `function_used_as_value_init`,
  `function_as_assignment_target`, `variable_called_as_function`,
  `variable_called_as_function_init`, `unknown_callee` and
  `wrong_argument_count`) moved to `sema/check/name_diagnostic.rs`;
  behavior is unchanged.
  The syntactic flow analysis and tree-scan helpers (`Flow`,
  `block_completes`, `flow_block`, `flow`, `collect_used_names`,
  `collect_expr_names`, `block_has_value_return`, `body_calls_own_name`,
  `count_value_returns` and `block_has_bare_return`) moved to
  `sema/check/flow.rs`; behavior is unchanged.
  The declaration diagnostics (`duplicate_function`,
  `redeclare_print`, `missing_main`, `duplicate_param` and
  `too_many_parameters`) moved to
  `sema/check/declaration_diagnostic.rs`; behavior is unchanged.
  Remaining review-round markers were dropped from comments in
  `.github/workflows/ci.yml`, `scripts/check_repo.py`, `scripts/xid_ranges.txt`,
  `docs/spec/cli.md` and `docs/development/builds.md`, and the two broken
  parentheticals left in `check_repo.py` docstrings were reworded; the
  explanations they annotated stay in place. No behavior change.
  The last two marker fragments in compiler comments, in
  `compiler/src/parser/mod.rs` and `compiler/tests/diagnostics.rs`, were
  dropped as well. No behavior change.
  Three code spans that the marker cleanup had emptied by accident were
  restored in comments: `cleanup()` in `compiler/src/link.rs`,
  `let x = main();` in `compiler/src/sema/check/binding_use.rs`, and the
  `()` operand in `compiler/src/sema/check/operator_diagnostic.rs`. No
  behavior change.
  Two stale references in `docs/development/navigation.md` were corrected:
  the type-rule row now points at `check_binary_operand_types` and
  `operand_context.rs` (`operand_context`, `comparison_operand_context`)
  instead of the never-existing `binary_operand_context`, and the
  diagnostic row has the missing conjunction before the `flow.rs` entry.
  The `m1-review.md` maintenance note no longer lists
  `enclosing_call_results` as a separate stack; it was folded into the
  call frame in #315. No behavior change.
  Four no-op `let _ = ...` statements in `sema` were removed (the
  bindings they silenced were either genuinely used later or an unused
  element of `cut_step` that is now dropped from the tuple). No
  behavior change.
  The `Checker` implementation block (statements, conditions, expected
  types, expression inference and the per-function checks) moved from
  `sema/check.rs` to `sema/check/checker.rs`; `statement`,
  `expected_tail` and `discarded` are `pub(super)` because the parent
  module calls them. `sema/check.rs` now holds the entry point, the
  shared types (`Binding`, `NeedKind`, `Context`, `Checker`) and the
  shared helper functions. No behavior change.
  A call inside a nested operator whose operand type conflicts with the
  enclosing operator (`g() == (b(missing) + 1)` where `b` returns `Bool`)
  no longer ends its help with a dangling `, then .`: the operand step
  joins its clauses instead, names the unit sibling replacement, and adds
  the enclosing position step only when one is needed (REQ-072).
  `docs/development/navigation.md` gained back the conjunction between
  the `flow.rs` and `declaration_diagnostic.rs` entries.
  The three embedded measurement scripts in
  `.github/workflows/ci.yml` now decode JSON with a duplicate-key hook, so
  a report or manifest that repeats an object key is rejected instead of
  silently keeping the last value; the aggregation step names the
  unreadable record on failure. `docs/development/builds.md` records the
  check.
  `repo-checks` now compiles every `PY` heredoc embedded in a workflow
  step, so a syntax error in an embedded measurement script fails the
  repository check instead of waiting for the step to run on a runner.
  `docs/development/navigation.md` notes the new check.
  The embedded-script pass now runs only when PyYAML loaded and skips a
  workflow whose YAML does not parse, so a missing PyYAML module or a
  malformed workflow reports the YAML error instead of raising an
  uncaught exception in the new loop.
  A nested equality whose two operands already match (`id(1) ==
  id(missing)`) no longer drops the enclosing position step when the
  comparison's `Bool` result cannot satisfy an `Int` annotation or tail:
  the help now names the outer edit as well (review31 P2-01, REQ-072).
  `call_result_step` now returns no position step when the call's own
  non-unit result already matches the needed type, so an undefined name
  in `let a: Int = id(missing);` no longer claims the call returns `Bool`
  or asks to compare an already-`Bool` result; a mismatched return type
  still names the needed type.
  `binding_use` now restores the outer alias list when a nested block
  ends, so a shadowing `let` inside the block no longer permanently drops
  an outer alias: `let x = main(); let y = x; { let y = 1; } y` still
  names `false` as the replacement sample.
  An unannotated `let` now pushes a `LetInit` constraint with no fixed
  type, so a `print` initializer cut off at end of file (`let x = print(1`)
  names moving the `print` to a statement and initializing the variable
  instead of only closing the call; the trailing-comma forms in an
  unannotated or annotated `let`, a `return` and an assignment name the
  same move and value step (review31 P2-05).
  The parser now records a call's opening `(` separately from a
  parenthesised expression group (`Closer::Paren` versus
  `Closer::GroupParen`) and keeps each call's paren position, so a
  completion inside nested calls and groups closes in source order: the
  inner call's `)`, the group's `)`, the enclosing call's remaining
  parameter and its `)`. `pair((n(1` now names the group closer before
  `, false` instead of producing a tuple-shaped edit, and a group cut off
  directly inside a call argument (`pair((1`, `pair(n((1`) names the
  enclosing call's remaining parameter and closer (review31 P2-02,
  REQ-072). Each `CallFrame` records the position requirement around the
  call, so a nested call cut off inside a condition checks every call on
  the chain against the position around it: `if !n(n(1` compares the
  outer `n` result (in parentheses for the `!` operand), and a call that
  already fits adds nothing. A unit call in the chain moves before the
  condition and replaces it, which is terminal: the frames further out
  are discarded with the condition, so their groups, parameters, closers
  and comparison steps are neither named nor owed (review31 P2-03).
  Parser unit tests cover the group-in-call order, the trailing-comma
  form, the multi-level condition chain with `if`, `while` and negative
  controls, and the terminal move.
  The `main` signature diagnostic no longer rescans the block for every
  unannotated `main()`-initialized binding whose name the block never
  reads: one mention scan per block (collected on the first such binding)
  filters the binding-use walks, so a block with many unread `main()`
  bindings no longer repeats their statement walks (review31 P3-01).
  The repair-verification table in `compiler/tests/diagnostics.rs` gains
  nine review31 rows: the unannotated `let` and trailing-comma `return`
  `print` completions, the alias that survives a shadowing inner block,
  the group-in-call closer order, the nested condition chain compare, the
  already-matching call result, the nested-operator operand step, the
  terminal condition move, and the matching-equality outer step, each
  with its exact fields, applied edits and a distinct legal control.
  `docs/spec/conformance.md` links that table's test and the new parser
  completion tests under `REQ-072` (review31 P3-02).
  A `print` cut off after a trailing comma in a value position repeats its
  closing `)`: the value-position move step already names that `)`, so the
  owed closer list now accounts for it and names only the remaining
  closers (`return print(1,` names `}`, not `)` and `}`). The repair row
  and new parser test apply an edit that follows the help exactly
  (`print(1, 0); return 0; }`) (review32 P2-01).
  The terminal condition-move repair row and parser tests now complete to
  the moved call `u(1); if 0 < 1 { } }` instead of substituting `print(1)`,
  so the checked repair keeps the original call's effect (review32 P2-02).
  A nested mixed-type condition chain no longer drops the outer step: a
  `Bool` call feeding an `Int` slot names replacing it with an `Int` value
  and still compares the outer `Int` call for the `Bool` the operator
  needs (`if !n(pred(1` -> `if !(n(0) == 0) { } }`, review32 P2-03). A group
  whose inner value is replaced inside a call argument also names the
  enclosing call's remaining parameter and closer (`pair((true` ->
  `pair((0), false); }`, review32 P2-04). A unit call in a value position
  now names moving it to a statement and the value the position needs,
  like `print` (`let value = u(1` -> `u(1); let value = 0; }`, and the
  matching `return` and assignment forms, review32 P2-05). Four review32
  repair rows and a parser test cover the shapes.
  A re-declaration of the tracked binding no longer stops the binding-use
  walk: the re-declared name hides only itself, while an alias created
  before it keeps holding the tracked value, so `let x = main(); let y = x;
  let x = 1; y` still names `false` as the replacement sample
  (review32 P2-06). The two test counters in `main_signature` are now
  thread-local cells, so parallel tests cannot read each other's counts
  (review32 P3-01).
  `docs/design/0003-structured-repair-actions.md` records the review32
  request for structured repair actions: a diagnostic's mechanical edit
  and the sentence that describes it should come from one description, so
  a repair-verification row applies the reported edit instead of a
  hand-written one. It is a draft with provisional `REQ-901` to
  `REQ-903`, changes no M1 rule and records the measured quadratic cost
  of the binding-use rescans that remain open (review32 architecture
  item 9). `docs/development/m1-review.md` records the review32 pass;
  all 48 repair rows were read against their help text and every edit
  matches the help.
  A call cut off at end of file in a value position now names the step the
  position still needs: an `Int` result in a `Bool` slot is compared (in
  parentheses only as an operator operand, so `let b: Bool = n(1` names
  `== 0` and `!n(1` keeps the parenthesised form), a `Bool` result in an
  `Int` slot is replaced (`let a: Int = b(1`), a unit call feeding another
  call's argument moves to a statement and the slot takes a value
  (`take(u(1`), and a unit call in an operator operand moves and writes
  the operand type (`1 + u(1`). Five repair rows joined the table (53 rows
  in total) with a parser test for the five shapes.
  An enclosing operator whose result conflicts with the value position
  around it names the replacement after closing the call (`let z: Bool =
  1 + n(1` names a `Bool` value, `let z: Int = 1 < n(1` an `Int` one),
  while a condition keeps its single condition step. Two repair rows joined
  the table (55 rows in total) with a parser test.
  An argument whose literal type differs from its declared parameter type
  names the replacement when the argument list is cut off at end of file:
  `n(true` names argument 1 as an `Int`, `n(1, 2` argument 2 as a `Bool`,
  a unit callee and a trailing comma name it too. Five repair rows joined
  the table (60 rows in total) with a parser test.
  A trailing comma on a call already past its declared arity names the
  extra argument to remove as well as the comma (`n(1, true,` removes the
  extra argument), because removing only the comma leaves E1103. One
  repair row joined the table (61 rows in total) with a parser test.
  An operator operand inside a call argument whose type differs from the
  operator's operand type names the replacement when the list is cut off
  at end of file: `n(1 + true` and `n(true + 1` on either side, a unary
  `n(-true`, a `Bool` operand `n(true && 1`, and the trailing-comma form
  name it. Four repair rows joined the table (65 rows in total) with a
  parser test.
  When the enclosing operator's replacement drops a parenthesised group
  (`let z: Bool = 1 + (n(1`), that group's `)` leaves the owed closer
  list too, so the completion names only `;` and `}`. One repair row joined
  the table (66 rows in total) with a parser test.
  The trailing-comma path names the same enclosing-operator replacement
  when the operator's result conflicts with the value position
  (`let z: Bool = 1 + n(1,`), with the replaced group's `)` accounted too.
  One repair row joined the table (67 rows in total) with a parser test.
  The parser's local-binding types moved to a hash index (`Locals`), so a
  variable's type is one lookup instead of a backward scan over every
  binding; operand-mismatch recording inside operators runs only while a
  call argument is open, so the normal parse path no longer builds it
  (review33 P2-01).
  A trailing comma in a value position now names the position step too
  (`let b: Bool = n(1,` compares the call's result with an `Int` value,
  `let a: Int = b(1,` replaces it), and a call cut off right after its
  opening `(` names the callee's remaining parameters or that it takes no
  arguments (`zero(` closes the list, `pair(` names `0, false`). Three
  repair rows joined the table (70 rows in total) with a parser test
  (review33 P2-02 and P2-03). The conflicting-assignment repair row no longer
  changes the initializer value, and the CHANGELOG line #356 broke is
  restored (review33 P3-01 and P3-03).
  An operator operand mismatch inside an earlier argument now survives a
  later argument (`take(1 + true, 0` names argument 1), a chained unary
  operand checks every layer from the outermost in (`take(!-true` names the
  `Bool` the `!` needs), and a replaced operator expression inside a call
  argument still names the enclosing call's remaining parameter
  (`pair(1 < (2` adds `, false`). Three repair rows joined the table
  (73 rows in total) with a parser test (review33 P2-04, P2-05 and P2-06).
  A unit call in a value position still names the move and value when its
  argument is another call cut off at end of file (`let value = u(n(1`),
  and a `print` or unit call in the value of a unit or `main` return names
  the move and `return;` (`return print(1`, `return u(1`), with the
  returned value in a value function. Four repair rows joined the table
  (77 rows in total) with a parser test (review33 P2-07 and P2-08).
  An alias initialized from the tracked binding keeps the tracked type
  through a later assignment to the alias, so the assigned value fixes the
  binding's type (`let x = main(); let mut y = x; let x = 1; y = true; y`
  names `false`). One repair row joined the table (78 rows in total) with
  a sema test (review33 P2-09).
  The argument completion helpers moved from `parser/arguments.rs` to a
  child module `parser/argument_help.rs` (`CallStep`, the step constants,
  `enclosing_argument_tail`, `enclosing_group_tail`, `condition_steps`,
  `eof_argument_list_help`, `eof_help_with_outer`, the argument/operand
  mismatch helpers and the unit-call value steps), so `arguments.rs` keeps
  only argument parsing and `argument_help.rs` keeps only completion text;
  behavior is unchanged and `docs/development/navigation.md` names the new
  module (review33 P3-02).
  review29 P3-01 makes the generated function and parameter samples check
  every candidate, numbering a suffix when the short names are in use.
  review29 tasks 8/10 add a repair-verification table to
  `compiler/tests/diagnostics.rs`: each row pairs a rejected program with
  its exact diagnostic fields (code, line, column, message, reason, help),
  the source edits that produce the repaired program, and a legal nearby
  control; the test applies the edits, asserts the text and JSON renderings
  match those fields exactly, and re-checks both programs through the
  compiler library. Ten rows cover the reopened regressions: a unit tail
  `main()` in another function, an equality sibling whose type comes from
  an `Int` parameter and one from a `Bool` parameter under an `Int`
  former return type (expecting `false`, not the fallback `0`), the
  enclosing result conflict in a call slot, the nested operator conflict
  in a Boolean condition, a shadowing binding that hides an outer
  parameter, an explicit `return main();` in a value function, an
  assignment to a `Bool` target, an indirect assignment through a
  `main()`-initialized binding, and a `Bool` use of that binding.
  review29 task 9 moves the operator result and operand rules onto
  `hir::HType` (`binary_result`, `binary_operand`, `unary_result`,
  `from_declared`) and has both the parser's syntactic view and the type
  checker call the one implementation instead of keeping two copies;
  `binary_operand` now also drives the parser's operand constraint and the
  checker's statement-operand choice, with `Unit` marking an equality pair.
  recheck28 P2-01 closes the position step for a unit call: when an
  argument fails, the enclosing initializer, `print` argument, return
  operand, unit return and comparison each name the value or statement the
  edit still owes, and a unit tail or a discarded statement adds nothing.
  Remaining gaps: a second alternative that changes only one operand of a
  mixed-type operator (for example `print(g() + true)`) can still fail on
  the other operand, and some move-to-statement alternatives omit the
  destination step. `docs/spec/diagnostics.md` limits the claims to the
  tested positions.
- recheck27 P2-06 through P2-09: the parser's end-of-file completion now
  counts every open `(` in a grouped expression, reads the enclosing
  operator's result type instead of the inner literal for `Bool`/`Int`
  tails, names the `print` statement plus tail value for a grouped `print`
  in a value function, and keeps string literals inside nested blocks on the
  `print` path. A conditional `return` counts the function body's own brace
  once and adds the tail value after the inner block; a unit or `main`
  `return` with a value only offers the removal, and a parenthesised
  mismatched `return` value is unwrapped. Conditions follow `else if`
  branches and parenthesised conditions, a group inside an `Int` condition
  replaces the condition, `print` in a condition names moving the statement,
  a value function's `let`/`print`/`if` completions add the tail value, an
  annotated `let` mismatch unwraps parentheses, and every completion inside
  an illegal `main` names the signature removal. Argument lists distinguish
  a trailing comma from a finished list, name `print` rather than a generic
  callee, read a declared callee's arity and parameter types (`pair(1`
  asks for `, 0`, `g(1` on a zero-parameter callee for the removal, an
  inner `print` argument for moving the statement), parameter continuations
  name the whole next parameter, `fn` alone names a name plus `() { }`,
  `fn print` adds the rename, and `fn f() ->` gives separate `Int { 0 }`
  and `Bool { true }` examples. The new parser test checks the named
  completion edits for the listed prefixes only, with the original
  declarations kept where a completion depends on them; a changed callee
  declaration or a form outside those prefixes is not covered.
  `docs/spec/diagnostics.md` and the parser docs describe the covered forms.
- recheck27 P2-11 through P2-15: both evidence scanners now treat a `for`
  pattern as ending at its top-level `in`, a `const`/`async` block and a
  generic argument containing `->` as header values, and a let-chain
  `let` after `&&` as part of the header, so a disabled header hides its
  body and a live block after it is counted. Python's `asserted_outputs`
  walks each top-level `&&` conjunction left to right and installs a
  `let` pattern's bindings for later conjuncts and the body, and recognises
  an assignment target recursively through grouping, fields, index places
  and destructuring tuples (ending the right side at a top-level comma), so
  `(run.stdout,) = ...`, `(run).stdout = ...`, `((run,),) = ...` and
  `(run = D, { ... })` clear the binding for the covered forms. Both tokenizers
  read a raw identifier `r#keyword` as one identifier distinct from the
  keyword, so a raw-keyword macro definition and invocation are skipped
  whole. The Rust scanner keeps raw and cooked strings apart, decodes only
  the simple escape set, stores complete decoded names in a set compared by
  equality with an independent unsupported flag instead of substring
  matching a joined list, and reports an escape outside the simple set (a
  hex escape such as `\x2e` included) as unsupported on both sides; a
  scanning limitation outside the covered forms can still misclassify a
  body. A `match` guard is scanned in the pattern scope, so an outer name
  shadowed by an arm pattern is not credited there. Python's self-check and
  the Rust scanner tests cover each listed form, including the live-block
  and retention controls.
- recheck27 P2-10 and P3-02: the unit function name inside an equality with
  a string or unresolved operand interpolates its name in the help instead
  of printing the literal `{name}` (with a checked repair control). The
  aggregation validator now runs the installed compiler's `--version`
  through the producer's checked invocation and rejects a failed or empty
  output, so a failing verifier can no longer pass as a verified version.
- recheck26 P3-03: the documentation now states the limits that match the
  checks. `CHANGELOG.md` scopes the recheck25 semantic and end-of-file
  entries and the recheck26 P2-01 through P2-07 entries to their tested
  forms and lists the remaining gaps; `builds.md` states the
  `--work-dir` cleanup boundary, the source-summary versus staged-byte
  split, the non-empty-only artifact id/digest confirmation, the exact host
  checks, the unchanged-digest case and the narrower failure list;
  `diagnostics.md` scopes the enclosing-position and signature-change help
  rules to the tested forms.
- recheck26 P2-13 and P3-02: the aggregation validator now derives the
  host CPU count, the attempt output directory's device and mount
  (`mount_point_for`) and the installed compiler's `--version` output, and
  rejects a record whose `cpu_count`, `output_filesystem_device`,
  `output_filesystem` or `compiler_version` disagrees; a cross-attempt
  identity mismatch names the differing fields. The listing step reports
  each cleanup failure of the previous manifest, upload or staging path with
  its operation and path, and any path left behind after a publication or
  staging failure, in the same summary instead of letting it escape or be
  swallowed; a path that cannot be inspected is reported separately from a
  confirmed remaining path.
- recheck26 P2-08 through P2-12: both evidence scanners now classify a
  conditional or loop header by parsing the header expression itself:
  nested `if`/`while`/`for`/`match`/`loop` expressions, `if let`/`while let`
  patterns, turbofish generics, struct-pattern paths and every operator
  (including `^`) stay inside the header, so a disabled header hides its
  body and a live block after it is still counted. Python's
  `asserted_outputs` evaluates `if let` chains in order (initializer in
  the outer scope, pattern bindings for the remaining conditions and
  body), scans a `match` guard in the pattern scope before the arm body,
  and treats an assignment as scanning its right side first and then
  invalidating the target, including result-field writes and excluding a
  parenthesised comparison operand. A keyword followed by `!` is no longer
  taken for a macro invocation on either side, so `if !build_and_run_fixture(n)...`
  poisons the body and a negated literal call counts. The Rust scanner
  decodes simple string escapes in a loader name and reports an escape
  outside that set as unsupported instead of guessing a spelling, and both
  sides treat decimal-letter (Nl) characters
  such as U+2160 as identifier characters.
- recheck26 P2-05 through P2-07: end-of-file completion tracks the
  expression form, the enclosing position and the tokens the missing text
  would open for the listed prefixes. A block-level statement candidate
  that a binary operator turns into a tail value names the tail close
  instead of a statement semicolon; an unfinished grouped value in `main`,
  a unit function or a value-returning function names the print statement
  or the typed replacement it needs, and one in a nested block closes the
  inner block before the function tail; a `return` inside a branch still
  owes the function tail, a `return` value in `main` or a unit function
  offers the bare return, a mismatched return or annotated `let` literal
  names the replacement, an `Int` condition names a `Bool` comparison and
  the owed block, and a call argument list at end of file offers removing
  the argument when the callee may take none. Early end-of-file
  completions name the missing constructs for the tested prefixes: a
  function name still needs `() { }`, a parameter name needs its type,
  `)` and body, a missing return type still owes the body and tail,
  `print` still owes `()` and the closers, and `let` / `let x:` owe a
  name or type, `=`, initializer and `;`. `docs/spec/diagnostics.md`
  describes the rules; the parser test parses and checks the completions
  it names where the completion can be applied as an edit to the prefix.
- recheck26 P2-01 through P2-04: semantic help names the edits the
  enclosing position still needs for the tested forms. Argument errors
  inside a call use the call's own result type for the sibling replacement
  and keep the enclosing condition, expected-type, tail or return step. A
  unit, unary or binary child inside a comparison keeps the comparison's
  unit peer (replaced with a value of the operator's result type) and the
  outer print or initializer step; the operator cut describes the
  enclosing operator's result and samples the wanted type. Statement
  alternatives report completion only when the help was rewritten, derive
  the operand type from the operator, and append the print step when the
  position still needs one; a same-type peer is no longer told to change
  to its own type, and a condition sample no longer assumes an undeclared
  `x`. Signature and binding help accounts for recursive calls,
  fallthrough and a bare `return;` in the tested bodies: `main` names
  removed arguments and value initializers at recursive call sites, a
  recursive body keeps its return type, a unit tail with a bare return no
  longer offers a return-type change, and an annotated binding used where a
  `Bool` is required offers only the value edit. Other nested forms
  outside the tested set are not guaranteed to be complete.
- recheck26 P1-01 and P3-01: an equality or inequality node reads the
  right operand's syntax type once before checking the left operand, so a
  left operand that fails is checked in a single pass with its sibling as
  the peer instead of being rechecked twice per level; a long failing
  equality chain now completes in linear time and still reports the
  leftmost error with the Bool peer help. An annotated `let` initializer
  keeps its own `ExpectedInit` context through the unit, `print` and
  undefined-name help constructors, so the dedicated initializer wording
  (naming the binding's value such as `0` or `false`) is reachable instead
  of being normalized to a generic expected-type sentence.
- recheck25 P3-04: the documentation now names the scanner forms it
  handles and no longer claims that unresolved ownership always withholds
  credit: `m1-review.md` and `docs/guide.md` describe the Python ownership
  model and what the Rust traceability check actually verifies, `builds.md`
  states the runner-field conditions, that equal timings are legal and
  which metadata the step does not compare, and the recheck24, recheck22
  and recheck21 entries are scoped to the tested peer, statement, EOF and
  listing cases.
- recheck25 P2-01 through P2-05 (partial; completed for the listed cases
  by recheck26 P2-01 through P2-04): semantic help carries the enclosing
  position into nested errors for the tested positions. A call argument,
  unary operand or binary child inside a comparison names the unit or
  conflicting sibling edit too, in either operand order, using the
  sibling's syntax type for the tested binary and direct-operand forms;
  direct equality operands select both edits before the outer print step,
  and an undefined name declares only the sibling's type. An operator
  inside another operator names the immediate enclosing operator's operand
  type (`(true + 1) < 2` names an `Int` expression, not a `Bool`), while
  the enclosing step names the position's need. Moving a call to a
  statement fills the hole in the tested positions: typed and inferred
  `let` initializers name the binding's value, a unit tail names the
  complete value to print, a condition names a self-contained `0 < 1`
  sample, a parenthesised call drops its parentheses, a string operand
  that moves to `print` still supplies its replacement, and the
  unknown-callee statement option declares the function. A signature-change
  help accounts for the rest of the body in the tested cases: removing a
  return type is offered only when no reachable tail or value return
  conflicts, a tail mismatch names every `return` to change, and declaring
  `main` without parameters names a local `let` binding for each removed
  parameter the body still reads or the value to print or remove. Other
  nested or signature forms remained (recheck26 P2-01 through P2-04).
  `docs/spec/diagnostics.md` describes the rules and
  `docs/spec/conformance.md` links the new tests.
- recheck25 P2-06 and P2-07 (partial; further forms were addressed by
  recheck26 P2-05 through P2-07 and recheck27 P2-06 through P2-09, while
  forms outside the listed prefixes remain): end-of-file completion is centralized
  over the open-closer stack, the illegal `main` signature flags and the
  enclosing return type for the listed prefixes. A grouped `print` or call
  is classified through its parentheses and a statement form says to
  remove them first; a literal is classified against the declared type (a
  matching literal is the tail; a mismatched one names the replacement);
  closing a call tail is qualified on its type. Inside a value-returning
  function a statement cut off at end of file (a `let`, assignment, call
  or `print` argument list, or a block after a condition) names every
  inner closer, then a tail value, then the function body's own `}`, while
  a `return` expression and a block-level tail expression keep the plain
  closer; a nested block counts every inner brace, a missing
  value-returning body names `{ 0 }` (or `{ true }`), and the listed
  end-of-file paths name the removal of an illegal `main` signature. The
  new parser tests parse and check each named completion for the listed
  prefixes only; a grouped expression, a statement inside a value-returning
  body cut off at end of file, and other early completions were still
  incomplete at that revision.
- recheck25 P2-12 and P3-02: the aggregation validator requires the stored
  `runner_os`, `runner_arch`, `runner_image_os` and `runner_image_version`
  to equal the runner's variables (an absent variable expects the producer's
  `unknown` default), `time_tool` to be `/usr/bin/time`, and at that
  revision a positive `cpu_count` when present, a non-negative integer
  `output_filesystem_device`, and `compiler_version` agreement between
  attempts (strengthened to exact host values by recheck26 P2-13). A
  publication failure attempts to clean the manifest and the staging tree
  independently so one failing cleanup cannot skip the other or hide the
  publication error; a cleanup that still leaves paths is reported by
  recheck26 P3-02. `builds.md` names the contradictions that fail and the
  coherent-copy limit.
- recheck25 P2-08 through P2-11 and P3-01: both scanners split a
  conditional header from its body by whether the header expression has a
  completed value, so a continued or postfix condition stays disabled while
  a live block after a disabled conditional is seen. Python's
  `asserted_outputs` keeps the outer binding visible after an `if let` or
  `for` body when a standalone block follows, invalidates array assignment
  targets, and treats a `match` guard as an expression rather than a pattern.
  The Rust scanner no longer drops a loader call preceded by unary `!` (a
  macro invocation is still skipped whole), so a nonliteral slot still
  poisons the body and a negated literal call counts.
- recheck24 P2-01, P2-02 and P2-06: for the tested binary-operator and
  direct-operand cases, an inner operator inside a comparison with a known
  non-unit peer now keeps that peer requirement and names the peer
  replacement; a left-side comparison with an unknown peer says to replace a
  sibling that is not a value instead of offering a same-type substitution;
  a function name beside a unit operand names replacing the `()` operand;
  the E1101 help in a unit return names every completing path; and a bare
  `return` in a value function whose body has no conflicting tail or value
  return says to remove the return type.
  `nested_comparison_peer_and_return_help_are_legal` covers the cases.
- recheck24 P3-03 and P3-04: the `REQ-072` conformance row links
  `let_initializer_help_keeps_the_binding`, `wrapped_peer_names_the_unwrapping`,
  `comparison_and_e1104_help_checks_in_context` and
  `grouped_value_peer_and_init_help_are_legal`; `m1-review.md` states the
  supported source forms of the scanners and reserves the complete-set
  measurement rule for a successful measurement; `builds.md` calls the
  serialized record the JSON report and describes the specific identity
  checks; and the changelog entries above name the covered comparison,
  parser and validator forms and mark the earlier unconditional upload as
  historical.
- recheck24 P2-03 through P2-05: in the tested positions, a grouped
  non-unit peer is no longer told to unwrap as a unit call; a unary operand
  in a unit `return` names the print step and a bare return; a binary
  operator nested in a conflicting outer operator names replacing the whole
  expression; a typed `let` initializer and a condition name the value or
  condition to supply after moving a call to a statement, unwrapping a
  grouped unit operand; and the E1008, E1002 and E1109 help for an
  unannotated `let` initializer names the replacement value.
- recheck24 P2-07: end-of-file completions in the parser name an edit for
  the covered forms: a `print` or call tail in `main` asks only for its
  semicolon and the closer; a value in a value-returning function names the
  declared type; a nested block closes with its own closers and the
  function's tail goes between them; a `main` with parameters or a return
  type names the removal in the tested EOF paths, including a parameter
  followed by a value; and a value-returning function body with no tail
  names the tail value and the closer. The parser tests check parsing and
  selected semantic controls; they do not prove every completion passes the
  checker.
- recheck24 P2-12 and P3-02: the aggregation validator now requires the
  stored `compiler` path, `github_repository`, `github_server_url` and
  `runner_os` to equal the runner's own variables, and `workflow_sha` and
  `github_ref` only when the runner supplies a nonempty value; a failed
  listing is reported as "listing failed; upload skipped" without claiming
  nothing was staged; a failure publishing the manifest or renaming the
  staging tree attempts to remove the temporary tree, which can still fail
  and is reported by recheck26 P3-02.
- recheck24 P3-01 and P2-08 through P2-11: the scanners keep a loop
  label apostrophe so `break flag || { ... }` stays a live disjunction
  while a labelled `break 'outer || { ... }` closure is skipped; a
  disabled conditional whose header block is directly followed by the body
  block, or an attribute run before such a statement, is consumed whole
  (a header that continues past a block was handled only by recheck25
  P2-08). Python's
  `asserted_outputs` requires a supported literal load of the fixture,
  distinguishes `fn(...)` function-pointer types from `fn NAME` items,
  bounds a `for` pattern at `in`, scopes each `match` arm separately,
  scans block-valued headers before the body, installs a typed
  declaration shadow and invalidates destructuring assignments, and
  credits a loader only when its call is the whole initializer. These are
  the handled patterns; a construct outside them can still receive credit
  rather than always being withheld (scoped by recheck25 P3-04).
- recheck23 P2-03 and P2-04: comparison help for a called variable, an
  unknown function, a function name and a unit callee names the peer
  replacement when the other operand's type is known and differs, for the
  direct (non-nested) cases; a unary operand in a unit tail or a condition
  names the print or condition step after fixing the operand, an arithmetic
  operator in a unit tail names the print step, and a comparison in a unit
  tail names comparing the values again before printing
  (`comparison_and_e1104_help_checks_in_context`). Nested operator and call
  argument cases are not covered by these edits.
- recheck23 P3-05 and P3-06: `m1-review.md` now says the frozen
  `repo-checks` check failed only when a compared, non-ellipsis fragment
  could no longer be found in order and keeps the current byte comparison
  separate; the `REQ-072` conformance row links the four new repair tests
  (`comparison_cut_names_each_operand_repair`,
  `comparison_unit_peer_names_both_repairs`, `e1104_names_the_outer_position_step`,
  `end_of_file_main_signature_and_tail_help_are_legal`), and the `E1108` gap
  names the accepted `print` forms before limiting the two earlier rejections
  to unit arguments and nested `print`.
- recheck23 P2-12, P2-13 and P3-02, P3-03: the aggregation validator
  binds each attempt's `work_dir`, `inputs_dir` and `output_root` and every
  run's `input_path`, `output_dir` and `output_path` to that attempt
  directory, requires `compiler_sha256` to equal the installed compiler and
  `workflow_run_url` the run link derived from the runner variables, and
  rejects an `output_size_bytes` below 120 or an `output_allocated_bytes` that
  is not a multiple of 1024. These checks reject the listed contradictions;
  a coherently relabeled record whose paths and metadata all agree with the
  new attempt is not detected (recheck24 P2-12). The listing step imports
  the producer only when a successful measurement needs a fresh summary
  rendering, and the confirmation step reports a failed listing first.
- recheck23 P2-01 and P3-04: `leftover_names_are_escaped_and_keep_one_line`
  now yields nothing on the first pass and injects the line-breaking name
  only on the re-scan inside a private test directory, so no real path is
  handed to the removal code; the test also covers an earlier entry error
  with a known remaining name, and `remove_scratch_leftovers_with` appends
  the escaped remaining names to that earlier error instead of dropping
  them. `test_base` uses a per-process counter and no longer removes an
  existing directory before creating its own.
- recheck22 P3-06 through P3-10 and three conditional risks: the link
  commit step is now `commit_output_with`, so
  `commit_output_refuses_to_rename_when_cleanup_fails` injects a re-scan
  entry failure after the object file is removed and shows that the
  previous output keeps its bytes, inode and mode while the candidate stays
  in the scratch directory; the CLI read-only scratch test gives the
  previous output distinctive bytes and checks its device, inode, mode and
  the `bin` contents. A leftover name reported by the re-scan is escaped
  like the removal message, so a line break in a name cannot split a
  driver error (`leftover_names_are_escaped_and_keep_one_line`). The CLI
  helper comment and the earlier changelog entry now say the
  temp-file-plus-rename only keeps a reader of the published script from
  seeing a partial write, not that it rules out an inherited writable
  descriptor. The build guide describes retained files per canonical name
  after a failed measurement, the Markdown summary as a selection of JSON
  fields, the generator constants as source definitions, and the expected
  stdout as derived from the I/O rules with the observable limits of the
  execution check and the marker test linked; the measurement's output
  directory inventory is stated to be stricter than REQ-087 when a scratch
  directory survives the post-rename cleanup; `m1-review.md` limits its
  frozen `repo-checks` claims to ordered substrings and the trap row as
  existence-only and records the historical glob aggregation; the `E1108`
  conformance gap names both the `E1105` and `E1111` exits.
- recheck22 P2-09 through P2-11 and P3-04, P3-05: the measurement
  validators cross-check the records against the checkout and the
  producer. The aggregation derives the expected stdout, input digests
  and sizes, generator version and the lock/manifest digest from the
  checked-out `scripts/measure_reef_build.py` and rejects a record whose
  rows disagree (a same-length expected-stdout swap, a zero
  `input_bytes`, a foreign `input_relative_path`, a substituted inputs
  digest or a wrong generated version fail). The listing now compares
  each successful `summary.md` byte for byte with a fresh
  `write_summary` rendering of its own `report.json`, stages files only
  into a temporary directory renamed on success (a mid-copy I/O failure
  leaves the final upload tree empty, while temporary bytes can remain in the
  staging tree), and the upload step is gated on
  the listing outcome so a failed listing cannot ship a partial tree;
  the confirmation distinguishes a failed listing from no records.
  `fail` is defined before the aggregation's first use, and
  `/proc/self/mountinfo` is split into records on the byte LF only, so
  a U+2028 or U+0085 inside a mount path no longer breaks the line.
- recheck22 P2-05 through P2-08: the two evidence scanners now treat
  statically disabled code and deferred closures as non-evidence on both
  sides. `#[cfg_attr(all(), cfg(any()))]`, `#[cfg(false,)]`, a disabled
  statement block inside a test (`#[cfg(any())] { ... }`), a closure in a
  match arm and `if (false)` no longer credit a load or stdout; a bare
  function reference (`let _h = build_and_run_fixture;`) is not a call
  with an unsupported slot. Python's `asserted_outputs` installs a `let`
  binding only after scanning its initializer, handles pattern bindings
  (`let (run,) = ...`, `if let Some(run) = ...`) and accepts the loader's
  own `Run` annotation. `disabled_statements_and_arm_closures_are_not_evidence`
  covers the Rust side.
- recheck22 P3-02 and P3-03: the placeholder scan skips a compact Reef code
  sample inside backticks (`fn f(x: Int) -> Int {x}`) while still catching
  a backticked placeholder such as `{symbol}` and Unicode identifiers such
  as `{π}`. Python's `rust_tokens` now starts an identifier with the same
  Unicode Other_ID_Start set the Rust scanner uses (including U+2118), so
  `#[test] fn ℘owner()` is declared on both sides, and the unused
  `inert_macro`/`INERT_MACROS` helper left after the macro-tree skip was
  removed.
- recheck22 P2-04: for the prefixes listed here, an end-of-file
  `E0201` names a completion that passes the checker for the surrounding
  signature. A `main` that closed its parameter list with parameters or
  declared a return type (`fn main(x: Int)`, `fn main() -> Int`) asks to
  remove them and write `fn main() { }` instead of closing the block and
  failing `E1006`; a value tail at end of file in `main` or a unit function
  asks to print it or remove the value instead of writing `;`; and a bare
  `return` at end of file in a function that declares a return type asks
  for a value, because `return;` there would fail `E1107`. The parser
  tracks the enclosing function's signature for these helps and REQ-072
  states the rules (`end_of_file_main_signature_and_tail_help_are_legal`);
  the guarantee covers the listed prefixes, not every end-of-file shape
  (recheck25 P2-06 and P2-07 closed further shapes separately).
- recheck22 P2-03: an E1104 whose operator result cannot satisfy the
  surrounding position now names the position's step as well as the
  operand edit. A comparison or conjunction in a unit tail says to print
  the result in a statement, a nested `(true && 1) == false` keeps the
  outer edit and names the printing step instead of claiming an `Int` is
  required, and a condition alternative (`or call the function as a
  separate statement`) supplies the missing `Bool` condition. E1104 now
  receives the surrounding context (`e1104_names_the_outer_position_step`).
- recheck22 P2-02: every comparison diagnostic now names the unit
  peer's replacement as well as the current operand's edit. A string
  literal compared with a unit callee (`g() == "s"` in a tail or
  `"s" == g()` in a condition), an undefined name, an unknown callee, a
  called variable, a function name used as a value, or a `print` on the
  other side of a unit callee all name replacing the `()` operand with a
  value of the same type (`comparison_unit_peer_names_both_repairs`).
- recheck22 P2-01 (partial) and P3-01: the E1103 help for an `==` or
  `!=` operand under an outer cut now names the right operand edit in each
  branch. A known `Bool` peer beside an `Int` callee says to replace the
  `Bool` operand with an `Int` expression (no more `Bool` expression
  expression), a known `Int` peer beside a unit callee says to compare
  the `Int` operand with another `Int` expression, and an unknown peer
  names the replacement condition. `OperandCut` and `OperandSame` carry
  whether the sibling operand sits directly inside parentheses, so
  `(g()) == log()` says to remove the parentheses around the `()` operand
  before moving both calls, and `(take(print(1)))` no longer tells the
  reader to remove parentheses around an ungrouped `print`
  (`comparison_cut_names_each_operand_repair`).
- recheck21 follow-up (advisor review of the P2-10..P2-12 fix): the
  listing step validates the complete record set before copying anything,
  so an invalid set is rejected before staging; a failed listing prevents
  the upload action from running because the step is gated on the listing
  outcome (recheck23 P2-11). At the time of that change the upload step ran
  with `always()` and would still have picked a staged file up; that
  behavior is historical. A failure while appending the job summary after
  the staged directory was renamed can leave the published tree on the
  runner, but the gated upload action does not run. At that revision a
  non-canonical attempt directory (`attempt-01`), an extra attempt beyond
  `MEASURE_REVISIONS`, an empty `summary.md`, or a `summary.md` whose first
  lines do not name its own attempt was rejected; the current listing
  requires nonempty, freshly rendered summaries when the measurement step
  succeeded, and after a failed measurement a zero-byte canonical summary is
  accepted among the retained records. The aggregation loads the generator from the
  checked-out `scripts/measure_reef_build.py` and requires the recorded
  `generated_workload_sha256` to equal it, so a record cannot substitute a
  consistent self-chosen digest pair. `check_repo.py`'s scan self-check now
  also covers block shadowing, a literal prefix in the assertion slot,
  unsupported siblings in both orders and an assertion inside a match arm.
  A new CLI test drives the production link path with a linker that makes
  the scratch directory read-only: the cleanup failure must keep the
  previous output bytes and leave nothing behind. The CLI tests now write
  their fake `cc` script through a temp file plus rename instead of in
  place, so a reader of the published path never sees a partially written
  script; a concurrent fork can still inherit the temp file's writable
  descriptor until it execs or exits, so this does not by itself rule out
  an ETXTBSY (os error 26) launch of the stand-in.
- recheck21 P3-04 through P3-06: `parser::parse` now validates its public
  precondition before parsing: the slice must be non-empty and its only
  end-of-file token must be the last one, so a missing or early `Eof` gets
  an `E0201` at the start of the file instead of a panic or a silently
  truncated program (`empty_token_stream_is_rejected_without_panicking`
  covers both malformed streams). The `main` parameter-list EOF help is
  pinned for `fn main(x:` and `fn main(x: Int,` as well, with the location
  and message of each prefix, and REQ-072 no longer says an end-of-file
  diagnostic asks for missing text alone: it now states that a prefix which
  cannot be completed by appending text names the removal, and the repeated
  initializer clause is gone. `link.rs` cleanup now takes its directory
  readers as an injected `ScratchEntries` trait, so
  `cleanup_entry_read_errors_are_failures` fails an entry in the first pass
  and in the re-scan after a successful open and checks that either failure
  fails the cleanup instead of formatting a message.
- recheck21 P2-10 through P2-12: the three embedded validators in
  `.github/workflows/ci.yml` now bind a record to the run that made it and
  reject impossible or contradictory observations. The aggregation compares
  `github_run_id`, `github_run_attempt` and `github_sha` with the current
  workflow run, requires 40-/64-character lowercase hex digests, checks the
  generated workload digest against the environment, and requires the stored
  medians, block conversion, quiet streams, stdout byte count and non-negative
  finite numbers to agree with the runs (an infinite or negative value, a
  `bytes_written` that is not blocks times 512, or a stale median is now
  rejected). The listing stages only attempts `1..MEASURE_REVISIONS`, refuses
  an empty `summary.md` or a missing file on success without writing a
  manifest, and the confirmation requires a `files` list with unique canonical
  paths in the planned set, non-negative integer sizes and 64-hex digests; a
  missing manifest is accepted only when the measurement did not succeed.
  `docs/development/builds.md` describes the extended checks.
- recheck21 P3-07 and P3-08: `scripts/measure_reef_build.py` now takes
  each workload's SHA-256 when the input is staged, checks it again just
  before and just after every build, and records the staged digest in the
  run and workload records. A build that rewrote its own input is
  rejected, and the recorded digest can no longer describe bytes written
  after compilation. `/proc/self/mountinfo` fields are now split on ASCII
  spaces only, so a non-breaking space (U+00A0) in a mount path stays part
  of field five instead of splitting it; a mount such as `/mnt/a\u00a0b`
  now matches instead of falling back to `/` (`builds.md` describes both).
- recheck21 P2-04 and P2-05: the two evidence scanners now resolve a
  test declaration and its body from the same enabled item. Python's
  `collect_items` walks the item scope once and records the name and the
  body together; `declared_tests_in` and `function_body` are thin
  wrappers over it. Rust's `collect_fixture_owners` skips items under a
  cfg that is always false and marks a short name shared by two enabled
  items as unsupported. Both sides read a trailing comma in a cfg list
  (`cfg(any(),)`) as the same predicate and treat an inner
  `#![cfg(any())]` as disabling its module. Visibility words such as
  `pub` no longer clear a pending always-false cfg, so
  `#[cfg(any())] pub mod cases { #[test] fn owner() {} }` declares no
  test on either side (`disabled_items_do_not_supply_test_evidence`).
- recheck21 P3-03: the corpus placeholder scan in
  `compiler/tests/diagnostics.rs` now reads a whole Rust identifier
  inside the braces, so a leftover `{type2}` or `{MAX}` in an expected
  message, reason or help is caught like `{symbol}` is; the old scan
  stopped at the first digit or capital. `placeholder_scan_reads_full_
  identifiers` pins both directions, including the Reef code samples
  (`fn main() { }`) the scan must leave alone. The comment in
  `help_text_never_contains_an_unsubstituted_placeholder` no longer
  claims the corpus check visits every help source: branches absent
  from the corpus are not visited there. The `REQ-072` conformance row
  now links the article, repair and comparison-cut help tests.
- recheck21 P2-01, P2-02 and P3-02: the argument-count help for an
  `==` or `!=` operand no longer stops at the count. `OperandCut` now
  carries the sibling operand's type (`peer`), so an E1103 on one side
  names the edit the comparison still needs: produce a value and
  compare two values for a unit peer, replace the unit side for a
  value peer, or compare the matching type when the callee returns
  another. When the sibling's type is not yet known the advice names
  two comparable values rather than one, because the sibling may be
  unit (P2-02). The parentheses flag now marks a call or `print` that
  sits directly inside a group; an operand reached through another
  expression clears it, so `(n() + 1) * 2` is not told to drop the
  grouping parentheses and change the precedence (P3-02).
  `comparison_cut_names_the_operand_and_keeps_the_group` pins each
  sentence and checks the named repairs.
- recheck21 P2-03 and P3-01: five semantic help templates no longer
  name a repair that leaves another diagnostic. An unknown callee in a
  unit tail now asks for a unit callee or a statement `print(...)`
  instead of a value-returning tail; an ordering operator with a unit
  and a `Bool` operand asks for both `Int` replacements and names two
  unit operands as both sides; a string compared with a unit operand
  names the print and statement steps plus the comparable values; and
  a string inside an operator whose result cannot satisfy the
  surrounding position names the operand edit and the outer step.
  The mismatched non-unit E1103 join no longer renders "and and"
  (`help_repairs_leave_the_program_accepted`).
- recheck20: semantic help text no longer reads "a `Int`" or
  "an `Bool`". The article now follows the type it names: `type_article`
  returns "an `Int`", "a `Bool`" and "a `()`", and every help template
  that put an indefinite article in front of an interpolated type name
  now goes through `type_article` (or the existing `operand_article`
  when the phrase ends in "expression") instead of hard-coding the
  article. Templates that name a type without an article ("of type
  `{}`", "its `{}` result") keep their direct interpolation. The new
  `operand_help_articles_match_the_type_name` test asserts the correct
  rendering and rejects the wrong-article strings across the operand,
  comparison, call-arity, tail-value and string-literal help branches.
- recheck17 R17-P3-05 remaining item: `docs/development/builds.md` said the
  confirmation step fails when there is "no artifact id and no digest"; it
  fails when either one is missing. The same paragraph now also names a
  malformed manifest and notes that a failed run's artifact can include an
  attempt that wrote report.json but no summary.md.
- recheck17 R17-P3-06 remaining item: `docs/guide.md` and the changelog no
  longer say every task row is a program you can build and run with the
  exact stdout the contract requires. The `print_bytes.rf` row compares
  bytes inside its test and the `err_type_mismatch.rf` row is rejected at
  build; both say `No stdout` and defer to the named test.
- recheck20: `wrong_argument_count` now has an `OperandSame(Some(HType::Unit))`
  arm. When the other operand of `==` or `!=` is unit, the argument-count
  help names the replacement step as well, because fixing only the count
  still leaves the comparison rejected as E1104. `comparison_count_help_`
  `names_the_matching_type_step` covers both a unit callee and an `Int`
  callee on the right of a unit operand.
- recheck17 R17-P3-05 remaining item: `scripts/measure_reef_build.py` now
  compares the working directory's entry list before and after each build.
  The build runs with `cwd` set to the input directory, and REQ-087 also says
  the compiler leaves no other files in the working directory; previously
  only the output directory was inventoried, so a leftover in the working
  directory went unseen. The build guide's contract table names that check.
- recheck20: `docs/guide.md` no longer says a `No stdout` row's loading test
  is "counted by an assertion". `repo-checks` only requires that the named
  test's own body passes the fixture to a loader helper at its name slot;
  it does not require an assertion on that load.
- recheck20: `docs/development/m1-review.md` order 4 now states what the
  baseline `repo-checks` actually proved: fixtures and declared tests existed
  and, when the named test had one literal `assert_ran`, each listed value
  appeared in order in it; fixture-to-loader binding, exact bytes and the
  `No stdout` row came later and are described in the maintenance note. The
  build guide's aggregate paragraph now names
  `total_peak_resident_kib_sum`, and the measurement notes no longer say the
  run records are "above" in sorted JSON.
- recheck20: the aggregation validator also requires the run metrics and the
  aggregate totals to be integers (`peak_resident_kib`,
  `filesystem_output_blocks`, `bytes_written`, `output_size_bytes`,
  `output_allocated_bytes`, the three totals) and the timing metrics to be
  real numbers rather than bools; `input_sha256` must be a non-empty string
  on every workload, so a report can no longer blank or drop it in every
  attempt. The confirmation step rejects a manifest whose
  `expected_attempts` is not the integer it was passed or whose entries are
  not objects with non-empty path and sha256 strings, or that is not a
  JSON object; an unparseable manifest gives the same explicit error.
- recheck20: the CI aggregation validator compares exact JSON types. A
  measurement index written as `2.0` or `true`, an aggregate count of `4.0`,
  a build or program exit recorded as `0.0` or `false`, and a run number of
  `true` no longer pass as the expected integer; `exact_int` requires a
  Python `int` (not a `bool` or `float`). The `--measurement-index` help
  text now matches its default: CI passes the 1-based attempt number and a
  local run keeps 0.
- recheck21 P2-06 through P2-09: `asserted_outputs` and `loads_fixture` in
  `scripts/check_repo.py` now track `let` bindings per lexical block, so a
  shadowing binding in an inner block or a typed `let` rebinding ends the
  earlier loader association instead of being attributed to the outer
  variable. The asserted stdout must be one whole string literal: a
  literal that is part of a larger expression (a method call or an
  operator) is not the asserted bytes. Any macro token tree is skipped,
  not only the known inert names, and an `async` body or an `if false`
  branch is skipped as well because it does not run when the test does. A
  loader call whose name slot is not a whole literal makes the whole body
  untrusted, on both sides. The scan also keeps a final block as a tail
  (`build_and_run_fixture({ { "hello.rf" } })`), treats a macro statement
  before the tail as a statement, and reads a `match` arm's leading `|` as
  a pattern after `=>`, so the Python and Rust scanners agree on those
  inputs. `docs/guide.md` and the `m1-review.md` maintenance note now
  describe the guarantee as a supported source pattern rather than proof
  of execution.
- recheck20: `asserted_outputs` in `scripts/check_repo.py` now skips nested
  `fn` items, closures and inert macro token trees in the test body. A
  binding or `assert_ran` literal written inside an uncalled nested function,
  a closure or a `stringify!` argument is no longer credited to the test, so
  a guide row cannot cite a stdout literal the test never asserts.
- recheck20: `scripts/check_repo.py` now resolves the guide's evidence the
  same way the Rust traceability checks do. `test_declarations` reads item
  scope only: it skips every function body and trait body and descends into
  `mod` blocks, and a test disabled by `cfg(any())`, `cfg(false)` or
  `cfg(all(..., any()))` is not declared while a target predicate such as
  `cfg(unix)` keeps it. `function_body` finds the named function in item
  scope, so a nested `fn` with the same name is not taken for the test.
  `loads_fixture` skips nested `fn` items, closures and inert macro token
  trees, and resolves the helper's name slot through redundant parentheses
  and a block tail expression, so `No stdout` rows no longer accept a load
  inside an uncalled closure or nested function and do accept a
  parenthesised or block-tail name. Item signatures are read by delimited
  groups, so operators in array lengths and return types cannot open or
  close a body.
- recheck19: the scratch-directory cleanup now has its own doc comment again,
  and `remaining_entries` reports a re-scan that cannot enumerate the
  directory instead of letting it read as an empty one, so the output is not
  committed over a leftover (`remaining_entries_reports_an_enumeration_failure`,
  `remaining_entries_accepts_a_missing_directory`). The M1 review's `E1108`
  gap row names the codes that actually reject a unit argument (`E1105`) and a
  nested `print` (`E1111`), and the changelog entry for the
  object-determinism test records the single-host, single-path scope of that
  comparison.
- recheck18: three diagnostic-help defects and two hardening items. The
  argument-count help for a value callee on the left of `==` or `!=` now
  names the matching-type step, so following it does not leave the
  comparison rejected; an arithmetic operator in a `Bool` position no longer
  prints the literal `{symbol}`; and a `main` parameter list cut off at end
  of file names the removal instead of asking for a parameter to be
  completed, which would fail `E1006`. `parser::parse` rejects an empty token
  slice with a diagnostic instead of panicking, and `link.rs` treats an
  unreadable scratch-directory entry as a cleanup failure on both passes.
- recheck17 R17-P3-01 through P3-04: the AOT measurement records now bind
  each attempt to itself. Every `report.json` carries the attempt index at
  the top level, in its environment block, on each workload and on each run,
  together with the expected workload list, the revision, the compiler
  digest, the inputs digest and each run's own input digest. The CI
  aggregation rejects a record whose index, workload list or digests
  disagree with its directory or with the other attempts, and a run that
  records a failed build, a nonzero program exit or a missing stdout match.
  Listing and upload go through one manifest of `attempt-N/report.json` and
  `attempt-N/summary.md` files with their sizes and SHA-256 digests, and the
  confirmation step re-reads that manifest. The atomic-write comment now
  states what it does not guarantee, and `/proc/self/mountinfo` escapes are
  decoded before a mount is matched.
- recheck17 R17-P2-06 through P2-08: the traceability checks in
  `compiler/tests/diagnostics.rs` now read item boundaries by groups, so
  operators in array lengths, return types and const generic arguments
  cannot expose a nested function's loader. File-scope macro token trees
  are inert and cannot add or replace a test record; `cfg(any())` and
  `cfg(false)` tests are not declared while `pub`, `async`, `unsafe` and
  `mod` tests are. Closures are told from the `||` operator, a match arm's
  leading `|` is a pattern, and only the helper's name slot counts, with
  an unsupported argument or item boundary recorded as such so the
  conformance check rejects it instead of trusting a partial scan. The
  fixture owner is keyed by file and name, and `fixture_ownership_
  reads_item_boundaries_and_argument_slots` covers the review's
  counterexamples with their controls.
- recheck17 R17-P2-03 through P2-05: the guide's task-set check now reads
  Rust source through one tokenizer. Line and nested block comments, string
  literals and macro token trees are skipped, so a `#[test]` inside any of
  them is not a declaration and a `/` inside a line comment no longer hides
  real tests. `No stdout` rows must name the test that loads their fixture,
  expected bytes must match the literal asserted on the same loader result
  variable (bound until rebound), and only the M1 escapes are decoded.
- recheck17 R17-P2-02: an undefined variable inside an operand of a unit tail
  (for example `fn main() { missing + 1 }`) keeps the block's `()` requirement
  in its help, so the suggested edit also prints the result in a statement.
  A name on the unknown side of `==` or `!=` now names both comparable types
  (`Int` and `Bool`) instead of an untyped `let` that would still fail. The
  corpus gains four cases, and the help test gains checked repairs.
- recheck17 R17-P2-01: a `let` whose `=` is missing at end of file now names
  the `;` and every still-open block in its help, not just `=` alone. The
  diagnostic corpus gains `let_without_equals_at_end_of_file` and
  `nested_let_without_equals_at_end_of_file`; the corpus count is now 143.
- recheck12 T6: two e2e tests cover arithmetic extremes and observable
  evaluation order. `req_054_min_as_divisor_succeeds` checks the success
  path with `Int::MIN` as the divisor (`max / min` is 0, `max % min` is
  `max`, `min / min` is 1, `min % min` is 0, `-1 % min` is -1), and
  `req_016_short_circuit_nested_operand_order` prints through `trace` and
  `mark` to pin left-to-right order, skipped right operands, and the value
  kept across the skipped branch for nested `&&` and `||`.
- recheck12 T5: the traceability checks in `compiler/tests/diagnostics.rs`
  now tokenize the scanned Rust sources and skip comments, so a `#[test]`
  or `fn` inside a line comment, a nested block comment, or a multi-line
  string or raw string is not a declaration. Fixture ownership is also
  bound to the fixture-loading calls (`build_and_run_fixture` and
  `copy_fixture`) instead of any string mention, so a fixture name stored
  in a `let` binding or a comment no longer counts as loaded; the unit
  tests add those counterexamples.
- recheck12 T4: REQ-084 now has an observable side-effect check.
  `req_084_build_does_not_execute_the_linked_program` uses a `cc`
  stand-in that builds a real ELF program writing a marker file at an
  absolute path when it runs; after `reef build` the marker is absent and
  the output directory holds only the expected files, while running the
  output explicitly creates the marker.
- recheck12 T3: the linked-ELF boundary checks gained their missing
  controls in `compiler/src/link.rs`. `PT_INTERP` now has the shortest
  valid segment (`b"a\0"`) and a first-byte-only fault (`b"\0a\0"`, plus a
  longer leading-NUL path with a terminator). The `PT_LOAD` entry-point
  test now separates `p_vaddr + p_memsz - 1` (accepted) from `+ p_memsz`
  and `+ p_memsz + 1` (both refused), adds an overflowing
  `p_vaddr + p_memsz` candidate, and accepts an entry in the memory-only
  tail of a `0 < p_filesz < p_memsz` executable segment while refusing
  one past that tail.
- recheck12 T2: the REQ-064 chunked-write tests now pin the retry range and
  the newline boundary. The middle-chunk test uses a cycling byte pattern,
  asserts the exact shim log `short 1024 1024 3` then `fail 1027 1021 -1`,
  and has the shim check that the retry buffer starts at the fourth byte of
  the middle chunk. `req_064_newline_belongs_to_its_chunk` compares a
  1024-byte string (the newline lands in a later chunk and is written) with
  a 1023-byte one (the newline travels inside the failed chunk and is
  dropped); both exit 0 with empty stderr.
  `req_064_zero_progress_middle_chunk_keeps_later_chunks` returns zero from
  the middle chunk and asserts that the later chunk, the newline, and the
  next print are still written.
- recheck12 T1: the diagnostic corpus now pins the stable location of a
  parenthesised binary result in an annotated `let`, an assignment, and a
  call argument (`let_parenthesised_binary_result`,
  `assign_parenthesised_binary_result`,
  `argument_parenthesised_binary_result`), reported at the outermost `(`
  of the group and, for an argument, at the argument's own `(` rather
  than the call's argument list. Two more cases keep operand and
  condition positions: `let_parenthesised_add_bool` (E1104 at `+`) and
  `if_parenthesised_add_condition` (E1102 at the condition's `(`). The
  corpus count is now 137.
- recheck12 C3: REQ-087 now states that a linked ELF program header
  table must start at or after the end of the 64-byte header (`e_phoff`
  at least 64), as Reef's own static screening condition rather than a
  kernel requirement. `check_linked` already refused a table inside the
  header; `check_linked_requires_the_program_header_table_after_the_elf_header`
  now pins `e_phoff` 63 and 0 as refused by the overlap rule alone and
  64 as accepted.
- recheck12 C2: the E0204 help that names nested blocks now says which
  count it reports. It is one more than the open blocks past the bound,
  and the compiler refuses the next block before more than 512 are open,
  so the help always names one block: the smallest number that brings the
  refused level under the bound, not the number that makes the whole input
  fit. REQ-041 says so, and a new CLI control builds 514 nested blocks to
  pin that they are refused at the same 513th `{` with the same help as
  513, since the report stops at the first refusal.
- recheck12 C1: REQ-064 now says which chunk a newline belongs to and what a
  failed wait means. A chunk is the unit that is written and that can fail;
  a failed chunk drops its unaccepted bytes, including a newline it holds,
  and neither the newline nor those bytes are written later, while a
  newline in a chunk not yet tried is still attempted. A wait for the
  descriptor that fails with an error other than interruption ends the
  chunk like a write that makes no progress, and an interrupted wait leaves
  the chunk pending. A failed middle chunk therefore leaves a gap inside
  the line rather than a truncation at its end. REQ-061 now says `print`
  returns normally when the operating system refuses part of the line, so
  the two requirements agree.
- recheck12 B1: a linker that reports success but leaves extra entries
  in the scratch directory (an extra file, or a nested directory without owner
  write permission) no longer leaves them behind: the entries are removed
  before the output is committed, with owner access restored on nested
  directories, and anything that still remains makes the build fail before
  the rename with an error naming it. New unit and CLI tests cover both.
- recheck13 R13-01: an assignment whose value expression reaches the end of
  the file now lists the statement's `;` between the value's own closers and
  the enclosing `}` (for example `x = (1` owes `);}`), matching a `let`
  initializer; a complete value names the `;` once from the explicit check.
- recheck12 A6: end-of-file help now keeps every open closer when the
  message offers two alternatives (`fn main() { print(1)` still owes `}`),
  lists the `;` of a `let` before the block's `}`, adds the `}` a completion
  opens (`if true` owes two `}`), names `main`'s zero-parameter rule
  (`fn main(`), and offers the bare `return;` at EOF. Non-EOF `let x: Int;`
  and `-> ()` now name an initializer / removing the return type.
- recheck12 A7: a parenthesised group refused at the nesting bound (for
  example 511 blocks with `let x = (1);`) now gets the expression help
  instead of the remove-blocks help, because `expression_at` knows the level
  comes from the group; a literal leaf or a call argument leaf still names
  the blocks.
- recheck12 A5: a unit function used as the unknown left side of `==`/`!=`
  no longer says "the other side's type" (it names `Int` or `Bool` and
  compare the other operand); a unit function in a condition keeps the
  `Bool` condition; and an `E1002` unknown callee in a condition, operand,
  tail, value, return or comparison position names the return type or
  statement step too.
- recheck12 A4: an `E1111` in an operand position now names the operand
  type (`an `Int` expression`, a `Bool` expression) and the comparable types
  for `==`/`!=`, a nested operand names the operand type plus the outer
  step, and a parenthesised `print` says to remove the parentheses before
  running it as a statement.
- recheck12 A2: an `E1103` whose call would still be rejected after the argument
  count is fixed now names the second step for every position: an
  unconstrained value position (`let x = log()`, `print(log())`) and
  `== `/ ` !=` left side with a unit callee, an operator operand whose
  result cannot satisfy the position (`if n() + 1 {}`), and a unit tail with a
  value callee. A parenthesised call also says to remove the parentheses
  before it becomes a statement.
- recheck12 A1: nested operators keep the outermost mismatch, so an undefined
  name inside `missing + 1 < 2` as an `Int` tail, `!(missing && true)` in an
  `Int` tail, `!(missing + 1)` as a condition, and `return missing + 1;` in a unit
  function now names the operator the position rejects; a compatible
  control like `if missing * 2 < 1 {}` is unchanged. Direct operand
  requirements also propagate (Kind::Operand).
- recheck12 A3: an `E1104` reason now states the operator's own rule
  (`&&`/'||' require `Bool`, `==`/`!=` require both operands to have the
  same type), and a result-type conflict no longer suggests an edit that
  changes the result type wrongly (`true + false` in an `Int` position no longer suggests
  `==`). An `E1101` from `&&` or `||` names the logical operator instead
  of calling it a comparison.
- recheck11: clarified the `PT_INTERP` rule (the last byte must be NUL; internal
  bytes are ignored by the kernel, so zero padding and `/lib/ld.so\x00X\x00` are
  accepted; link tests pin all three shapes); documented the non-Unix
  same-file comparison gap in REQ-081 and the conformance gaps; added Linux
  end-to-end tests for a short write in the middle chunk that then fails
  (accepted prefix kept, later chunks and the next print still written) and
  for a `poll` failure with a non-EINTR errno after EAGAIN.
- recheck11 A6: the E0204 help counts the refused construct once: 513
  nested blocks including the function body now say to remove at least 1 block
  instead of 2. The help now decides by the expression levels already open
  rather than the next token, so 511 parentheses around a value in a `let`
  suggest simplifying the expression instead of removing blocks; a leaf under
  a full block stack still names the blocks. REQ-041 and the CLI test cover
  both cases.
- recheck11 A5: fixing a call's argument count can still leave a call rejected
  at the same position when the callee returns unit or another type. The
  E1103 help now names the second step for a condition, annotated `let`,
  operand, or comparison operand (compare the result, call as a statement
  first, or supply an expression of the needed type), and says nothing extra
  when the result already fits. An annotated `let` with a unit initializer
  keeps its expected type in the E1105 help.
- recheck11 A4: end-of-file help now counts every open closer instead of
  de-duplicating by kind. `fn main() { print((1` names both `)` and `}`
  (only the innermost `)` the message already asks for is dropped), and
  `fn main() { {` names both `}`. Two items join with "and" and longer runs
  with commas. REQ-072 and the parser unit test cover nested groups, nested
  blocks, and the repaired sources.
- recheck11 A2: an outer type requirement is no longer lost through nested
  operators. `if missing * 2 + 1 {}` now names both steps (declare `missing: Int`, then
  compare the result for a `Bool` condition), as do the return, tail, and
  annotated-`let` forms; the help now names the operator that produced the
  value (`the `!` expression`, `the `&&` expression`) instead of calling every
  mismatch a comparison. REQ-072 updated; sema tests cover the two-level nesting
  and a positive control where the inner result already has the needed type.
- recheck11 A1: a type mismatch where a binary operator produces the wrong type
  for its position now reports E1101 at the start of the whole expression, as
  REQ-031/REQ-032/REQ-071 require, instead of at the operator token. A
  parenthesised tail or `return` operand reports at its opening
  parenthesis; the help still names the position (tail value, returned value,
  or expected type) and says whether arithmetic or a comparison produced the
  value. Operand errors (E1104) still report at the operator. New corpus cases
  `binary_result_in_tail`, `parenthesised_tail_binary_result`, `parenthesised_return_binary_result`
  and sema location assertions; corpus count is now 132.
- recheck11 A3: a `print` used as an `if` or `while` condition (directly or in
  parentheses) now keeps the condition-aware help: move the call to a statement
  first, then give the condition a `Bool` expression such as `true`. The arguments
  are still checked before the `print` itself is rejected; REQ-072 lists the rule and
  the corpus cases `print_as_if_condition` and `print_as_while_condition` pin it.
- recheck10: an end-of-file syntax error inside a function parameter list
  (for example `fn main(x`) now names the parameter list's closing `)` as
  well as the missing `:`, because the parser records the `)` in its
  open-closer list from the `(` until the list closes; the fixed head now
  parses and `parser::tests::end_of_file_help_names_remaining_closers`
  covers a list cut off after the name and one cut off after the type.
- recheck9: high source positions are now checked all the way to the output
  text: synthetic unit tests build positions past `u32::MAX` and at
  `u64::MAX` with `Location::new` and assert that the diagnostic text, the
  JSON numbers, and the runtime trap message table keep every decimal digit
  (`diag::tests::high_locations_keep_every_decimal_digit`,
  `codegen::tests::trap_messages_keep_high_locations`).
- recheck9: REQ-064 now limits the complete-line guarantee to a write that
  ultimately succeeds, matching the failure rule that a chunk which cannot
  make progress is dropped and later chunks and prints are still attempted.
- recheck9: a syntax error at the end of the file now names the open blocks
or parentheses whose closing tokens are still missing, so a fix for the
reported token does not leave the file rejected for a missing `}` or `)`.
The parser tracks open blocks and parentheses; REQ-072 states the EOF rule
and `parser::tests::end_of_file_help_names_remaining_closers` checks a
missing `;` and `}` together, an unclosed call argument list with its block,
and a bare missing `}`.
- recheck9: an undefined name inside an operator operand whose result
cannot satisfy the surrounding condition, `return`, tail, or expected type
now gets a two-step help (declare the name for the operator and make the
position valid, for example compare the result). Previously `if missing + 1
{}` suggested declaring `missing: Int`, which still failed with E1102.
`Context::OperandCut` carries the operator's operand type, its result
type, the needed type, and the position kind; REQ-072 lists the rule and
`sema::tests::diagnostic_help_suggestions_check` applies each suggested
fix.
- recheck8 C7: the fixture-ownership check used to accept a fixture named
only in a comment, because it scanned the raw body text. The body scan now
strips line comments first (`fixture_mentions`), and a new test pins the
negative cases: a comment does not count, a string literal does, and a
`#[test]` inside a plain or raw string or after `//` is not a declaration.
- recheck8 C5: end-to-end write-shim tests now cover a partial write whose
remaining bytes then fail (the accepted prefix of the line is kept and the
next `print` still writes; a trap message keeps its accepted prefix and
exits 70), a write that returns EAGAIN followed by a poll interrupted by
EINTR (the poll is retried with the same descriptor and POLLOUT, logged in
order: write, poll, poll, write), and Int digits crossing the print buffer
boundary at 1,003/1,004/1,005 bytes. The existing shims set their injected
`errno` after writing the log, so a log operation cannot change the error
the runtime observes.
- recheck8 C3/C4: end-to-end tests now cover a nested loop whose inner
`continue` must target the inner loop (`12`/`22` output and an `end` after
each outer iteration), the static reachability of a `break` after an inner
loop (two accepted programs and the `E1107` when the outer break becomes
reachable), two trapping candidates in one expression (the left one is
reported, and swapping the operands changes the trap and its position), and
a call whose second argument traps (the first argument's output is the only
stdout and the callee body never runs).
- recheck8 C1/C2: end-to-end tests now check that names are case-sensitive
and may use Unicode letters across the lexer, name resolution, emitted
symbols, and entry-point choice (`Reef`, `REEF`, `reef`, and a name ending
in U+0662 each return a different number; a program with only `Main`
reports `E1005` at 1:1); and that both overflow directions of addition,
subtraction, and multiplication trap at the operator with the exact
position and a visible prefix, while the boundary products and sums print
normally.
- recheck8 B2/B3/B5: REQ-041 now defines the tree height (a block is one
level, an expression position inside a block is one more, a leaf adds no
height of its own) separately from the `E0204` position, with the position
listed for each construct (block brace, group paren, prefix operator, fold
operator, call argument); `diagnostics.md` states that the per-function
parameter and body checks interleave in source order, that `fn print` is
parsed only to produce `E1003` after the whole file parses, and that a call
checks its callee and argument count before its arguments while `print`
checks its arguments first; REQ-064 states that a failed write truncates the
line at the chunk boundary that could not be written and later chunks and
lines are still attempted. Two corpus cases pin the wrong-argument-count
and `fn print` order (corpus count and README now 129 cases).
- recheck8 A10: `Location` line and column are 64-bit and the lexer counters
saturate instead of wrapping or panicking past the old `u32` limit, so a
source longer than 4,294,967,295 characters keeps a one-based position.
REQ-002 states the 64-bit one-based positions; `lexer::tests::position_
counters_saturate_instead_of_wrapping` checks the boundary without
allocating a huge source.
- recheck8 A8/B4: an `E0105` suffix that cannot start a name (a Unicode
digit such as U+0662 or a reserved word such as `fn`) is told to be removed
or the number rewritten as decimal, because an operator cannot separate it;
a real name suffix keeps the operator advice. REQ-007 states that the suffix
rule is checked before the range rule and the operator advice only applies
to a name suffix; the lexer unit test and three corpus cases pin an
out-of-range number with a suffix, `1fn`, `1` + U+0662, and a valid
identifier that continues with that digit.
- recheck8 A9: an `E0204` for a leaf under open blocks (for example the
argument of a call that already sits at the bound) now names the number of
nested blocks to remove instead of suggesting a `let` split that cannot
reduce the depth; an expression with levels of its own keeps the simplify
or split help. REQ-041 states the two helps, and a CLI test checks the
510/511 block boundary and that the suggested edit builds.
- review-9a99154 3 and recheck8 A3-A7: diagnostic help now names an edit
that checks in the position where the error is reported. A unit value or
`print` in a value position names the type the position needs, and a
parenthesised call is told to drop the parentheses before it becomes a
statement; a call, a name, or an operator whose result cannot satisfy a
non-unit function tail or `return` operand names the value the function
needs; an annotated `let` rewrites only the `E1105` its own initializer
raises; a unit operand of `==` or `!=` is replaced by a comparable value in
both directions; an `E0201` at the end of the file asks for the missing
text alone and a missing `)` names closing the argument list. REQ-072 lists
these rules; the diagnostic corpus, the traceability row, and
`sema::tests::diagnostic_help_suggestions_check` and
`parser::tests::unexpected_token_help_is_actionable` follow them.
- review-9a99154: the static ELF check now also refuses a program header
table longer than 65536 bytes, a `PT_INTERP` shorter than 2 or longer than
4096 bytes, and a `PT_INTERP` whose last byte is not NUL (with a separate
message when bytes follow the terminator); every early link failure now
reports a cleanup error on the same line, and a removal error for a file
that the recursive directory removal already deleted is dropped; test
literals in `link.rs` use `\x00` escapes instead of raw NUL bytes, the
Unix build no longer warns about unused `Path` imports in the driver, and
dead branches in the lexer and `expected_tail` were removed. REQ-087
states the new limits and the cleanup rule.
- recheck8 A1/A2/B1: a linker failure detail now escapes every known path (partial output, object, scratch directory, and the output directory) in one left-to-right scan with the longest match, so a directory whose name contains a backslash is escaped exactly once and a parent directory the tool quotes is escaped too; on every link failure the temporary files and the scratch directory are removed explicitly, restoring the owner access bits of this build's own directory when a tool stripped them and naming any remaining file on the same error line; the static ELF check now also requires `e_entry` to lie in an executable `PT_LOAD` segment with file content and a `PT_INTERP` path to be non-empty and NUL-terminated. Add `link` unit tests and CLI tests for the escaped directory, the restored permissions, and symlink, dangling-symlink, and directory products. REQ-087 and REQ-090 state these rules.
- recheck7 C1-C5: acceptance controls in the nesting CLI tests now require a
  zero exit status, silent streams, and a produced output on a supported
  host (or the unsupported-host driver error elsewhere), and a new CLI test
  pins the call-argument boundary in both argument orders with text and JSON
  locations; end-to-end tests check that a discarded bare-block tail is
  evaluated and that an `else if` condition after a taken branch is not
  evaluated; the phase-order diagnostics test checks the verified lexer and
  parser columns and adds an invalid UTF-8 source hard-linked to the output
  (the same-file refusal wins before reading); the special-output CLI test
  checks the FIFO, Unix socket, and directory types and identities are kept,
  and a `link` unit test covers `check_replaceable` for those kinds and a
  device node; the diagnostics registry is enumerated from one macro-generated
  `codes::ALL` list, the E0204/E0205 coverage comes from running the real
  binary on the generated programs, and every traceability row must name a
  well-formed test reference (with a synthetic regression test for a
  malformed one).

- `print` formatting of `Bool` values and decimal `Int` digits in generated
  code.
- `print` output and trap messages retry a partial `write` instead of losing
  the remaining bytes.
- The linker creates its temporary object in a private, exclusively created
  directory instead of a predictable path.
- A `print` expression as the operand of `return expr;` is now reported as
  `E1111` in a unit-returning function, as in every other return position.
- `print` formats into a fixed-size stack buffer and streams longer lines in
  chunks, so the stack frame no longer grows with the source text.
- `print` evaluates all of its arguments in order before writing any of the
  line, including when the line is streamed in chunks.
- All `print` statements in a function share one 1 KiB print buffer, so a
  recursive function with many print sites does not reserve a buffer per site.
- A unit expression as the operand of `return expr;` is now reported as
  `E1105` in a unit-returning function too, as in every other return position.
- A tail expression in a function whose body cannot complete normally is
  checked without requiring it to match the declared return type (REQ-032).
- A command-line argument that is not valid UTF-8 is reported as a usage
  error instead of panicking.
- A backslash immediately before a line feed inside a string literal is
  reported as an unterminated string (E0102), not an invalid escape (E0103).
- Arguments after `--help` or `--version` are a usage error instead of being
  silently ignored.
- Trap messages are written through the same shared print buffer in bounded
  chunks, so trap sites no longer reserve a stack slot each.
- Each function declares only the functions it calls, instead of every function
  in the program (quadratic in the number of functions).
- `reef build` refuses an output path that names the same file as its input,
  instead of overwriting the source.
- Flow analysis visits each statement once, so deeply nested `loop` and block
  statements no longer take exponential time.
- Integer formatting shares one 24-byte digit scratch slot per function, so
  many `print_int` sites do not reserve a slot each.
- Callee references are stored in a sparse map, so a program with many
  functions no longer initializes an N-entry table per function.
- The panic hook is installed by the executable entry point, so calling the
  public driver API no longer alters the host process's panic handling.
- String literals live in the object's read-only data section and are copied
  with `memcpy`, instead of emitting one store instruction per byte.
- String literal lookup is a binary search over the sorted literal table.
- The source-overwrite check compares device and inode numbers, and an output
  path that is not a regular file is refused instead of replaced.
- A call resolves in the function namespace first, so a declared function is
  called even when a variable of the same name is in scope (REQ-024).
- Trap messages live in the object's read-only data, so a trap site no longer
  emits one instruction sequence per message byte.
- A `print` expression's arguments are checked before its result type is
  rejected, matching the documented diagnostic ordering.
- `write` retries EINTR and waits for writability with `poll` on EAGAIN, so a
  transient failure no longer drops the rest of the line.
- A parenthesised `print` expression is checked argument-first like a direct
  one, so grouping does not change diagnostic ordering.
- A failed `poll` is checked: an interrupted wait retries, other errors end
  the write attempt instead of spinning.
- Single-assignment local bindings and parameters are kept as direct SSA values
  instead of Cranelift variables, so a function with many non-overlapping
  `let` bindings no longer grows SSA bookkeeping quadratically; only slots
  targeted by an assignment keep variable tracking.
- A chain of prefix operators is parsed iteratively, and the build pipeline runs
  on a thread with a 64 MiB stack, so a deeply nested expression no longer
  overflows the compiler's stack and aborts without a diagnostic (REQ-078). The
  pipeline returns its outcome to the calling thread, so a caller that holds
  the standard-error lock cannot deadlock against it.
- A nested `print` argument is checked argument-first like a parenthesised one,
  so `print(print(missing))` reports the undefined variable (E1001), not E1111.
- Each function's shared `print` buffer is sized to that function's widest
  `print` line, capped at 1 KiB, so a recursive function that prints short
  lines no longer reserves a kilobyte per frame.
- The room reserved for an integer `print` argument is its real decimal width,
  so a line that fits the buffer is written with a single `write` (REQ-064).
- The write retry loop is one shared internal function per object file instead
  of being inlined at every `print` and trap site, so many sites no longer
  multiply the basic blocks a function carries.
- `print` stages its argument results in one stack slot shared by every
  `print` site of the function and sized to the widest site's expression
  argument count, so a long argument list no longer keeps every result live
  across the formatting code, and neither many print sites nor many string
  literals grow the frame. A line that fits the buffer is formatted without a
  flush branch, so compile time stays near linear in the number of arguments.
- The print buffer and the argument staging slot are sized from the `print`
  sites that lowering actually emits, so a tail after an explicit `return`
  cannot inflate a recursive function's frame.
- Add a test that compiles one source twice and requires byte-identical object
  files, so no emitted order can start depending on a hash map's iteration
  order (REQ-088). The comparison fixes the target ISA and the input path on
  one host, so it does not establish determinism across CPUs or paths.
- Add an end-to-end test that deletes the source file and runs the produced
  program from another directory with an empty environment (REQ-083).
- Add an end-to-end test at the print buffer boundary: lines of exactly the
  buffer size and one byte over must both print completely (REQ-062, REQ-064).
- Add an end-to-end test that every division and remainder near `Int::MIN` and
  `Int::MAX`, except the two trapping cases, succeeds (REQ-054, REQ-055).
- Add an end-to-end test for decimal formatting at the digit-count boundaries
  and at both `Int` extremes (REQ-061).
- Add an end-to-end test that an assignment in a block which shadows a mutable
  binding changes only the inner binding (REQ-026).
- Add an end-to-end test that integer literals with leading zeros denote their
  decimal value (REQ-007).
- Add a command-line test that a program using unreachable code, loop back
  edges, and branch-local bindings never reaches an internal compiler panic
  (REQ-078).
- A program that nests more than 512 levels deep is rejected with the new
  diagnostic `E0204` instead of driving the compiler past its own recursion
  (REQ-041). Every construct that deepens the tree counts: blocks, expressions,
  prefix operators, and binary folds. The count is the height of the syntax
  tree, so the source depth that reaches the bound depends on where the value
  is written; 510 parentheses around a value in a `let` initializer reach it.
- The nesting bound now measures the height of the syntax tree rather than the
  order in which the parser counts: a tall group or prefix chain that a later
  operator wraps still counts, and a completed left operand no longer counts
  against a later right operand. `E0204` is reported at the opening
  parenthesis that would open the level past the bound.
- A parenthesised group is transparent to the block-tail position: `(print(1))`
  is now a valid tail expression where `print(1)` is, instead of `E1111`
  (REQ-014, REQ-060).
- A source path that contains a line feed, carriage return, or backslash is
  escaped as `\`, `\n`, `\r` in text diagnostics, trap messages, and
  driver errors, so their line formats hold for any path (REQ-090); JSON
  output keeps the raw path.
- A function declaration may have at most 1024 parameters: a longer parameter
  list is rejected with the new diagnostic `E0205` at the name of the first
  parameter past the limit, instead of reaching a Cranelift assertion through
  the code generator (REQ-042).
- `docs/spec`: add `REQ-042` (parameter limit) to `semantics.md`, register
  `E0205` in `diagnostics.md`, trace both in `conformance.md`, and record
  RFC 0002 as accepted.
- The end-to-end tests retry launching a program while the kernel reports it
  busy, so a concurrent test's fork cannot fail an unrelated run.
- Test temporary directories are created exclusively, so a directory left by an
  interrupted run is skipped instead of being reused with stale contents.
- Add an `err_undefined_variable.rf` fixture and its text and JSON goldens.

### Changed
- Consolidate the 43 standalone `compiler/tests/generic_*_aot.rs` integration test targets (and their duplicated build/run helpers) into a single `compiler/tests/generic_aot.rs` target with 20 semantic submodules under `compiler/tests/generic_aot/` and a shared harness, folding in two loop/variant differential cases so all 135 native AOT differential cases are preserved unchanged while eliminating 43 redundant test target compilations and links.

- Move ELF output validation (`check_linked`, ELF64 header/segment/interpreter checks and `read_at`) out of `compiler/src/link.rs` into `compiler/src/link/verify.rs` (`link.rs` drops from 1,229 to ~890 lines) and remove `link.rs` from `file_caps`. `file_caps` is now empty alongside `large_files` and `allowed_long_functions`, so the complexity ratchet relies on the universal hard thresholds (2,000 lines per file, 100 lines per function) and incremental PR delta reporting. No behaviour changes.
- Split `compiler/src/parser/mod.rs` by responsibility (pure code move except widening private items to `pub(in crate::parser)`): top-level signature pre-scan moves to `compiler/src/parser/prescan.rs` and item, function, parameter and type-name parsing moves to `compiler/src/parser/declarations.rs` (`parser/mod.rs` drops from 1,796 to ~880 lines). `parser/mod.rs` is removed from `file_caps`, leaving only `link.rs` in the per-file ratchet map. No diagnostic codes or grammar behaviour changes (still 72 codes).
- Diagnostic structured-repair and applicability types in `diag.rs` now scope their `allow(dead_code)` to non-test builds (`cfg_attr(not(test), allow(dead_code))`), so unused fields or variants introduced in test builds fail CI under `-D warnings`, and `docs/development/navigation.md` records the `HelpJoin` / `append_help` / repair-invalidation contract as the entry point for changing diagnostic help. No runtime behaviour changes.
- Continue splitting the remaining large diagnostic modules by responsibility (pure code move): `sema/check/name_diagnostic.rs` drops from 1,442 to 220 lines (`callable` and `arguments` child modules alongside `value`) and `parser/argument_help.rs` drops from 1,668 to 801 lines (`frames` and `arguments` child modules alongside `comma`). Both entries are removed from `file_caps`. No diagnostic codes or rendered output change (still 72 codes).
- Split the remaining large parser and checker diagnostic modules by responsibility (pure code move): `parser/eof.rs` drops from 1,628 to 110 lines (`completion`, `context`, `group`, `value_tail` child modules) and `sema/check/diagnostic.rs` drops from 1,475 to 80 lines (`unit`, `print`, `branch` child modules). Both entries are removed from `file_caps` and their external call paths are unchanged. No diagnostic codes or rendered output change (still 72 codes).
- Coordinated diagnostic help steps now select `HelpJoin::And` explicitly (`and_step`) rather than embedding an `"and "` prefix via `NeedStep::and_clause()`, and the `E1006` `main` signature builder assembles its clauses with `join_help` instead of appending `", and "` to a mutable `String`. Pure refactor: rendered help, golden cases and repair actions are unchanged (still 72 diagnostic codes).
- The end-of-file completion for a `print` keyword cut off before its `(`
  now records the missing `()` and the owed closers as a
  `RepairAction::Append` through `print_keyword_plain_help()` in
  `parser/argument_help.rs`; `print()` is already a legal statement
  (REQ-060). The append is gated on `append_completes_statement()`, which
  now also requires the program to declare `main` and accepts a
  statement-position completion with no call frame; value positions,
  conditions, operands, enclosing calls and value-returning bodies stay
  prose-only. Rendered help is unchanged.

- The end-of-file completion for `print(` cut off right after its opening
  `(` in a statement position now records the closing `)` and the owed
  closers as a `RepairAction::Append`, through `print_empty_list_help()` in
  `parser/argument_help.rs`: `print()` is already a legal statement
  (REQ-060), so the append is the whole edit. A value position, a condition,
  an enclosing call and a value-returning body keep their own steps and stay
  prose-only; rendered help is unchanged.

- `docs/development/complexity.md`: refreshed the baseline to `6ec6bfa`
  (27 files, 21,958 lines, 681 functions, 3 functions at or over 100 lines,
  all `#[test]` functions in `link.rs`; no production function remains at or
  over the threshold).

- `docs/development/complexity.md`: refreshed the baseline to `9955622`
  (27 files, 21,860 lines, 680 functions, 3 functions at or over 100 lines,
  all `#[test]` functions in `link.rs`; no production function remains at or
  over the threshold).

- `docs/development/complexity.md`: refreshed the baseline to `d3dbe7e`
  (27 files, 21,769 lines, 677 functions, 3 functions at or over 100 lines,
  all `#[test]` functions in `link.rs`; no production function remains at or
  over the threshold).

- A completion's move-to-statement step is now a `StepClause` carrying its
  sentence and a `moves_call` flag, instead of comparing the rendered step
  text with `MOVE_CALL_STEP` in four places (`eof_help_with_outer_repair()`
  and three spots in `eof_trailing_comma_help()`). The flag is read for the
  same decisions the string comparison made, so rendered help is unchanged.

- `docs/development/complexity.md`: refreshed the baseline to `80fc9aa`
  (27 files, 21,611 lines, 670 functions, 3 functions at or over 100 lines,
  all `#[test]` functions in `link.rs`; no production function remains at or
  over the threshold).

- The end-of-file completion for a call cut off right after its opening `(`
  on a callee that declares no parameters now records the closing `)` and
  the owed closers as a `RepairAction::Append`, so the action and the
  sentence come from one computation there too. A call that still owes a
  parameter, or one whose result needs a position step, stays prose-only
  because an append alone would not make it legal; rendered help is
  unchanged.

- `eof_help_with_outer_repair()` in `parser/argument_help.rs` no longer
  inlines the innermost call's position-step selection or the two
  `format!` sentence builds: the step selection moved into
  `enclosing_local_step()` and the sentence and accounted-paren count are
  chosen first, so the append action is added in one place (pure move,
  rendered help unchanged).

- `parser/eof.rs` no longer repeats the "lowercase the sentence's first letter
  and put a replacement prefix before it" block three times: a shared
  `prefixed_sentence()` helper is used by `eof_grouped_value_help()`,
  `eof_grouped_nested_help()` and `group_replacement_help()` (pure move,
  rendered help unchanged).

- This file's `[Unreleased]` section now has one `Added`, one `Fixed`
  and one `Changed` heading: the `measure_complexity.py` baseline entry and
  the `memcpy` declaration-order fix were folded into the first `Added` and
  `Fixed` sections instead of appearing under duplicate headings (no entry
  added or removed).

- `docs/development/complexity.md`: refreshed the baseline to `a645a1d`
  (27 files, 21,549 lines, 665 functions, 3 functions at or over 100 lines,
  all `#[test]` functions in `link.rs`; no production function remains at or
  over the threshold).

- `check_linked()` in `link.rs` delegates opening to `open_linked_output()`, the
  ELF header to `check_elf_header()` behind an `ElfLayout` struct, each
  program header to `check_program_header()`, `check_loadable_segment()` and
  `check_interpreter_segment()` behind a `SegmentSeen` struct (pure move,
  behavior unchanged).

- `emit_function()` in `codegen.rs` delegates its reference declarations
  to `declare_function_refs()` behind a `FunctionRefs` struct, leaving the
  entry the function setup, the slot seeding and the body emission (pure
  move, emitted object bytes unchanged).

- `emit_write_all()` in `codegen.rs` delegates its loop IR to
  `emit_write_all_ir()` and its `poll` wait to `emit_write_all_poll()`
  behind a `WriteAllBlocks` struct, keeping the block creation order (pure
  move, emitted object bytes unchanged).

- `link()` in `link.rs` delegates its stages to `write_object_file()`,
  `run_linker()`, `verify_partial_output()`, `set_output_executable()` and
  `commit_output()`, leaving the entry the scratch directory and the stage
  order (pure move, behavior unchanged).

- `generate()` in `codegen.rs` delegates its module setup to
  `declare_functions()`, `declare_imports()`, `define_literals()`,
  `define_messages()`, `declare_write_all()` and `define_main_wrapper()`,
  leaving the entry the ISA setup and the emission loop (pure move, behavior
  unchanged).

- `build()` in `driver.rs` delegates `--help` output to `build_help()` and
  the option forms (`-o VALUE`, `-oVALUE`, `--error-format=...` and bare
  `--error-format`) to `build_option()`, leaving the entry the argument scan
  loop and the final `compile()` call (pure move, behavior unchanged).

- `eof_completion()` in `parser/eof.rs` delegates the owed-closer and
  tail-brace computation to `completion_owed()`, leaving the entry the named
  closer, the trust check, the clause join and the append action (pure move,
  behavior unchanged).

- `primary()` in `parser/expressions.rs` delegates its `Print`, `Ident`
  and `LParen` arms to `primary_print()`, `primary_ident()` and
  `primary_group()`, leaving the entry the literals and the unknown-token
  error (pure move, behavior unchanged).

- `scan_function_signatures()` in `parser/mod.rs` delegates one
  declaration to `scan_signature()`, its parameter list to
  `scan_parameters()`, its return type to `scan_return_type()` and its body
  skip to `skip_block_body()`, leaving the entry the top-level scan loop
  (pure move, behavior unchanged).

- `eof_group_end_help_for_position()` in `parser/eof.rs` delegates its
  condition, `return`, replacement and inner-literal branches to
  `eof_group_end_in_condition()`, `eof_group_end_in_return()`,
  `eof_group_end_replacement()` and `group_replacement_help()`, leaving the
  entry the position dispatch (pure move, behavior unchanged).

- `eof_grouped_value_tail()` in `parser/eof.rs` delegates its
  enclosing-result branch to `eof_grouped_overall_tail()` and its inner-type
  branch to `eof_grouped_inner_tail()`, leaving the entry the main-signature
  check and the enclosing-result lookup (pure move, behavior unchanged).

- `bad_main_signature()` in `sema/check/main_signature.rs` delegates its
  help clauses to `main_binding_help()`, `main_return_help()` and
  `main_call_help()`, leaving the entry the shape collection and the
  `Diagnostic` construction (pure move, behavior and diagnostics unchanged).

- `visit_main_uses()` in `sema/check/main_signature.rs` delegates its
  recursion to a `MainUseWalk` (`visit()`, `call_uses()`, `print_uses()`,
  `unary_uses()`, `binary_uses()`), leaving the free function a constructor
  and call (pure move, behavior and diagnostics unchanged).

- `Walk::statement()` in `sema/check/binding_use.rs` delegates its `Let`
  and `Assign` arms to `let_statement()` and `assign_statement()`, leaving
  the entry a dispatch over the statement kinds (pure move, behavior and
  diagnostics unchanged).

- `infer()` in `sema/check/checker.rs` delegates its `Var`, `Print`,
  `Unary` and `Paren` arms to `infer_variable()`, `infer_print()`,
  `infer_unary()` and `infer_parenthesised()`, leaving the entry a dispatch
  over the expression kinds (pure move, behavior and diagnostics unchanged).

- `statement()` in `sema/check/checker.rs` delegates `Let`, `Assign`, `If`,
  `While` and `Return` to `let_statement()`, `assign_statement()`,
  `if_statement()`, `while_statement()` and `return_statement()`, leaving the
  entry a dispatch over the statement kinds (pure move, behavior and
  diagnostics unchanged).

- `expected_let_init()` in `sema/check/checker.rs` delegates its
  binding-use mismatch branch to `let_init_use_mismatch()` (which walks the
  binding uses) and `let_init_value_use()` / `let_init_mismatch_help()`
  (which choose the help from reads and writes), leaving the entry a short
  dispatch (pure move, behavior and diagnostics unchanged).

- `arguments()` in `parser/arguments.rs` delegates one argument's slot
  constraint and frame marking to `parse_argument()` and its separator
  handling (`,`, `)`, bad token, end of file) to `argument_separator()`, so
  the entry only manages the call frame around the loop (pure move, behavior
  and diagnostics unchanged).

- `print_value_required_in()` in `sema/check/diagnostic.rs` delegates its
  typed value positions (`ExpectedInit`, `Tail`, `Expected`, `Return`) to
  `print_typed_value_required()`, staying below 100 lines with the
  non-typed positions and the `parenthesised` wording inline (pure move,
  behavior and diagnostics unchanged).

- `print_where_value_operand_cut()` and `unit_where_value_operand_cut()`
  in `sema/check/diagnostic.rs` delegate their operand-cut help to
  `print_operand_cut_help()` and `unit_operand_cut_help()` behind
  `PrintOperandCut` / `UnitOperandCut` structs, so the entry functions only
  destructure the cut context and build the `Diagnostic` (pure move, behavior
  and diagnostics unchanged).

- `string_outside_print()` in `sema/check/diagnostic.rs` delegates its
  per-position help to `string_outside_print_help()` and its operand-cut
  arm to `string_outside_print_operand_cut()`, so the entry function only
  handles the unit-return wording and builds the `Diagnostic` (pure move,
  behavior and diagnostics unchanged).

- `docs/development/complexity.md`: refreshed the baseline table to
  `c98b7ec` (27 files, 20,919 lines, 600 functions, 25 at or over 100 lines,
  down from 41 at `f036f11`); the diagnostic modules now have no function at
  or over 100 lines.

- `statement_alternative()` and `value_alternative()` in
  `sema/check/operator_diagnostic.rs` take whether the moved-call clause is
  plural and render `call the function as a separate statement first` /
  `call the functions as separate statements first` through `moved_call()`,
  using the `Alternative` variant from `OperandHelp`; the last `.replace()`
  on a rendered help sentence is gone (rendered help unchanged).

- `unknown_callee()` in `sema/check/name_diagnostic.rs` delegates its
  `Return`, `Tail`, `Expected`, `Condition`, `Operand`, `OperandSame`,
  `OperandCut` and unit-position arms to `unknown_callee_return()`,
  `unknown_callee_tail()`, `unknown_callee_expected()`,
  `unknown_callee_condition()`, `unknown_callee_operand()`,
  `unknown_callee_operand_same()`, `unknown_callee_operand_cut()` and
  `unknown_callee_unit_position()` (pure move, behavior and diagnostics
  unchanged).

- `operand_diagnostic` builders in `sema/check/operator_diagnostic.rs`
  carry the statement-alternative clause as an `Alternative` enum on
  `OperandHelp` (the sentence body ends at the comma or semicolon), so
  `rewrite_statement_alternative()` renders the clause or the position's
  replacement from the enum instead of `.replace()`-ing the clause text out
  of the sentence (rendered help unchanged).

- `variable_called_as_function()` in `sema/check/name_diagnostic.rs`
  delegates its `Condition`, `Return`, `Expected`, `Operand`,
  `OperandSame` and `Tail` arms to `variable_called_condition()`,
  `variable_called_return()`, `variable_called_expected()`,
  `variable_called_operand()`, `variable_called_operand_same()` and
  `variable_called_tail()` (pure move, behavior and diagnostics unchanged).

- `binary_operand_help()` and `result_operand_help()` in
  `sema/check/operator_diagnostic.rs` return an `OperandHelp` struct whose
  `ends_instead` flag records whether the sentence ends with `instead`, so
  `bad_binary_operands()` no longer strips `" instead"` off the rendered
  sentence before appending the outer step; `rewrite_statement_alternative()`
  and `RewrittenHelp::into_sentence()` carry the flag through the rewrite
  (rendered help unchanged).

- `unit_call_value_step()` in `parser/argument_help.rs` returns a
  `UnitCallStep` struct (closing clause, remainder, replacement flag) and
  `unit_call_step()` / `unit_call_return_step()` share the return-value
  fallback, so `eof_unit_argument_list_help()` no longer calls `replacen()`
  on the rendered step and `overfull_argument_list_help()` no longer splits
  the text to recover the remainder (rendered help unchanged).

- `wrong_argument_operand_cut()` in `sema/check/name_diagnostic.rs`
  delegates to `wrong_argument_wanted_help()`,
  `wrong_argument_unit_peer_help()`, `wrong_argument_typed_peer_help()` and
  `wrong_argument_no_peer_help()` behind a `WrongArgCut` struct (pure move,
  behavior and diagnostics unchanged).

- `function_value_operand_cut()` in `sema/check/name_diagnostic.rs`
  delegates to `function_value_wanted_match()`, `function_value_unit_cut()`,
  `function_value_wanted_other()` and `function_value_same_operand_cut()`, so
  the entry function only destructures the cut context and dispatches (pure
  move, behavior and diagnostics unchanged).

- `function_used_as_value()` in `sema/check/name_diagnostic.rs` delegates
  its `Condition`, `Return`, `Operand`, `Value` and `Init` arms to
  `function_value_condition()`, `function_value_return()`,
  `function_value_operand()`, `function_value_value()` and
  `function_value_init()` (pure move, behavior and diagnostics unchanged).

- `enclosing_operand_cut_step()` in `sema/check/operand_context.rs`
  delegates to `cut_wanted_step()`, `cut_same_type_step()`,
  `cut_sibling_step()` and `cut_repaired()` behind a `CutInfo` struct, so
  the entry function is a short dispatch (pure move, behavior and
  diagnostics unchanged).

- `bad_unary_operand()` in `sema/check/operator_diagnostic.rs` delegates
  its help sentence to `unary_operand_help()`, with the enclosing cut step in
  `unary_cut_step()` and its cut branch in `unary_cut_help()`; behavior and
  diagnostics are unchanged.

- A diagnostic's help sentence gains structured append helpers in
  `diag.rs` (`append_help()`, `append_then_help()` and in-place
  `push_help()`), so the checker no longer trims the period off the sentence
  and re-formats it by hand when it adds the enclosing position's edit; the
  rendered help is unchanged.

- `undefined_variable()` in `sema/check/name_diagnostic.rs` delegates its
  `Context::OperandCut` branch to `undefined_variable_operand_cut()`, so the
  entry function no longer mixes the declaration sentence with the operand
  step and unit-sibling replacement (pure move, behavior and diagnostics
  unchanged).

- `binary_operand_result_help()` in `sema/check/operator_diagnostic.rs`
  delegates its conflicting-enclosing-operand branch to
  `operand_cut_result_help()` and its result-type branches to
  `result_operand_help()`, with `operand_fix_phrase()` shared by the two
  operand-fix sentences (pure move, behavior and diagnostics unchanged).

- `eof_trailing_comma_help()` in `parser/argument_help.rs` delegates its
  suffix and move facts to `trailing_comma_suffix()` and its chain steps to
  `trailing_comma_chain()`; `eof_help_with_outer()` and the trailing-comma
  chain share `innermost_call_step()` for the innermost call's position step
  (behavior and diagnostics unchanged).

- `enclosing_argument_tail()` and `enclosing_group_tail()` in
  `parser/argument_help.rs` no longer duplicate the enclosing-call walk:
  both call `enclosing_chain_tail()`, which uses `frame_closers()` for the
  per-frame group closers and remaining parameters and `frame_step()` for
  the position step (behavior and diagnostics unchanged).

- `eof_value_tail_help()` in `parser/eof.rs` delegates to four helpers by
  position: `value_tail_nested_help()` (nested block), `value_tail_main_help()`
  (`main`), `value_tail_return_help()` (function with a return type) and
  `value_tail_unit_help()` (unit function); behavior and diagnostics are
  unchanged (pure move).

- `join_step()` in `sema/check.rs` no longer reads `, then` out of the
  sentence text: a new `continue_step(base, step)` joins a clause and its
  `, then` step from structure, and the operator builders pass bases without
  a dangling connective (`continue_step` drops the connective only when the
  step is empty). Diagnostics are unchanged.

- `rewrite_statement_alternative()` in `sema/check/operator_diagnostic.rs`
  builds its replacement text in `statement_alternative()` and, for the
  unconstrained `Context::Value` case, `value_alternative()`; the entry
  function only applies the rewrite to the help sentence (pure move,
  behavior and diagnostics unchanged).

- `walk_main_uses()` in `sema/check/main_signature.rs` moved into a
  `MainWalk` walker with `run()`, `statement()`, `nested()`, `inferred_let_type()`
  and `tail()` methods, so the entry function is a short setup and call and
  the statement dispatch no longer mixes with the binding-use inference
  (pure move, behavior and diagnostics unchanged).

- `outer_need_step()` in `sema/check.rs` returns a `NeedStep` whose clause no
  longer carries the sentence's `and ` connective: callers ask for
  `clause()` or `and_clause()` from structure instead of stripping the
  prefix off the rendered text with `strip_prefix("and ")` /
  `trim_start_matches("and ")` (behavior and diagnostics unchanged).

- `eof_completion()` in `parser/eof.rs` no longer builds the trailing
  closers and the append action inline: `eof_closing_parts()` renders the
  clauses and feeds the same closers to an `AppendRepair` accumulator, so the
  entry point keeps the completion dispatch small (behavior and diagnostics
  unchanged).

- `parameter_list()` and `let_statement()` no longer build their end-of-file
  `E0201` diagnostics inline: the parameter-limit, `main`-parameter and
  missing-`=` cases ask `parameter_limit_at_eof()`, `main_parameter_at_eof()`,
  `let_equals_eof()` and `let_equals_expected_at()` in `parser/eof.rs`
  (pure move, behavior and diagnostics unchanged).

- The semantic checker gathers the facts it reads about a function body in
  one walk: `BodySummary` in `sema/check/flow.rs` records normal
  completion, whether a tail exists, the number of value returns, whether a
  bare `return;` exists and whether the body consumes a call to itself.
  `Checker` caches the summary in a `OnceCell`, so a diagnostic that needs
  several facts (the tail or return type mismatch, the bare-return help and
  the `main` signature help) walks the body once instead of up to four
  times. Behavior and diagnostics are unchanged.

- Structured repair actions (design 0003) have a first internal slice: a
  `Diagnostic` can carry a crate-internal `RepairAction::Append`, and the
  parser's generic end-of-file completion records the closing delimiters it
  asks for as one append action from the same owed-closer and tail
  computation that renders the sentence. Actions stay out of the text and
  JSON renderings and no public API changes; a parser test applies the
  recorded action to the rejected source and checks the result. A `main`
  header cut off before its parameter list (`fn main`, `fn main(`) now
  records the append that completes the declaration, so it is repaired by
  applying the action alone.

- `bare_return_in_value_function()` in `sema/check/diagnostic.rs` runs the
  block flow pass once and reuses its result for the tail, recursion and
  completion checks instead of calling `block_completes()` up to three
  times on the same body. Behavior and diagnostics are unchanged.

- `block_inner()` and `return_type_name()` in `parser/statements.rs` no
  longer build their end-of-file `E0201` diagnostics inline: a value tail
  cut off at end of file asks `value_tail_eof()` and a return type cut off
  after `->` asks `return_type_eof()` in `parser/eof.rs`. Behavior and
  diagnostics are unchanged.

- `expression_at()` in `parser/expressions.rs` and `arguments()` in
  `parser/arguments.rs` no longer build their end-of-file `E0201`
  diagnostics inline: `print` cut off before `(`, a parenthesised group
  cut off before `)`, a call cut off right after `(`, a trailing comma at
  end of file and an argument list cut off after an argument ask
  `print_keyword_eof()`, `group_close_eof()`, `empty_argument_list_eof()`,
  `trailing_comma_eof()` and `argument_list_eof()` in `parser/eof.rs`.
  Behavior and diagnostics are unchanged.

- `parameter_list()` in `parser/mod.rs` no longer builds its end-of-file
  `E0201` diagnostics inline: an empty parameter list cut off at
  end of file and a missing parameter name or `:` ask
  `empty_parameter_list_eof()`, `parameter_name_eof()` and
  `parameter_colon_eof()` in `parser/eof.rs`. Behavior and diagnostics
  are unchanged.

- `function()` in `parser/mod.rs` no longer builds its end-of-file
  `E0201` diagnostics inline: the missing function name, missing `(`,
  `main` return type and `main` body cases ask `function_name_eof()`,
  `function_signature_open_eof()`, `main_return_type_eof()` and
  `main_body_open_eof()` in `parser/eof.rs`. Behavior and diagnostics are
  unchanged.

- `return_statement()` in `parser/statements.rs` no longer builds its
  end-of-file `E0201` diagnostics inline: a bare `return` cut off at end
  of file asks `return_keyword_eof()` and a value still owing `;` asks
  `return_semicolon_eof()` in `parser/eof.rs`. Behavior and diagnostics
  are unchanged.

- `let_statement()` in `parser/statements.rs` no longer builds its
  end-of-file `E0201` diagnostics inline: the missing name, type and
  initializer cases ask `let_name_eof()`, `let_type_eof()` and
  `let_initializer_eof()` in `parser/eof.rs`. Behavior and diagnostics are
  unchanged.

- `block()` and `block_inner()` in `parser/statements.rs` no longer build
  their end-of-file `E0201` diagnostics inline: the token branch asks
  `block_start_eof()` / `block_close_eof()` in `parser/eof.rs`, which own
  the message, reason and completion wording for a `{` and a `}` cut off
  at end of file. Behavior and diagnostics are unchanged.

- The syntactic scans now share one `VisibleScope` type in
  `sema/check/scope.rs` (innermost binding decides, an unknown type hides
  the outer name, `truncate` restores it) instead of each carrying its own
  `Vec<(String, Option<HType>)>` or `Vec<String>`: the `main` shape walk
  (`syntactic_type`, `assignment_target_type`, `visit_main_uses`,
  `walk_main_uses`), the binding-use walk (`name_use_in`) and the parameter
  shadow scan (`collect_param_uses`) all use it. Behavior and diagnostics
  are unchanged.

- `wrong_argument_count()` in `sema/check/name_diagnostic.rs` delegates
  its position wording to `wrong_argument_count_control_help()` (return,
  tail, condition) and `wrong_argument_count_value_help()` (expected,
  operand, value positions), leaving `wrong_argument_count_help()` as the
  ordered lookup and the entry point to handle the equality-operand arms
  and the diagnostic assembly; behavior and diagnostics are unchanged.

- `print_where_value_in()` in `sema/check/diagnostic.rs` delegates its
  value-requiring positions to `print_value_required_in()` and its
  operator-operand positions to `print_operand_required_in()`, leaving the
  entry point to name the statement step and handle the operand cut and the
  fallback; behavior and diagnostics are unchanged.

- `eof_argument_list_help()` in `parser/argument_help.rs` delegates its
  three declared-callee arms to `unit_callee_argument_list_help()`,
  `overfull_argument_list_help()` and `declared_argument_list_help()`, so
  the dispatcher reads each arity position as one call; behavior and
  diagnostics are unchanged.

- `binary_operand_help()` in `sema/check/operator_diagnostic.rs` delegates
  each operator category to its own helper (`arithmetic_operand_help()`,
  `ordering_operand_help()`, `logical_operand_help()`,
  `equality_operand_help()`), so the dispatcher reads as one arm per
  operator family; behavior and diagnostics are unchanged.

- The parser's expected-token messages now pass an `Expected` value (the
  phrase plus the `NamedCloser` the message names and whether it offers
  two alternatives) into `expect()`, `unexpected()`, `eof_help()` and the
  other completion helpers, so `eof_help_for_accounted()` reads those facts
  directly instead of searching `what` for `" or "` and the closer's text.
  No message or completion changes.

- `eof_help_for_accounted()` in `parser/eof.rs` tags each help part with
  whether it is the "close the remaining ..." clause and joins the parts by
  that flag instead of testing `starts_with("close the remaining")`;
  output and diagnostics are unchanged.

- `rewrite_statement_alternative()` in `sema/check/operator_diagnostic.rs`
  no longer decides whether its rewrite matched by comparing the rewritten
  text with the original; `binary_operand_help()` and the result-mismatch
  help return whether the help carries the statement alternative as a third
  flag, and the rewriter uses it. Output and diagnostics are unchanged.

- The end-of-file outer-argument completion in `parser/argument_help.rs`
  now receives whether an inner step already names replacing the enclosing
  expression as a returned flag (`TrailingCommaMoves::names_replacement`
  and the fourth field of `enclosing_argument_tail()`), so it no longer
  scans its suffix or tail text for an English phrase; output and
  diagnostics are unchanged.

- The grouped value-tail and nested-tail end-of-file helpers in
  `parser/eof.rs` report whether their help already names the inner
  replacement as a returned flag instead of the caller scanning the
  sentence for two phrases, so these two completions no longer branch on
  help wording; output and diagnostics are unchanged.

- `function_used_as_value()`'s `Context::Tail` arm moved into
  `function_value_tail()` in `sema/check/name_diagnostic.rs`, so the
  tail-context help for a function name lives in one named helper;
  behavior and diagnostics are unchanged.

- `eof_trailing_comma_help()`'s nested-print/unit-call move steps moved
  into `eof_trailing_comma_moves()` (returning a `TrailingCommaMoves` flag
  struct) in `parser/argument_help.rs`, so the completion reads as named
  steps; behavior and diagnostics are unchanged.

- `Checker::infer()`'s `ExprKind::Binary` arm moved into
  `Checker::check_binary()` in `sema/check/checker.rs`, so expression
  inference keeps one arm per syntax kind and binary operand checking lives
  in a named method; behavior and diagnostics are unchanged.

- `wrong_argument_count()`'s three `Context::OperandSame` arms moved
  into `wrong_argument_operand_same()` in `sema/check/name_diagnostic.rs`,
  so the equality-operand help for a wrong argument count lives in one
  named helper; behavior and diagnostics are unchanged.

- `function_used_as_value()`'s `Context::Expected` arm moved into
  `function_value_expected()` in `sema/check/name_diagnostic.rs`, so the
  expected-type help for a function name lives in one named helper;
  behavior and diagnostics are unchanged.

- `enclosing_operand_step()`'s `Context::OperandCut` arm moved into
  `enclosing_operand_cut_step()` in `sema/check/operand_context.rs`, so the
  enclosing operand-cut help lives in one named helper; behavior and
  diagnostics are unchanged.

- `bad_binary_operands()`'s result-mismatch block moved into
  `binary_operand_result_help()` in `sema/check/operator_diagnostic.rs`,
  while the operand-fix help stays in `binary_operand_help()`; behavior and
  diagnostics are unchanged.

- `variable_called_as_function()`'s `Context::OperandCut` arm moved into
  `variable_called_operand_cut()` in `sema/check/name_diagnostic.rs`, so the
  called-variable help for an operator operand lives in one named helper;
  behavior and diagnostics are unchanged.

- `eof_trailing_comma_help()`'s argument-fix steps moved into
  `eof_trailing_comma_argument_steps()` in `parser/argument_help.rs`, so the
  trailing-comma completion reads as one sequence of named steps; behavior
  and diagnostics are unchanged.

- `Checker::infer()`'s `ExprKind::Call` arm moved into
  `Checker::check_call()` in `sema/check/checker.rs`, so expression
  inference keeps one arm per syntax kind and call checking (callee
  lookup, argument count, argument types and enclosing step) lives in a
  named method; behavior and diagnostics are unchanged.

- `function_used_as_value()`'s `Context::OperandSame` arm moved into
  `function_value_operand_same()` in `sema/check/name_diagnostic.rs`, so the
  comparison-operand help for a function name lives in one named helper;
  behavior and diagnostics are unchanged.

- `syntactic_type()` and `assignment_target_type()` in
  `sema/check/main_signature.rs` now share one `visible_local_type()` scan
  over the visible scope list, so the syntactic type view and the
  assignment-target lookup resolve a variable the same way.

- `eof_argument_list_help()`'s unit-callee arm moved into
  `eof_unit_argument_list_help()` in `parser/argument_help.rs`, so the
  match lists the callee shapes and the unit-callee help lives in one named
  helper; behavior and diagnostics are unchanged.

- `name_use_in()` in `sema/check/binding_use.rs` shrank from 401 lines to
  a 27-line entry point: its nested `Walk`, `Position`, `position_for()` and
  `find_declaring()` items moved to module level (pure move, behavior
  unchanged).

- The workspace was cleaned up for the new `-D warnings` Clippy gate: collapsed
  nested `if`s, removed redundant `format!` and `return`s, simplified
  iterator checks, grouped two over-long parameter lists (`bad_binary_operands`
  into `BinaryOperands`, `name_use_in` into `UseLookup`, `emit_function` into
  `ModuleContext`), and removed one duplicate unreachable branch. Behavior and
  diagnostics are unchanged. `main_param_type`/`visit_main_uses` and
  `walk_main_uses` remain module-level helpers.

- The compiler CI job installs the Clippy component on the pinned toolchain and
  runs `cargo clippy --locked --workspace --all-targets -- -D warnings`
  after the test build, so lint regressions fail the PR check.

- `main_call_shape()`'s nested shape walk moved to module-level
  `visit_main_uses()`, `walk_main_uses()` and `main_param_type()` in
  `sema/check/main_signature.rs`, so the shape entry point stays short and
  the traversal helpers are separately readable; behavior is unchanged.

- `unit_where_value_in()`'s `Context::OperandCut` arm moved into
  `unit_where_value_operand_cut()` in `sema/check/diagnostic.rs`, so the
  unit-value help for an operator operand lives in one named helper;
  behavior and diagnostics are unchanged.

- `wrong_argument_count()`'s `Context::OperandCut` arm moved into
  `wrong_argument_operand_cut()` in `sema/check/name_diagnostic.rs`, so the
  argument-count help for an operator operand lives in one named helper;
  behavior and diagnostics are unchanged.

- `function_used_as_value()`'s `Context::OperandCut` arm moved into
  `function_value_operand_cut()` in `sema/check/name_diagnostic.rs`, so the
  unit or value function-name help for an operator operand lives in one
  named helper; behavior and diagnostics are unchanged.

- `bad_binary_operands()`'s operand-fixing help match moved into
  `binary_operand_help()` in `sema/check/operator_diagnostic.rs`, so the
  diagnostic builder keeps the position logic and the per-operator help
  lives in one helper; behavior and diagnostics are unchanged.

- `print_where_value_in()`'s operator-operand arm (`Context::OperandCut`)
  moved into `print_where_value_operand_cut()` in
  `sema/check/diagnostic.rs`, so the match stays a list of position
  branches and the operand-cut help lives in one named helper; behavior and
  diagnostics are unchanged.

- The trailing-comma end-of-file completion moved out of `arguments()`
  into `argument_help::eof_trailing_comma_help`, so `arguments.rs` keeps
  only argument-list parsing and `argument_help.rs` keeps the completion
  text; behavior and diagnostics are unchanged.

- Later help steps no longer decide from the wording of an earlier help
  sentence: `Diagnostic` carries internal `unit_function` and
  `sibling_operand` facts set by the branch that writes the help, so
  renaming a help phrase cannot change diagnostic composition. The rendered
  text and JSON forms are unchanged; one sema test covers the facts.

- Rust development and test builds default to no debug information.
  Cranelift and the Rust `codegen` module are built only for Linux x86-64.
  CI disables incremental compilation and reuses bounded dependency
  archives from successful compiler jobs on `main`.

- `docs/spec/conformance.md`: record the `E1108` unreachability gap and name
  the `REQ-084` end-to-end test.
- `docs/spec/conformance.md`: name the new `REQ-088` determinism test and
  narrow that gap to the linker's share of the final bytes.
- `docs/spec/conformance.md`: trace `REQ-083` to the new end-to-end test and
  state which unsupported-host branches CI does not execute.
- `docs/spec`: add `REQ-041` (nesting bound) to `grammar.md`, register
  `E0204` in `diagnostics.md`, trace both in `conformance.md`, and record
  RFC 0001 as accepted. Correct `grammar.md` `REQ-011`, which cited a
  `semantics.md` requirement that does not exist.
- `docs/spec`: correct four contradictions in the normative text: `REQ-010`
  named `E0201` for a nested function where the registry and the checker use
  `E0203`; `REQ-031` described a type mismatch on `return expr;` as `E1107`
  although the text and the checker use `E1101`; `REQ-036` said an
  `if`/`else` whose branches both return completes normally; and `REQ-053`
  called subtraction commutative.
- `docs/spec/conformance.md`: name the tests that really assert the
  unsupported-host error (`req_086_exit_statuses`, not
  `req_087_artifacts_and_permissions`), trace the new linker partial-failure
  test and drop the linker-failure gap row it replaces, and require the
  test-name check to match a whole test name with a `#[test]` attribute.
- `docs/spec/conformance.md`: qualify the REQ-083 gap row's test names so the
  traceability check sees them.
- Add a command-line test for a linker that starts, writes a partial output,
  writes a multi-line message, and exits non-zero: the message is one
  `error:` line, the old output is untouched, and no temporary file is left.
- `docs/spec`: restate REQ-064 as the bytes-and-order contract: a line may be
  written in several write operations (a line over the 1 KiB print buffer is),
  a write that cannot make progress ends the attempt, and the program
  continues (RFC 0004).
- Add an end-to-end test that a write to a full device does not trap or
  report a diagnostic, and extend the print-buffer boundary to 1,024/1,025
  bytes (REQ-064).
- The E1101 help for a value at the end of `main` no longer advises changing
  the expected type (which is impossible: `main` cannot declare a return
  type and the change gives E1006). It now says to remove the value or print
  it.
- The parameter-count limit is checked over every declaration before any body
  is checked, so a call from an earlier body no longer hides the E0205
  diagnostic.
- Add an end-to-end test that forces the write retry loop with a preloaded
  write shim returning EINTR once and one byte per call, closing the last
  REQ-064 conformance gap.
- Add an end-to-end test that a zero-byte write ends only that attempt and a
  later print still writes.
- The write-shim tests log their injections and assert the log, use a
  relative LD_PRELOAD path, and use an empty print() for the zero-progress
  case.
- README.md: the diagnostic corpus is 119 cases, not 117; docs/spec/io.md:
  its requirement range is REQ-060 to REQ-066, not REQ-069.
- Test robustness: the short-write shim caps every multi-byte write (log
  shows at least two short writes), the shim tests run ./prog from the
  working directory, and the cc stand-in is in ./bin with a relative PATH.
- Escape the output and object paths inside a `cc` failure detail before the
  detail is collapsed to one driver-error line (REQ-090), with a CLI test for
  a directory name containing a line feed.
- Add an end-to-end test that a write returning EAGAIN is retried after poll
  reports the descriptor writable (REQ-064).
- Add an end-to-end test that a short write in the middle of a chunked
  (over-buffer) print still produces the complete line (REQ-064).
- Ignore SIGPIPE at the generated program's entry, so a write to a pipe whose
  reader has closed returns EPIPE and the program continues instead of being
  killed by the signal (REQ-064). Add a Linux end-to-end test for it.
- Set the scratch directory's 0700 mode and the output's owner execute bit
  explicitly after creation, so a restrictive umask cannot break the build
  (REQ-087). Add a CLI test with umask 0100.
- The output's owner execute bit is set on the partial file before the
  rename (a failure then leaves the old output untouched), the scratch
  directory keeps an inherited setgid bit, and a failed chmod removes the
  directory again.
- Skip the scratch-directory chmod when the mode is already correct (a
  chmod clears an inherited setgid bit for a caller outside the group),
  propagate metadata errors, and check the setgid precondition in the test.
- Never allocate the requested output name as the scratch directory name, so
  a build targeting `.reef-<pid>-<n>` succeeds; add unit and CLI tests
  (REQ-081, REQ-087).
- The internal-invariants CLI test now requires each valid program to build
  and run on the supported host instead of accepting status 1 (an internal
  error would have passed it); REQ-078's panic-to-internal-error wrapper is
  unit-tested through guard_pipeline.
- `docs/spec/semantics.md`: REQ-025 limits E1007 to the case where no
  function of that name is declared, matching REQ-024's namespace rule and
  the implementation; trace `req_024_function_call_wins_over_variable` to
  REQ-024.
- `docs/spec/semantics.md`: REQ-033's final sentence no longer claims every
  value position reports a unit call as E1105; conditions report E1102,
  operator operands E1104, and the remaining value positions E1105.
- `docs/spec/grammar.md`: the EBNF primary now spells out the `print` call
  form (print is a keyword), REQ-012 notes the semicolon omission the EBNF
  does not write, and REQ-019 says `print` may be a unit-tail expression;
  io.md replaces the unreachable parenthesised-block example.
- `docs/spec/diagnostics.md`, `cli.md`: REQ-070 limits the single diagnostic
  to source errors; driver errors are described separately. Fix the sequence
  in which usage errors, same-file refusal, source checks, the host check,
  and code generation run.
- Add an end-to-end test that declares and calls a 1024-parameter function,
  checking the first, sixth, seventh, and last arguments cross the System V
  register/stack boundary (REQ-042).
- `docs/spec/cli.md`: REQ-088 names the input path and target instruction set
  as inputs of the deterministic build, and the conformance gap row states
  the single-CPU/single-path scope of the object comparison.
- Set the temporary object file's mode to 0600 on the open handle before the
  linker runs, so a umask such as 0400 cannot strip the owner read bit; the
  umask CLI test covers 0100 and 0400.
- A source file whose bytes are not valid UTF-8 (a lone `0xFF` byte or a
  truncated sequence) is fixed as an unreadable-input driver error (status 1,
  one `error:` line for both text and JSON, existing output untouched) and
  never decoded with replacement characters; `REQ-001` and `REQ-077` state
  this and `tests/cli.rs::invalid_utf8_source_is_a_driver_error` checks it.
- recheck7 B1-B4: REQ-041 now separates the tree-height formula (a leaf adds
  no level; 510 parentheses in a `let` are accepted, 511 rejected) from the
  E0204 attribution token (block `{`, group `(`, prefix/binary operator, or
  the first token of an over-deep call or argument); REQ-025 and the E1001
  registry row state that a declared function name is E1008 for reads and
  assignment targets; REQ-018 names the direct `print` string argument as
  the one untyped expression and the E0202 row says an unwrapped call;
  REQ-051 distinguishes discarding high bits from the checked truncating
  division of REQ-054/055.
- recheck7 A6-A8: the parser tracks how many open levels are blocks, so an
  expression that would be the 513th level after 512 blocks gets the
  reduce-nested-blocks help instead of advice to simplify a literal; E0105
  for an out-of-range number followed by an identifier suffix now names an
  in-range number first (removing the suffix would still be E0104); an
  operator with two unit operands says to replace both, and the E1008
  equality-operand help is one sentence again. Add CLI, lexer, and sema
  help tests for these cases.
- recheck7 A4/A5: an argument error inside a call that is itself the tail
  of a non-unit function no longer borrows the outer tail's help (the
  argument's own E1105/E1111 position help is used, and the suggested fix
  keeps the call intact); a type annotation on a parenthesised unit `let`
  initializer now keeps the remove-parentheses help on both the annotated
  and unannotated paths. Extend diagnostic_help_suggestions_check.
- recheck7 A3: a linker failure detail that quotes only the scratch
  directory (not the full file path) now has that directory escaped too:
  the scratch directory is added to the known-path list, longest paths are
  replaced first, and the user's short output name is never replaced. Add a
  CLI case whose scratch directory contains LF, CR, and a backslash.
- recheck7 A2: the reef executable now ignores SIGXFSZ (25) at entry (the
  only `unsafe` in the package; the library keeps `#![forbid(unsafe_code)]`),
  so a write to a regular file past RLIMIT_FSIZE returns EFBIG and takes the
  normal error path instead of terminating the process: `--help` exits 1
  with a driver error, a usage error keeps status 2 when stderr is limited,
  and a failed object write reports a driver error, keeps the old output
  and cleans its scratch directory. Add a Linux CLI test under `ulimit -f 0`.
- recheck7 A1: the partial output's inode is now compared with the previous
  output's before check_linked can add the owner read bit, and a partial
  output with more than one hard link is refused before any chmod, so a cc
  wrapper that hard-links an unreadable 0200 old output or another file
  can no longer alter its mode. Add CLI tests for the 0200 alias and a
  multi-link partial output.
- recheck6 C1-C3, D1-D5: REQ-033 says E1105 is at the start of the expression
  as written including outer parentheses (E1111 still at `print`), REQ-020/021
  note the direct string `print` argument as the one untyped expression, and
  REQ-014 says an expression statement is an unwrapped call. REQ-080 states
  the closed-fd observation point (the Unix runtime reopens /dev/null before
  main, so such a write exits 0) and the CLI test uses `1>&-` for it; a new
  diagnostics test pins the parenthesised unit-call columns; an empty
  `PT_INTERP` has unit and CLI tests; a runtime trap column with a tab and a
  multibyte argument is checked in e2e; REQ-051/053 trace rows no longer
  claim trap fixtures and the fixture-ownership check now covers every
  labeled fixture; a cross-process e2e test compares the object bytes from
  two `reef build` runs (REQ-088).
  file as the previous output (same device and inode, for example when a cc
  wrapper hard-links the old output into the scratch directory) is refused
  before any permission change, so a failed build cannot alter the old
  output's mode. Add a CLI test with a cc stand-in that hard-links ./prog
  to the partial path and exits 0.
- recheck6 B1: the generated program now ignores SIGXFSZ (25) at its entry
  as well as SIGPIPE, so a write to a regular file past RLIMIT_FSIZE returns
  EFBIG instead of killing the process; the attempt ends and the program
  continues (REQ-064) and a trap still exits 70 (REQ-056). Add a Linux e2e
  test running the three cases under `ulimit -f 0`.
- recheck6 A3/A4: a non-unit function's tail now gets a Tail context, so a
  `print`, unit-call, unit-function or string tail names a statement plus a
  tail value or explicit `return` of the declared type instead of advice
  that leaves the function without a value; a parenthesised unit `let`
  initializer says to remove the parentheses before using the call as a
  statement. The unit-return E1001 help tells the reader to declare the
  variable before printing it, an over-deep block says to reduce nested
  blocks, and the operand help that split a sentence at `...; ... .` is one
  sentence again.
- recheck6 A2: at the left side of `==` / `!=` the other operand's type
  is unknown, so a unit function is no longer told to be called as an
  operand (E1104) and a value-returning function or variable-call now
  names the matching operand type instead of suggesting an edit that
  still fails; a known right operand's type is named in the E1104 unit
  help too. Extend `diagnostic_help_suggestions_check` with both orders.
- recheck6 A1: at the nesting bound the parser now checks that a block
  starts with `{` and an expression starts with a valid starter token
  before charging a level, so an illegal token like `=` or `;` at depth
  512 is an ordinary E0201 syntax error at that token, not E0204; a block
  that really opens level 513 is still E0204. Add a CLI test over the
  E0201/E0204 boundary in text and JSON.
- recheck5 07-09, 12: REQ-013 exempts the `=` that separates a `let`
  binding's initializer from the general `E0201` rule; REQ-014/018/019 and
  REQ-023 state the `print` tail in discarded blocks, the parser-before-
  typer order of a string statement, parentheses around a tail, and the
  declared-function E1008 in a `let` initializer. The traceability table
  attributes `arith.rf` to `req_053_add_sub_mul` (REQ-054/055), names the
  REQ-071 tests, and rewrites the REQ-083 gap row; new tests require every
  REQ row to name a concrete test and `arith.rf` to sit on a row whose test
  loads it. Add `nesting_limit_reports_the_exact_offending_token` (text and
  JSON line/column for the fold, right-prefix and 511-+ shapes, plus a
  passing control).
- recheck5 06/10: `check_linked` now bounds every program header that"
  carries file content (any entry with `p_filesz > 0`, not only `PT_LOAD`),
  with a checked addition; a `PT_INTERP` path past the end, or an
  overflowing offset, is refused, and an empty `PT_INTERP` is refused too.
  Split the `PT_LOAD` bounds unit tests so each breaks one condition (exact
  EOF, one byte past EOF, `u64::MAX` offset overflow, small `p_memsz`), add
  a two-`PT_LOAD` file whose second segment is past the end, and add a CLI
  case whose cc stand-in copies a dynamic executable with a `PT_INTERP`
  past the end. REQ-087 states the per-segment rule.
- recheck5 05: E0202 help is chosen from the expression shape after
  stripping outer parentheses: a string literal says to move into
  `print(...);`, a parenthesised call (of `print` or a function) says to
  drop the parentheses, and any other expression suggests `let` or
  `print(...)` rather than a tail expression that may mismatch the block.
  The reason no longer claims other expressions have no effect. Add two
  corpus cases (`parenthesised_string_statement`,
  `parenthesised_print_nested_statement`), update the four E0202 case
  texts and the parser help test, and check the suggested rewrites in sema.
- recheck5 03/04: diagnostic help now receives the operator's operand
  requirement and the unit-return/unit-tail position. `-b()` no longer
  says to drop the argument list (E1104), `1 + g` names the needed `Int`
  operand instead of only calling g, `g() + true` names both operands,
  and a unit function's `return "x";` / `return missing;` / unit tail
  suggest `return;` or a print statement rather than a `let` value.
  Extend `diagnostic_help_suggestions_check` with each recheck5 case and
  update the two string-condition corpus helps.
- recheck5 02: the linker detail collapsing no longer trims each line, so a
  path that begins with a space or tab keeps it (REQ-090 escapes only
  backslash, line feed, and carriage return); a trailing CR from CRLF
  output is still stripped and blank lines dropped. Add a link unit test and
  CLI cases with a leading-space and a leading-tab output directory.
- recheck5 01: `write_stdout` now writes through an owned duplicate of
  the standard output descriptor or handle instead of Rust's buffered
  `Stdout`, which treats EBADF as success; a read-only or closed standard
  output (and a missing Windows handle) is therefore the REQ-080 one-line
  driver error with status 1 for `--help`, `--version`, and
  `reef build --help`. Add Linux CLI checks that open fd 1 read-only on
  `/dev/null` and via `1</dev/null`. REQ-080 names the missing-descriptor
  case.
- T4: `docs/spec/conformance.md`'s REQ-053 row now names
  `tests/e2e.rs::req_051_checked_arithmetic` (inline overflow sources) instead of
  a nonexistent file; new tests check that every `**REQ-NNN.**` definition in
  `docs/spec/*.md` has exactly one traceability row and vice versa, and that
  the 29 codes in the diagnostics.md registry table equal the compiler's
  `codes` constants; the corpus and its own tests exercise 28 of them, and
  `E1108` stays registered but unreachable in M1.
- Add a CLI test for the commit order in the linker: a cc stand-in links a
  real executable and then removes the temporary object file, so the
  compiler's explicit object removal fails; the build exits 1 with the
  object-removal driver error and the old output keeps its bytes and mode
  (REQ-087). Add e2e tests for a short-circuited trapping operand
  (`false && (1 / 0 == 0)`, `true || (1 / 0 == 0)`, and the trapping
  flips), for a long chunked print whose later argument traps (nothing of
  the outer line is written; only the nested print is), and Bool `!=`
  comparisons.
- `docs/spec`: REQ-076 now states that help and version output exits 0 only
  when the text is written (a rejected write is the REQ-086 driver error);
  REQ-056 states the trap diagnostic follows the REQ-064 bytes-and-order
  contract on standard error and exits 70 even when the line cannot be
  written. Add three Linux e2e tests: a trap with `/dev/full` stderr, one
  with a closed stderr pipe (no SIGPIPE kill), and one with a stderr shim
  that forces repeated short writes and logs them.
- `docs/spec/semantics.md`: REQ-027 now defines the discarded context (the
  tail of a block whose value is dropped accepts any expression, including
  `print` and an `Int` or `Bool` value, and still checks it) separately from
  an expected type of unit; REQ-023/024 say a `let` initializer is resolved
  in the scope before its statement, so the new binding is not visible in its
  own initializer. `io.md`, `grammar.md`, and the spec overview use the same
  wording. Add a sema test and an e2e test (`let x = 1; let x = x + 1;`
  prints 2).
- Lexer and parser help now suggests edits that check: E0102 after a
  dangling backslash says to finish or remove the escape before closing the
  string (LF, CRLF, or end of file); E0105 no longer advises a bare space
  between the digits and the identifier (which is E0201); E0202 for a string
  literal statement names `print(...)`, and for a parenthesised `print`
  names dropping the parentheses. Add corpus cases and lexer/parser tests
  for the suggested rewrites.
- Diagnostic help for E1007 (variable called), E1008 (function used as a
  value), E1105 (unit return operand in a unit function) and E1104 (mixed
  or unit operator operands) now depends on the expression's position:
  conditions suggest a comparison or the value form, return operands name
  `return;` and the statement form, explicit expected types suggest an
  edit of the right type, and mixed `Int`/`Bool` operands say to make
  both operands the required type instead of "use a different operator"
  (REQ-072). Extend `sema::tests::diagnostic_help_suggestions_check` with
  every recheck4 context example.
- The post-link check now validates the complete 64-byte Elf64_Ehdr
  (magic, 64-bit little-endian, ident and header version 1, e_version,
  e_ehsize 64, x86-64, ET_EXEC or ET_DYN), the program header table bounds,
  and at least one PT_LOAD segment inside the file, instead of only a
  20-byte prefix; a 20-byte prefix, truncated header, or ET_REL object no
  longer replaces a working program (REQ-087). The owner-read-bit unit test
  tolerates a process that can read a 0200 file directly (T3).
- `docs/spec`: resolve three contradictions. REQ-019 now says a user
  function call may be a block tail, and only `print` is limited to a
  unit-typed tail (matching REQ-014); REQ-088 says the trap path is escaped
  as REQ-090 describes; the E1003 registry row also covers a single
  `fn print` declaration at the `print` name.
- The chunked short-write end-to-end test now uses 2500 bytes of distinct
  four-digit blocks (so a repeated or dropped byte at a chunk or retry
  boundary changes the output) and makes the preload shim log each
  requested/returned write length, asserting that at least one positive
  short write really happened (REQ-064).
- A non-UTF-8 argument under `reef build` now prints the one-line build usage
  instead of the top-level three-line summary, and the CLI test checks the
  exact stderr of the top-level, build input, build `-o` value, and build
  option token cases (REQ-085).
- Several diagnostics now give help that leads to valid code instead of the
  next error: `return 1;` in a unit function says to write `return;` or
  declare `-> Int` (not "produce `()`", which is E1105); an undefined
  assignment target mentions `let mut`; a call statement on a variable says
  to remove the statement instead of the argument list (which is E0202); an
  assignment to a function name names a mutable variable; and a unit operand
  of an operator no longer suggests an operator that accepts `()`. Add a
  sema unit test that checks every suggested replacement, and state the rule
  in `REQ-072`.
- After the linker exits 0, the compiler requires the linked file to be a
  non-empty 64-bit little-endian x86-64 ELF executable before it sets the
  permission and renames it over the output, so an empty or non-ELF product
  never replaces a working program (REQ-081, REQ-087). The intermediate
  object file is removed explicitly before the rename; a failure there fails
  the build with the old output untouched, and only a cleanup failure after
  the committed rename is ignored.
- The compiler writes help, version, usage-error, driver-error, and diagnostic
  text through explicit `Write` calls instead of the panicking print macros, so
  a failed standard stream keeps the error's exit status (2 or 1) and a failed
  help or version write is a one-line driver error with status 1 (REQ-078,
  REQ-080, REQ-086). Add a Linux CLI test over `/dev/full`.
- docs/spec/cli.md: REQ-080 and REQ-086 state the exit status when help or
  version output cannot be written and when an error message cannot reach
  standard error.
- A single function declared as `print` now gets its own E1003 message: the
  name is reserved for the builtin, so the old "declared more than once"
  wording and its duplicate-function help are no longer used for it.
- `docs/spec/semantics.md`: REQ-029 says the while condition is re-evaluated
  only at the end of the block or on `continue` (not after `break` or
  `return`), and REQ-036 says a `loop` completes only when a reachable
  `break` targets it. Add an e2e test with a side-effecting condition.
- `docs/spec/cli.md`: REQ-080 names the three-line top-level usage and the
  single build usage line and says arguments after `--help` are usage
  errors; REQ-081 states the same-file refusal and special-file rules;
  REQ-085 lists non-UTF-8 arguments and the usage line counts. Add CLI tests
  for help ordering, hard/symbolic-link same-file, and symlink output.
- `docs/spec` grammar: REQ-010 now says a program is zero or more function
  definitions, matching the EBNF and the E1005 path for an empty source file.
- Add a trap end-to-end test whose source path contains a line feed, so the
  REQ-090 escaping of runtime trap paths is exercised.
- `docs/spec/conformance.md`: drop the unrelated `req_085_usage_errors` from
  the REQ-058 row.
- The linker partial-failure test is gated to the supported host; the
  conformance test-name check no longer accepts a function name that only
  appears inside a string literal; the write-failure test now also shows
  that execution continues to a later trap.
- `main`'s `return expr;` type mismatch also gets the main-specific E1101
  help (the ordinary one advised a return type `main` cannot declare).

[Unreleased]: https://github.com/lvyunqi/Reef/compare/main...HEAD
