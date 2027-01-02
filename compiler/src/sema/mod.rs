//! Declaration checks, name resolution, type checking, and lowering to the
//! typed intermediate form.
//!
//! The rules are specified in `docs/spec/semantics.md`. The checker stops at
//! the first error and reports it as a [`Diagnostic`]; the phase order and the
//! choice of diagnostic follow `docs/spec/diagnostics.md`.

mod check;
mod resource;

pub use check::*;
pub(crate) use resource::verify_hir_program;

#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "tests/generic_call_order.rs"]
mod tests_generic_call_order;
#[cfg(test)]
#[path = "tests/generic_consistency.rs"]
mod tests_generic_consistency;
#[cfg(test)]
#[path = "tests/generic_matrix.rs"]
mod tests_generic_matrix;
#[cfg(test)]
#[path = "tests/generic_non_t_matrix.rs"]
mod tests_generic_non_t_matrix;
#[cfg(test)]
#[path = "tests/generic_shared_order.rs"]
mod tests_generic_shared_order;

#[cfg(test)]
#[path = "tests/generic_sym_inner.rs"]
mod tests_generic_sym_inner;
#[cfg(test)]
#[path = "tests/match_arm_scope.rs"]
mod tests_match_arm_scope;

#[cfg(test)]
#[path = "tests/generic_symbolic_discard.rs"]
mod tests_generic_symbolic_discard;

#[cfg(test)]
#[path = "tests/condition_bound_order.rs"]
mod tests_condition_bound_order;

#[cfg(test)]
#[path = "tests/call_arg_help.rs"]
mod tests_call_arg_help;

#[cfg(test)]
#[path = "tests/precheck_bridge.rs"]
mod tests_precheck_bridge;

#[cfg(test)]
#[path = "tests/result_exit_location.rs"]
mod tests_result_exit_location;

#[cfg(test)]
#[path = "tests/mixed_param_matrix.rs"]
mod tests_mixed_param_matrix;

#[cfg(test)]
#[path = "tests/binary_sibling_parity.rs"]
mod tests_binary_sibling_parity;

#[cfg(test)]
#[path = "tests/fresh_local_name_parity.rs"]
mod tests_fresh_local_name_parity;
#[cfg(test)]
#[path = "tests/invalid_precheck_sweep.rs"]
mod tests_invalid_precheck_sweep;
#[cfg(test)]
#[path = "tests/soundness_algebra_pool.rs"]
mod tests_soundness_algebra_pool;

#[cfg(test)]
#[path = "tests/soundness_control_flow_pool.rs"]
mod tests_soundness_control_flow_pool;

#[cfg(test)]
#[path = "tests/unary_print_matrix.rs"]
mod tests_unary_print_matrix;

#[cfg(test)]
#[path = "tests/t_bound_escape_probes.rs"]
mod tests_t_bound_escape_probes;

#[cfg(test)]
#[path = "tests/tmpl_call_precheck_parity.rs"]
mod tests_tmpl_call_precheck_parity;

#[cfg(test)]
#[path = "tests/uncalled_legal_sweep.rs"]
mod tests_uncalled_legal_sweep;
#[cfg(test)]
#[path = "tests/var_unary_shared_parity.rs"]
mod tests_var_unary_shared_parity;

#[cfg(test)]
#[path = "tests/field_projection_parity.rs"]
mod tests_field_projection_parity;

#[cfg(test)]
#[path = "tests/diverging_operand_parity.rs"]
mod tests_diverging_operand_parity;

#[cfg(test)]
#[path = "tests/case_payload_parity.rs"]
mod tests_case_payload_parity;

#[cfg(test)]
#[path = "tests/value_fit_parity.rs"]
mod tests_value_fit_parity;

#[cfg(test)]
#[path = "tests/return_match_parity.rs"]
mod tests_return_match_parity;

#[cfg(test)]
#[path = "tests/field_assign_result_parity.rs"]
mod tests_field_assign_result_parity;

#[cfg(test)]
#[path = "tests/let_diverging_option_parity.rs"]
mod tests_let_diverging_option_parity;

#[cfg(test)]
#[path = "tests/context_operand_parity.rs"]
mod tests_context_operand_parity;

#[cfg(test)]
#[path = "tests/let_init_typestate.rs"]
mod tests_let_init_typestate;

#[cfg(test)]
#[path = "tests/symbolic_unit_parity.rs"]
mod tests_symbolic_unit_parity;

#[cfg(test)]
#[path = "tests/option_symbolic_shape.rs"]
mod tests_option_symbolic_shape;

#[cfg(test)]
#[path = "tests/template_arg_inner_error.rs"]
mod tests_template_arg_inner_error;

#[cfg(test)]
#[path = "tests/option_none_symbolic_join.rs"]
mod tests_option_none_symbolic_join;

#[cfg(test)]
#[path = "tests/symbolic_block_option_none.rs"]
mod tests_symbolic_block_option_none;

#[cfg(test)]
#[path = "tests/template_arg_bound_parity.rs"]
mod tests_template_arg_bound_parity;

#[cfg(test)]
#[path = "tests/sibling_option_context.rs"]
mod tests_sibling_option_context;

#[cfg(test)]
#[path = "tests/generic_option_param_context.rs"]
mod tests_generic_option_param_context;

#[cfg(test)]
#[path = "tests/symbolic_match_join.rs"]
mod tests_symbolic_match_join;

#[cfg(test)]
#[path = "tests/shadow_rule_parity.rs"]
mod tests_shadow_rule_parity;

#[cfg(test)]
#[path = "tests/assign_target_shared_parity.rs"]
mod tests_assign_target_shared_parity;
#[cfg(test)]
#[path = "tests/block_value_shared_parity.rs"]
mod tests_block_value_shared_parity;
#[cfg(test)]
#[path = "tests/branch_tail_plan_shared_parity.rs"]
mod tests_branch_tail_plan_shared_parity;
#[cfg(test)]
#[path = "tests/branch_tail_shared_parity.rs"]
mod tests_branch_tail_shared_parity;
#[cfg(test)]
#[path = "tests/callee_arity_shared_parity.rs"]
mod tests_callee_arity_shared_parity;
#[cfg(test)]
#[path = "tests/case_parity_extra.rs"]
mod tests_case_parity_extra;
#[cfg(test)]
#[path = "tests/case_shape_shared_parity.rs"]
mod tests_case_shape_shared_parity;
#[cfg(test)]
#[path = "tests/construct_shape_shared_parity.rs"]
mod tests_construct_shape_shared_parity;
#[cfg(test)]
#[path = "tests/expected_value_shared_parity.rs"]
mod tests_expected_value_shared_parity;
#[cfg(test)]
#[path = "tests/field_proj_shared_parity.rs"]
mod tests_field_proj_shared_parity;
#[cfg(test)]
#[path = "tests/opt_inner_bridge_parity.rs"]
mod tests_opt_inner_bridge_parity;
#[cfg(test)]
#[path = "tests/print_value_type_shared_parity.rs"]
mod tests_print_value_type_shared_parity;
#[cfg(test)]
#[path = "tests/propagate_shared_parity.rs"]
mod tests_propagate_shared_parity;
#[cfg(test)]
#[path = "tests/result_case_header_shared_parity.rs"]
mod tests_result_case_header_shared_parity;
#[cfg(test)]
#[path = "tests/result_exit_shared_parity.rs"]
mod tests_result_exit_shared_parity;
#[cfg(test)]
#[path = "tests/result_mode_shared_parity.rs"]
mod tests_result_mode_shared_parity;
#[cfg(test)]
#[path = "tests/return_mismatch_shared_parity.rs"]
mod tests_return_mismatch_shared_parity;
#[cfg(test)]
#[path = "tests/same_tp_param_precheck.rs"]
mod tests_same_tp_param_precheck;
#[cfg(test)]
#[path = "tests/statement_like_shared_parity.rs"]
mod tests_statement_like_shared_parity;
#[cfg(test)]
#[path = "tests/stmt_rule_shared_parity.rs"]
mod tests_stmt_rule_shared_parity;
#[cfg(test)]
#[path = "tests/tail_mismatch_shared_parity.rs"]
mod tests_tail_mismatch_shared_parity;
#[cfg(test)]
#[path = "tests/template_name_checker_parity.rs"]
mod tests_template_name_checker_parity;

#[cfg(test)]
#[path = "tests/p1_option_structure_context.rs"]
mod tests_p1_option_structure_context;

#[cfg(test)]
#[path = "tests/deferred_infer_order.rs"]
mod tests_deferred_infer_order;

#[cfg(test)]
#[path = "tests/t_escape_determinism_pool.rs"]
mod tests_t_escape_determinism_pool;

#[cfg(test)]
#[path = "tests/template_call_option_context.rs"]
mod tests_template_call_option_context;

#[cfg(test)]
#[path = "tests/template_call_arg_precedence.rs"]
mod tests_template_call_arg_precedence;

#[cfg(test)]
#[path = "tests/template_branch_join_context.rs"]
mod tests_template_branch_join_context;

#[cfg(test)]
#[path = "tests/deferred_arg_recheck.rs"]
mod tests_deferred_arg_recheck;
#[cfg(test)]
#[path = "tests/explicit_discard_branch.rs"]
mod tests_explicit_discard_branch;
#[cfg(test)]
#[path = "tests/nested_generic_recheck.rs"]
mod tests_nested_generic_recheck;

#[cfg(test)]
#[path = "tests/nested_branch_option_join.rs"]
mod tests_nested_branch_option_join;

#[cfg(test)]
#[path = "tests/typestate_cache_key.rs"]
mod tests_typestate_cache_key;

#[cfg(test)]
#[path = "tests/inferred_arg_constraints.rs"]
mod tests_inferred_arg_constraints;

#[cfg(test)]
#[path = "tests/symbolic_tail_depth.rs"]
mod tests_symbolic_tail_depth;

#[cfg(test)]
#[path = "tests/instance_error_order.rs"]
mod tests_instance_error_order;
