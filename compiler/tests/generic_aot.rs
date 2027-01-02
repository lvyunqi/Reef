//! Cross-feature native AOT differential tests for `T: Copy` generics.
//!
//! Consolidates the former standalone `generic_*_aot.rs` integration test
//! binaries into one Cargo test target with 20 semantic submodules and a
//! shared harness, eliminating per-file test binary compilation and linking
//! while preserving every differential test verbatim. All programs target
//! native Linux x86-64 and compare each generic executable against a
//! handwritten zero-generic specialization.

#[path = "support/mod.rs"]
mod support;

#[path = "generic_aot/harness.rs"]
mod harness;

#[path = "generic_aot/records_as_t.rs"]
mod records_as_t;

#[path = "generic_aot/record_and_variant_fields.rs"]
mod record_and_variant_fields;

#[path = "generic_aot/option_layers.rs"]
mod option_layers;

#[path = "generic_aot/option_instantiation_and_none.rs"]
mod option_instantiation_and_none;

#[path = "generic_aot/deferred_none_and_bridges.rs"]
mod deferred_none_and_bridges;

#[path = "generic_aot/result_propagation.rs"]
mod result_propagation;

#[path = "generic_aot/result_branches.rs"]
mod result_branches;

#[path = "generic_aot/result_and_option.rs"]
mod result_and_option;

#[path = "generic_aot/scope_result_flow.rs"]
mod scope_result_flow;

#[path = "generic_aot/loop_and_result_flow.rs"]
mod loop_and_result_flow;

#[path = "generic_aot/recursion.rs"]
mod recursion;

#[path = "generic_aot/mutual_recursion.rs"]
mod mutual_recursion;

#[path = "generic_aot/template_chains_and_loops.rs"]
mod template_chains_and_loops;

#[path = "generic_aot/bridge_and_loop_control.rs"]
mod bridge_and_loop_control;

#[path = "generic_aot/loop_state.rs"]
mod loop_state;

#[path = "generic_aot/eval_order_and_short_circuit.rs"]
mod eval_order_and_short_circuit;

#[path = "generic_aot/layout_and_diverging_scope.rs"]
mod layout_and_diverging_scope;

#[path = "generic_aot/namespaces.rs"]
mod namespaces;

#[path = "generic_aot/wide_and_mixed_params.rs"]
mod wide_and_mixed_params;

#[path = "generic_aot/nested_if_and_print.rs"]
mod nested_if_and_print;

#[path = "generic_aot/differential_validity.rs"]
mod differential_validity;
