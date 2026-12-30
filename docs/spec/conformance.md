# Conformance and traceability

This document maps every `REQ-NNN` in the M1 specification to the check that
verifies it, and lists what is deliberately not covered. Test names refer to
`compiler/src/<module>.rs` unit tests, to `compiler/tests/<file>.rs`
integration tests, or to files under `compiler/tests/fixtures/`. All checks
run in CI in the `compiler` job; a traceability entry is accurate only while
that job is green.

## Traceability

### Lexical structure

| Requirement | Verified by |
| --- | --- |
| `REQ-001` | `lexer::tests::source_utf8_crlf`; `tests/cli.rs::invalid_utf8_source_is_a_driver_error` |
| `REQ-002` | `lexer::tests::positions_are_one_based`; `lexer::tests::position_counters_saturate_instead_of_wrapping`; `diag::tests::high_locations_keep_every_decimal_digit`; `codegen::tests::trap_messages_keep_high_locations`; `tests/diagnostics.rs::locations_use_columns_in_scalar_values`; `tests/e2e.rs::req_002_trap_column_counts_scalar_values` |
| `REQ-003` | `lexer::tests::whitespace_separates_tokens` |
| `REQ-004` | `lexer::tests::line_comments` |
| `REQ-005` | `lexer::tests::identifiers_and_keywords`; `tests/e2e.rs::req_005_names_are_case_sensitive` |
| `REQ-006` | `lexer::tests::operators_longest_match` |
| `REQ-007` | `lexer::tests::integer_literal_range`; `tests/diagnostics.rs::integer_literal_out_of_range`; `tests/e2e.rs::req_007_leading_zeros_are_decimal` |
| `REQ-008` | `lexer::tests::string_literals_and_escapes`; `tests/e2e.rs::req_062_print_bytes` |

### Grammar and evaluation order

| Requirement | Verified by |
| --- | --- |
| `REQ-010` | `parser::tests::nested_function_is_rejected` |
| `REQ-011` | `sema::tests::main_rules`; `tests/e2e.rs::req_011_entry_point_is_main`; `tests/e2e.rs::req_011_main_is_case_sensitive` |
| `REQ-012` | `parser::tests::semicolon_rules` |
| `REQ-013` | `parser::tests::assignment_is_a_statement` |
| `REQ-014` | `parser::tests::expression_statements`; `tests/e2e.rs::req_060_parenthesised_print_tail` |
| `REQ-015` | `parser::tests::precedence_and_associativity`; `tests/e2e.rs::req_015_precedence` |
| `REQ-016` | `tests/e2e.rs::req_016_short_circuit`; `tests/e2e.rs::req_016_short_circuit_skips_a_trapping_operand`; `tests/e2e.rs::req_016_short_circuit_nested_operand_order`; `tests/e2e.rs::req_057_evaluation_order`; `tests/e2e.rs::req_057_trap_competition_and_argument_order` |
| `REQ-017` | `parser::tests::call_syntax` |
| `REQ-018` | `parser::tests::literals`; `tests/diagnostics.rs::string_outside_print` |
| `REQ-019` | `parser::tests::tail_expressions`; `tests/e2e.rs::req_019_tail_expressions` |
| `REQ-041` | `tests/cli.rs::deeply_nested_expressions_report_the_nesting_limit`; `tests/cli.rs::nesting_limit_counts_the_height_of_the_tree`; `tests/cli.rs::nesting_limit_counts_call_arguments_by_the_tallest`; `tests/cli.rs::nesting_limit_reports_the_exact_offending_token`; `tests/cli.rs::nesting_limit_names_blocks_when_only_blocks_can_be_reduced`; `tests/cli.rs::nesting_bound_prefers_syntax_errors_over_the_depth_limit`; `tests/diagnostics.rs::nesting_limit_reports_its_diagnostic`; `parser::tests::long_unary_chain_is_bounded` |

### Semantics

| Requirement | Verified by |
| --- | --- |
| `REQ-020` | `sema::tests::three_types`; `tests/diagnostics.rs::type_mismatch_golden` |
| `REQ-021` | `sema::tests::operator_operand_types`; `tests/diagnostics.rs::bad_operator_types`; `tests/e2e.rs::req_016_short_circuit_skips_a_trapping_operand` |
| `REQ-022` | `sema::tests::literal_types`; `tests/e2e.rs::req_050_int_representation` |
| `REQ-023` | `sema::tests::let_rules`; `sema::tests::scopes_and_shadowing`; `tests/diagnostics.rs::let_errors`; `tests/e2e.rs::req_023_let_initializer_sees_the_outer_binding` |
| `REQ-024` | `sema::tests::scopes_and_shadowing`; `tests/e2e.rs::req_024_scopes`; `tests/e2e.rs::req_024_function_call_wins_over_variable`; `tests/e2e.rs::req_023_let_initializer_sees_the_outer_binding` |
| `REQ-025` | `sema::tests::name_resolution_errors`; `tests/diagnostics.rs::name_errors`; `tests/diagnostics.rs::undefined_variable_golden` |
| `REQ-026` | `sema::tests::assignment_rules`; `tests/diagnostics.rs::assignment_errors`; `tests/e2e.rs::req_026_mutation`; `tests/e2e.rs::req_026_assignment_through_shadowing` |
| `REQ-027` | `sema::tests::block_values_and_scopes`; `tests/e2e.rs::req_027_block_statements`; `tests/e2e.rs::req_027_discarded_block_tail_is_evaluated` |
| `REQ-028` | `sema::tests::if_rules`; `tests/diagnostics.rs::non_bool_condition_golden`; `tests/e2e.rs::req_028_if_chains`; `tests/e2e.rs::req_028_skipped_else_if_condition_is_not_evaluated` |
| `REQ-029` | `sema::tests::while_rules`; `tests/diagnostics.rs::while_condition_is_checked`; `tests/e2e.rs::req_029_while`; `tests/e2e.rs::req_029_while_condition_reevaluation` |
| `REQ-030` | `sema::tests::loop_rules`; `tests/e2e.rs::req_030_loop` |
| `REQ-031` | `sema::tests::return_rules`; `tests/diagnostics.rs::return_errors`; `tests/e2e.rs::req_031_returns` |
| `REQ-032` | `sema::tests::function_declaration_rules`; `tests/diagnostics.rs::declaration_errors`; `tests/e2e.rs::req_032_functions` |
| `REQ-033` | `sema::tests::call_rules`; `tests/diagnostics.rs::wrong_arg_count_golden`; `tests/diagnostics.rs::call_errors`; `tests/diagnostics.rs::parenthesised_unit_calls_report_the_outer_expression_start`; `tests/e2e.rs::req_033_calls`; `tests/e2e.rs::req_057_trap_competition_and_argument_order` |
| `REQ-034` | `sema::tests::main_rules`; `tests/diagnostics.rs::main_errors`; `tests/e2e.rs::req_034_main_exit_zero` |
| `REQ-035` | `sema::tests::break_and_continue`; `tests/diagnostics.rs::loop_control_errors`; `tests/e2e.rs::req_035_break_continue`; `tests/e2e.rs::req_035_inner_continue_targets_inner_loop` |
| `REQ-036` | `sema::tests::flow_analysis`; `tests/e2e.rs::req_036_unreachable_code`; `tests/e2e.rs::req_036_nested_loop_reachability` |
| `REQ-037` | `sema::tests::declaration_order_and_recursion`; `tests/e2e.rs::req_037_mutual_recursion` |
| `REQ-038` | `sema::tests::local_inference` |
| `REQ-039` | `sema::tests::predefined_names`; `tests/diagnostics.rs::declaration_errors` |
| `REQ-042` | `sema::tests::parameter_count_limit`; `tests/diagnostics.rs::parameter_limit_reports_its_diagnostic`; `tests/e2e.rs::req_042_max_parameters_call_and_run` |

### Arithmetic and traps

| Requirement | Verified by |
| --- | --- |
| `REQ-050` | `tests/e2e.rs::req_050_int_representation` (`int_bounds.rf`) |
| `REQ-051` | `tests/e2e.rs::req_051_checked_arithmetic` (inline overflow sources for +, -, *); `tests/e2e.rs::req_051_overflow_directions` (both overflow directions of +, -, * and the boundary products); `tests/e2e.rs::req_052_unary_negation_traps_at_min` (`overflow_neg.rf`); `tests/e2e.rs::req_054_division_truncates_towards_zero` (`overflow_div.rf`, `div_zero.rf`); `tests/e2e.rs::req_055_remainder_sign` (`overflow_rem.rf`, `rem_zero.rf`) |
| `REQ-052` | `tests/e2e.rs::req_052_unary_negation_traps_at_min` (`overflow_neg.rf`) |
| `REQ-053` | `tests/e2e.rs::req_053_add_sub_mul` (`arith.rf`); `tests/e2e.rs::req_051_checked_arithmetic` (inline overflow sources for +, -, *) |
| `REQ-054` | `tests/e2e.rs::req_054_division_truncates_towards_zero` (`overflow_div.rf`, `div_zero.rf`); `tests/e2e.rs::req_054_division_near_the_extremes_succeeds`; `tests/e2e.rs::req_054_min_as_divisor_succeeds`; `tests/e2e.rs::req_053_add_sub_mul` (`arith.rf`, which includes division and remainder) |
| `REQ-055` | `tests/e2e.rs::req_055_remainder_sign` (`overflow_rem.rf`, `rem_zero.rf`); `tests/e2e.rs::req_054_division_near_the_extremes_succeeds`; `tests/e2e.rs::req_054_min_as_divisor_succeeds`; `tests/e2e.rs::req_053_add_sub_mul` (`arith.rf`) |
| `REQ-056` | `tests/e2e.rs::req_056_trap_diagnostic` (all trap fixtures); `tests/e2e.rs::req_056_trap_diagnostic_write_failure_keeps_status_70`; `tests/e2e.rs::req_056_trap_diagnostic_to_a_closed_pipe_still_exits_70`; `tests/e2e.rs::req_056_trap_diagnostic_short_write_on_stderr_is_retried` |
| `REQ-057` | `tests/e2e.rs::req_057_evaluation_order` (`order.rf`); `tests/e2e.rs::req_057_trap_competition_and_argument_order`; `tests/e2e.rs::req_016_short_circuit`; `tests/e2e.rs::req_016_short_circuit_skips_a_trapping_operand`; `tests/e2e.rs::req_016_short_circuit_nested_operand_order` |
| `REQ-058` | `tests/e2e.rs::req_058_traps_are_unrecoverable` |
| `REQ-059` | `tests/e2e.rs::req_059_comparisons_never_trap` (`bools.rf`, `int_bounds.rf`) |

### Input and output

| Requirement | Verified by |
| --- | --- |
| `REQ-060` | `sema::tests::print_arguments`; `tests/diagnostics.rs::print_errors`; `tests/e2e.rs::req_060_print_arguments` |
| `REQ-061` | `tests/e2e.rs::req_061_print_formatting` (`print_cases.rf`); `tests/e2e.rs::req_061_decimal_digit_boundaries`; `tests/e2e.rs::req_061_int_digits_cross_the_buffer_boundary` |
| `REQ-062` | `tests/e2e.rs::req_062_print_bytes` (`print_bytes.rf`); `tests/e2e.rs::req_062_buffer_boundary_is_exact` |
| `REQ-063` | `tests/e2e.rs::req_063_program_output_streams`; `tests/cli.rs::req_076_success_is_silent` |
| `REQ-064` | `tests/e2e.rs::req_064_output_before_trap` (`div_zero.rf`); `tests/e2e.rs::req_062_buffer_boundary_is_exact`; `tests/e2e.rs::req_064_write_failure_ends_the_attempt_and_the_program_continues`; `tests/e2e.rs::req_064_short_write_and_eintr_are_retried`; `tests/e2e.rs::req_064_zero_progress_write_ends_the_attempt`; `tests/e2e.rs::req_064_eagain_write_waits_for_poll_and_retries`; `tests/e2e.rs::req_064_short_write_then_failure_keeps_its_prefix`; `tests/e2e.rs::req_064_short_write_then_failure_in_a_trap_keeps_the_prefix`; `tests/e2e.rs::req_064_poll_interrupted_is_retried`; `tests/e2e.rs::req_064_short_write_recovers_across_chunked_print`; `tests/e2e.rs::req_064_short_write_then_failure_across_chunks_keeps_prefix`; `tests/e2e.rs::req_064_newline_belongs_to_its_chunk`; `tests/e2e.rs::req_064_zero_progress_middle_chunk_keeps_later_chunks`; `tests/e2e.rs::req_064_poll_non_eintr_failure_ends_the_chunk`; `tests/e2e.rs::req_064_closed_stdout_pipe_does_not_kill_the_program`; `tests/e2e.rs::req_064_failing_later_argument_writes_nothing_of_the_outer_line`; `tests/e2e.rs::req_064_file_size_limit_write_failure_does_not_kill_the_program` |
| `REQ-065` | `tests/e2e.rs::req_034_main_exit_zero`; `tests/e2e.rs::req_056_trap_diagnostic` |
| `REQ-066` | `tests/diagnostics.rs::string_outside_print`; `sema::tests::print_arguments` |

### Diagnostics

| Requirement | Verified by |
| --- | --- |
| `REQ-070` | `tests/diagnostics.rs::single_error_stops_build`; `tests/diagnostics.rs::phase_order_decides_the_first_error`; `tests/cli.rs::failed_build_leaves_output_untouched` |
| `REQ-071` | `tests/diagnostics.rs::text_and_json_agree_for_all_cases`; `tests/diagnostics.rs::locations_use_columns_in_scalar_values`; `tests/diagnostics.rs::nesting_limit_reports_its_diagnostic`; `tests/diagnostics.rs::type_mismatch_golden`; `tests/diagnostics.rs::phase_order_decides_the_first_error` |
| `REQ-072` | `tests/diagnostics.rs::every_registered_code_is_exercised`; `tests/diagnostics.rs::repair_rows_recheck_and_text_json_agree`; `tests/diagnostics.rs::every_diagnostic_has_three_parts`; `tests/diagnostics.rs::placeholder_scan_reads_full_identifiers`; `sema::tests::diagnostic_help_suggestions_check`; `sema::tests::unit_tail_and_comparison_help_name_every_step`; `sema::tests::comparison_count_help_names_the_matching_type_step`; `sema::tests::operand_help_articles_match_the_type_name`; `sema::tests::help_repairs_leave_the_program_accepted`; `sema::tests::comparison_cut_names_the_operand_and_keeps_the_group`; `sema::tests::comparison_cut_names_each_operand_repair`; `sema::tests::comparison_unit_peer_names_both_repairs`; `sema::tests::e1104_names_the_outer_position_step`; `sema::tests::let_initializer_help_keeps_the_binding`; `sema::tests::wrapped_peer_names_the_unwrapping`; `sema::tests::comparison_and_e1104_help_checks_in_context`; `sema::tests::grouped_value_peer_and_init_help_are_legal`; `sema::tests::nested_comparison_peer_and_return_help_are_legal`; `sema::tests::enclosing_position_and_signature_help_are_legal`; `sema::tests::help_text_never_contains_an_unsubstituted_placeholder`; `parser::tests::expression_statement_help_suggests_a_call_form`; `parser::tests::unexpected_token_help_is_actionable`; `parser::tests::end_of_file_help_names_remaining_closers`; `parser::tests::end_of_file_main_signature_and_tail_help_are_legal`; `parser::tests::main_parameter_list_at_eof_names_the_removal`; `parser::tests::group_inside_a_call_closes_before_the_enclosing_parameter`; `parser::tests::nested_condition_call_checks_each_enclosing_call_result`; `parser::tests::a_moved_call_drops_the_enclosing_call_completion`; `parser::tests::unfinished_return_condition_and_binding_name_their_destination`; `parser::tests::operator_conflict_replaces_the_expression_once`; `parser::tests::unit_call_in_conflicting_operator_names_the_outer_type`; `parser::tests::value_tail_operator_conflict_names_the_declared_type`; `parser::tests::grouped_tail_replacement_is_named_once`; `sema::tests::nested_operator_names_the_wrong_sibling`; `sema::tests::comparison_unit_sibling_names_both_edits`; `tests/help_invariants.rs::completion_help_has_no_contradictions_across_operator_shapes`; `tests/help_invariants.rs::completion_help_has_no_contradictions_for_tail_and_group_shapes`; `tests/help_invariants.rs::checker_help_has_no_contradictions_across_operator_positions` |
| `REQ-073` | `tests/diagnostics.rs::type_mismatch_golden` and the other four golden cases |
| `REQ-074` | `tests/diagnostics.rs::type_mismatch_json_golden` and the other four JSON goldens |
| `REQ-075` | `tests/diagnostics.rs::text_and_json_agree_for_all_cases` |
| `REQ-076` | `tests/cli.rs::req_080_help_and_version`; `tests/cli.rs::req_076_success_is_silent` |
| `REQ-077` | `tests/cli.rs::req_077_driver_errors`; `tests/cli.rs::linker_that_writes_and_fails_is_a_clean_link_failure`; `tests/cli.rs::linker_that_succeeds_with_an_empty_file_is_a_clean_link_failure`; `tests/cli.rs::invalid_utf8_source_is_a_driver_error`; `tests/diagnostics.rs::phase_order_decides_the_first_error` |
| `REQ-078` | `tests/cli.rs::req_077_driver_errors`; `tests/diagnostics.rs::every_diagnostic_has_three_parts`; `tests/cli.rs::internal_invariants_hold_for_unreachable_and_looping_code`; `driver::tests::guard_pipeline_turns_a_panic_into_the_internal_error_outcome` |
| `REQ-079` | `tests/diagnostics.rs::every_registered_code_is_exercised` |
| `REQ-090` | `tests/diagnostics.rs::text_path_escapes_line_breaks`; `tests/diagnostics.rs::text_path_escape_is_reversible_and_plain_paths_are_unchanged`; `tests/cli.rs::linker_failure_detail_escapes_paths`; `tests/cli.rs::linker_failure_detail_escapes_its_output_directory`; `link::tests::single_line_keeps_leading_whitespace_in_a_path`; `link::tests::escape_paths_escapes_each_known_path_once_by_longest_match`; `tests/e2e.rs::req_090_trap_message_escapes_the_source_path` |

### Command line and pipeline

| Requirement | Verified by |
| --- | --- |
| `REQ-080` | `tests/cli.rs::req_080_help_and_version`; `tests/cli.rs::help_flag_is_accepted_after_other_build_arguments`; `tests/cli.rs::compiler_stream_write_failures_keep_their_exit_statuses`; `tests/cli.rs::non_utf8_argument_is_a_usage_error` |
| `REQ-081` | `tests/cli.rs::req_081_output_path`; `tests/cli.rs::failed_build_leaves_output_untouched`; `tests/cli.rs::output_path_must_not_be_the_input`; `tests/cli.rs::special_output_file_is_refused`; `tests/cli.rs::same_file_check_follows_links_and_symlink_output_is_replaced_as_a_link`; `link::tests::check_replaceable_refuses_special_outputs` |
| `REQ-082` | `tests/cli.rs::req_082_error_format_option` |
| `REQ-083` | `tests/e2e.rs::req_083_program_runs_after_the_source_is_gone`; see gaps for other hosts |
| `REQ-084` | `tests/cli.rs::req_084_build_does_not_execute_program`; `tests/cli.rs::req_084_build_does_not_execute_the_linked_program`; `tests/e2e.rs::req_084_built_program_runs_without_reef` |
| `REQ-085` | `tests/cli.rs::req_085_usage_errors`; `tests/cli.rs::help_flag_is_accepted_after_other_build_arguments`; `tests/cli.rs::non_utf8_argument_is_a_usage_error`; `tests/cli.rs::edition_option_selects_a_profile` |
| `REQ-086` | `tests/cli.rs::req_086_exit_statuses`; `tests/cli.rs::compiler_stream_write_failures_keep_their_exit_statuses`; `tests/cli.rs::compiler_keeps_exit_codes_and_cleanup_under_a_file_size_limit`; `tests/e2e.rs::req_056_trap_diagnostic` |
| `REQ-087` | `tests/cli.rs::req_087_artifacts_and_permissions`; `tests/cli.rs::build_succeeds_under_a_restrictive_umask`; `tests/cli.rs::output_named_like_a_scratch_directory_builds`; `tests/cli.rs::linker_that_succeeds_with_an_empty_file_is_a_clean_link_failure`; `tests/cli.rs::linker_symlink_and_directory_products_are_refused_and_cleaned_up`; `tests/cli.rs::linker_failure_restores_scratch_permissions_and_cleans_up`; `link::tests::check_linked_rejects_an_empty_file`; `link::tests::check_linked_accepts_a_valid_linux_x86_64_elf_executable`; `link::tests::check_linked_rejects_a_truncated_or_invalid_elf_header`; `link::tests::check_linked_rejects_an_entry_point_outside_an_executable_segment`; `link::tests::check_linked_requires_a_nul_terminated_interpreter_path`; `link::tests::check_linked_limits_the_interpreter_segment_length`; `link::tests::check_linked_limits_the_program_header_table_size`; `link::tests::check_linked_requires_the_program_header_table_after_the_elf_header`; `link::tests::finish_cleanup_reports_only_what_remains`; `tests/cli.rs::linker_refuses_elf_products_the_kernel_would_reject`; `link::tests::check_linked_reads_a_file_without_the_owner_read_bit`; `link::tests::scratch_directory_removal_is_explicit`; `link::tests::remove_scratch_dir_restores_owner_permissions`; `tests/cli.rs::failed_object_removal_keeps_the_previous_output`; `tests/cli.rs::linker_output_hard_link_to_old_output_keeps_old_mode`; `tests/cli.rs::linker_alias_with_unreadable_old_output_keeps_mode_before_chmod`; `tests/cli.rs::linker_output_with_multiple_hard_links_is_refused`; `tests/cli.rs::linker_read_only_scratch_keeps_the_previous_output`; `tests/cli.rs::linker_success_cleans_scratch_leftovers`; `link::tests::leftover_names_are_escaped_and_keep_one_line`; `link::tests::commit_output_refuses_to_rename_when_cleanup_fails` |
| `REQ-088` | `codegen::tests::the_object_is_identical_for_identical_source`; `tests/e2e.rs::req_088_object_bytes_are_identical_across_processes`; see gaps for the linker's share |
| `REQ-089` | `tests/cli.rs::req_089_no_extra_options`; `tests/cli.rs::edition_option_selects_a_profile`; `edition::tests::edition_names_and_values_agree` |

## Gaps

### Not verified automatically

| Item | Why | How it is handled |
| --- | --- | --- |
| `REQ-083` other hosts | CI runs Linux x86-64 only, which is the only supported host | The driver selects its backend with `cfg(all(target_os = "linux", target_arch = "x86_64"))` and reports the unsupported-host driver error otherwise; `tests/cli.rs::req_086_exit_statuses`, `tests/cli.rs::req_077_driver_errors`, `tests/cli.rs::deeply_nested_expressions_report_the_nesting_limit`, and `tests/cli.rs::nesting_limit_counts_the_height_of_the_tree` contain assertions for that error on such a host, but the current CI runs those tests only on Linux x86-64, so those branches are not executed. |
| `REQ-081` same-file check on other hosts | CI runs Linux x86-64 only; the non-Unix path in `driver.rs` has no device/inode identity | On Unix the comparison uses device and inode and catches hard links; the non-Unix branch compares canonical paths and is not exercised by CI, so hard links there are not detected. The spec (REQ-081) states this limit of unsupported hosts. |
| `REQ-088` link-time determinism, cross-CPU determinism | The system linker decides the final ELF bytes; the backend also selects the host CPU's features, and the object embeds the input path in trap messages | `codegen::tests::the_object_is_identical_for_identical_source` compiles one source twice in one process and requires byte-identical objects, so every emitted order comes from the program rather than from a hash map; `tests/e2e.rs::req_088_object_bytes_are_identical_across_processes` runs two separate `reef build` processes through a cc stand-in that saves the object and compares their bytes, so the PID cannot leak into the object. Final ELF files are not compared, because the linker may embed timestamps; the object is compared only on one CPU and with one input path, since the target ISA and the trap-message path are inputs of REQ-088. |
| `E1130`–`E1136` M2-only | `Result<T, E>` and postfix `?` are part of the M2 edition step 08 decision (RFC 0006), not M1 syntax | Exercised through the CLI under `--edition=m2` by `tests/diagnostics.rs::every_registered_code_is_exercised` and unit/AOT tests `sema::tests::m2_result_types_constructors_and_match`, `sema::tests::m2_propagate_question_mark_checks_and_types`, `sema::tests::m2_result_consumption_and_propagation_errors`, `sema::tests::m2_result_type_argument_and_layout_errors`, `parser::tests::m2_edition_parses_result_types_and_question_mark`, `tests/e2e.rs::m2_result_and_question_mark_through_aot`, `tests/e2e.rs::m2_question_mark_propagates_errors_with_exact_order_and_leaves_no_partial_output`, `tests/e2e.rs::m2_error_translation_uses_explicit_match`; M1 rejects `?` with `E0101` |
| `E1137`–`E1140` M2-only | `Copy`-bounded generic functions `<T: Copy>` belong to the M2 edition step 10 decision (RFC 0006), not M1 syntax | Exercised through the CLI under `--edition=m2` by `tests/diagnostics.rs::every_registered_code_is_exercised` and unit/AOT tests `sema::tests::m2_bounded_choose_infers_and_reuses_instances_and_skips_unused`, `sema::tests::m2_bounded_functions_enforce_copy_bound_inference_and_instance_limit`, `parser::tests::m2_edition_parses_copy_bounded_generic_functions`, `tests/e2e.rs::m2_bounded_choose_matches_concrete_functions_through_aot`; M1 rejects `<` after the function name with `E0201` |
| `E1141` M2-only | Static nonescaping `Str` views belong to the M2 step 09a slice (RFC 0005 per-item decision), not M1 syntax | Exercised through the CLI under `--edition=m2` by `tests/diagnostics.rs::every_registered_code_is_exercised` and unit/AOT tests `sema::tests::m2_str_view_nonstorage_boundary_is_enforced`, `sema::tests::m2_str_views_and_intrinsics_type_check`, `tests/quantity/mod.rs::str_view_quantity_contract_v1` and `tests/e2e.rs::m2_str_views_utf8_boundaries_and_traps_through_aot`; M1 rejects `Str` in type position with `E0201` and string literals outside `print` stay rejected |
| `E1108` unreachable in M1 | `print` accepts a string literal, an `Int` and a `Bool` directly; every M1 expression has one of `Int`, `Bool` or unit, and the two other argument forms are rejected earlier: a unit-valued argument (for example `print(g());` with `fn g() {}`) as `E1105` at the argument, and a nested `print` (`print(print(1));`) as `E1111` at its keyword after its own arguments are checked, before any argument could reach `E1108` | `E1108` stays unreachable under `--edition=m1`; it is exercised under `--edition=m2`, where a record value passed to `print` reaches it (RFC 0006), and `tests/diagnostics.rs::every_registered_code_is_exercised` asserts the covered set is the whole registry |


### Out of scope for M1 (non-goals)

These are deliberate exclusions from the slice, not requirements:

- Structs, arrays, and other aggregate types; generics; traits.
- Modules, imports, packages, and separate compilation. A program is one file.
- Error values, exceptions, and user-visible trap recovery; the only defined
  failure is a runtime trap that ends the process.
- Heap allocation, references, ownership, and borrow checking. Values are
  `Int`, `Bool`, or unit, held in machine registers and stack slots; string
  literals are static data.
- A `reef run` JIT or interpreter, and any optimisation pass or optimisation
  flag. Cranelift runs at its default optimisation level.
- Windows, macOS, and 32-bit or non-x86 targets.
- Self-hosting, incremental compilation, a package registry, and a language
  server.
- Warnings, multiple diagnostics per build, and machine-applicable fixes.
- String values, string concatenation, and formatted printing other than the
  argument forms in [io.md](io.md).
- Floating-point numbers, characters, and unsigned integers.
- Macros, attributes, and user-defined operators.
