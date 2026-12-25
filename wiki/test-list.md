# 测试清单（`doc_sync` 机械标记 `test_list`）

> 2026-12-10 自 `CODE_WIKI.md` §9 分卷而来；**本文件由 `python scripts/doc_sync.py --write` 自动重写**，
> 手改会被 `--check` 判漂移。基线与验证命令见 `CODE_WIKI.md` §9。
> **口径**：标记区末尾「共 **N** 个测试」= 源码 `#[test] fn` 去重后的**独立测试函数数**；
> `cargo test --release` 的 `passed` 是各 target 累计（T-111E 起 `src/main.rs` 不再双写 `mod`、模块测试只编一遍；累计与本文件的独立函数数仍是两套口径，不可直接互等——见 `CODE_WIKI.md` §9）。

### 机械标记：测试清单

<!-- doc_sync:begin test_list -->
按源文件分组列出 `#[test]` 函数名；行号不入持久清单（按需从源码/工具查询）。

#### `src/attr_query.rs`

- `eager_checks_non_string_before_unknown`
- `eager_reports_first_unknown_in_request_order_with_entity`
- `missing_or_non_list_attributes_is_a_shape_error`
- `lazy_returns_names_preserving_order_and_whitelist_is_checked_by_projection`
- `check_known_reuses_the_same_message`

#### `src/bin/traj_diag.rs`

- `fixed_formatter_matches_std`

#### `src/command_table.rs`

- `dispatch_selects_effect_variant_and_returns_none_for_unknown`

#### `src/detector.rs`

- `rebuild_builds_both_indexes_consistently`
- `empty_table_samples_without_effect`
- `interval_is_half_open_at_the_end`
- `start_and_end_are_narrowed_to_f32_like_the_source`
- `average_speed_is_equal_weighted_and_order_independent`
- `sample_records_every_point_in_bucket_not_just_the_first`
- `inverted_or_zero_width_interval_records_nothing`
- `hostile_nan_and_infinite_values_do_not_panic`

#### `src/detector_api.rs`

- `get_data_capture_id_list_returns_java_list_text`
- `id_list_parses_to_the_expected_id_set`
- `id_list_output_is_independent_of_xml_insertion_order`
- `empty_network_returns_empty_list_and_reset_keeps_it_empty`
- `dispatch_claims_all_four_detector_commands`
- `dispatch_does_not_claim_other_families_or_unknown_commands`
- `ac1_validation_order_matches_source`
- `ac2_statistical_attributes_validate_interval_lazily`
- `c1_param_parse_errors_use_request_failed_prefix`
- `c1_domain_errors_keep_the_family_prefix`
- `typed_window_sample_matches_protocol_values_and_errors`
- `ac3_average_speed_sentinel_is_minus_one_float`
- `ac4_full_attribute_set_has_exact_keys_values_and_types`
- `ac5_unknown_attribute_reports_with_one_space_after_colon`
- `ac6_window_average_is_weighted_by_vehicle_count`
- `ac7_failure_message_echoes_user_content_verbatim`
- `mc1_mc2_multiple_reports_missing_but_empty_list_yields_empty_object`
- `mc3_multiple_rejects_non_list`
- `mc4_multiple_rejects_non_number_elements`
- `mc5_multiple_normalises_float_ids_to_int_text`
- `ac6_get_all_returns_empty_object`
- `ac7_get_all_has_zero_validation_before_the_loop`
- `degenerate_commands_share_exactly_one_empty_speed_table`

#### `src/geom.rs`

- `forward_path_points_on_single_segment_road`
- `forward_path_points_collects_vertices_then_one_crossing_point`
- `real_network_lane_midpoints_project_back_to_themselves`
- `forward_path_points_rejects_non_positive_distance_and_degenerate_input`
- `segment_longitudinal_radian_follows_the_segment_of_the_position`
- `segment_longitudinal_radian_handles_negative_and_degenerate_positions`
- `lane_polyline_len_is_the_geometric_polyline_length`
- `lane_polyline_len_survives_degenerate_geometry`
- `lane_boundary_distance_of_own_lane_is_half_width`
- `lane_boundary_distance_uses_vehicle_position_and_side_sign`
- `lane_boundary_distance_picks_segment_by_vehicle_position`
- `lane_boundary_distance_rejects_unknown_lane_and_non_finite`
- `project_to_connector_reports_progress_inside_corridor`
- `project_to_connector_clamps_progress_to_corridor_ends`
- `project_to_connector_skips_unresolvable_connectors`
- `connector_endpoint_len_is_straight_line_between_lane_ends`
- `connector_endpoint_len_uses_third_point_branch_at_turnaround`
- `connector_endpoint_len_uses_axis_intersection_at_mid_angle`
- `connector_endpoint_len_falls_back_to_midpoint_on_degenerate_axes`
- `vector_angle_deg_matches_javafx_point2d_angle`
- `project_to_lane_returns_projection_without_clamping_to_declared_length`
- `project_to_lane_boundary_between_lanes_belongs_to_no_lane`
- `project_to_lane_breaks_cross_edge_overlaps_by_distance_then_ids`
- `project_to_lane_rejects_points_outside_network_and_non_finite`
- `project_to_lane_handles_degenerate_geometry_without_panicking`
- `lane_center_offset_places_lane_centers_symmetrically`
- `lane_center_offset_survives_degenerate_roads`
- `java_float_matches_ticket_literals`
- `java_float_keeps_non_finite_readable`
- `java_float_matches_java_round_float_oracle_cases`

#### `src/halt.rs`

- `threshold_speed_itself_is_not_halted`
- `just_below_threshold_is_halted`
- `negative_speed_is_halted`
- `narrowing_to_f32_keeps_the_original_float_value_comparison`
- `nan_speed_is_not_halted`

#### `src/java_number.rs`

- `round_float_uses_f32_arithmetic_and_f32_text`
- `round_float_saturates_at_java_int_max`
- `round_double_matches_java_math_round_long_saturation`
- `round_double_half_values_go_toward_positive_infinity`
- `round_double_is_not_round_float`
- `round_double_saturation_forms_coincide_across_band`
- `float_text_keeps_java_float_to_string_shape`
- `double_text_covers_java_scientific_thresholds_and_nonfinite`

#### `src/lane_api.rs`

- `dispatch_claims_all_six_lane_commands`
- `dispatch_does_not_claim_road_or_unknown_commands`
- `lane_id_list_is_java_list_text`
- `lane_id_list_uses_its_own_prefix`
- `lane_id_list_handles_empty_table_and_float_edge_id`
- `lane_id_list_rejects_bad_edge_ids_without_panicking`
- `fixture_matches_real_lane_counts`
- `lane_length_rounding_uses_long_saturation`
- `speed_limit_one_billion_reads_back_as_214748_36`
- `empty_attributes_yield_empty_object`
- `lane_length_is_geometry_for_all_eleven_lanes`
- `lane_length_differs_from_road_length_attribute`
- `all_seven_lane_attributes_are_present`
- `is_open_is_integer_not_bool`
- `vehicle_type_restriction_is_double_array`
- `vehicle_stats_exclude_transfer_and_use_strict_threshold`
- `empty_lane_reports_minus_one_average_speed`
- `error_strings_match_golden_verbatim`
- `validation_order_is_edge_then_lane_then_attributes`
- `all_lanes_info_is_two_level_nested`
- `all_lanes_info_error_strings`
- `all_lanes_info_attributes_error_is_lazy`
- `write_success_strings_match_golden`
- `write_failure_prefixes_match_golden`
- `writes_validate_edge_before_lane`
- `set_lane_open_accepts_int_and_float_forms`
- `restriction_rejects_non_numeric_elements`
- `writes_round_trip_through_the_overlay`
- `falsify_speed_limit_hostile_values`
- `falsify_is_open_two_means_open`
- `falsify_is_open_fractional_is_rejected`
- `falsify_non_string_attribute_element`
- `falsify_closing_lane_does_not_evict_vehicles`
- `falsify_hostile_params_never_panic`

#### `src/lane_state.rs`

- `empty_overlay_returns_caller_defaults`
- `set_speed_limit_round_trips_and_isolates_lanes`
- `set_open_round_trips_and_isolates_lanes`
- `banned_types_and_is_banned_semantics`
- `speed_limit_stores_hostile_values_verbatim`
- `emergency_defaults_false_and_round_trips`
- `partial_write_keeps_other_fields_on_caller_defaults`
- `hostile_keys_do_not_collide`

#### `src/legacy_api.rs`

- `simulation_speed_and_time_texts_are_locked`
- `get_single_vehicle_info_missing_vehicle_returns_legacy_error`
- `set_rsu_speed_limit_success_submits_target`
- `get_rsu_received_bsms_projects_messages_attributes_and_status`
- `bsm_cursor_is_exclusive_and_next_sequence_holds_when_no_new_messages`

#### `src/lib.rs`

- `mask_comments_blanks_comments_but_keeps_strings_and_offsets`
- `code_only_blanks_comments_and_every_string_literal_form`
- `mask_handles_crlf_and_unterminated_comments_at_eof`

#### `src/main.rs`

- `serve_args_missing_value_is_rejected_for_every_valued_flag`
- `serve_usage_text_is_the_documented_one`
- `serve_args_rejects_invalid_port_values`
- `serve_args_rejects_equals_form_for_every_valued_flag`
- `serve_args_rejects_flag_like_values_for_every_valued_flag`
- `serve_args_keeps_single_dash_values_and_equals_inside_values`
- `serve_args_keeps_defaults_and_accepts_port_zero`

#### `src/network.rs`

- `decodes_base64_and_parses_roads`
- `parse_network_text_accepts_a_base64_string_with_surrounding_whitespace`
- `parse_network_text_accepts_a_plain_xml_string_without_a_file`
- `radio_attrs_from_obu_and_rsu_with_defaults_and_bad_value_fallback`
- `radio_attrs_reject_non_positive_or_non_finite_phy_rate`
- `route_name_attribute_is_preserved_per_road`
- `route_name_defaults_to_empty_when_attribute_absent`
- `pos_within_road_covers_closed_interval_boundaries`
- `pos_within_road_treats_nan_as_outside`
- `parse_connector_records_link_index_and_kind`
- `highm_connectors_expose_link_index_and_kind`
- `signal_phase_records_offset_and_int_duration`
- `connector_and_signal_timing_fall_back_on_missing_or_malformed_values`
- `capture_point_specs_are_parsed_field_by_field`
- `absent_data_capture_points_section_leaves_capture_points_empty`
- `malformed_capture_point_attributes_fall_back_without_panic`
- `capture_point_id_list_is_ascending_and_independent_of_xml_order`
- `real_network_connector_signal_facts_match_sample`
- `node_id_is_parsed_from_the_lane_attribute`
- `every_parsed_lane_has_a_node_id`
- `node_id_is_zero_without_lane_elements`
- `fallback_lanes_do_not_carry_parsed_node_ids`
- `real_network_lane_node_id_set_matches_the_ticket`
- `parsed_road_length_is_the_geom_polyline_length`
- `zero_length_geometry_falls_back_to_attribute_length_with_warning`
- `route_without_polyline_geometry_is_not_admitted`
- `parsed_connector_length_is_endpoint_geometry_not_attribute`
- `degenerate_connector_endpoints_fall_back_to_attribute_with_warning`
- `real_network_connector_lengths_are_geometric`
- `malformed_attribute_in_start_element_fails_fast_with_tag_and_reason`
- `malformed_attribute_in_empty_element_fails_fast_with_tag_and_reason`
- `unclosed_quote_tag_is_still_rejected_as_structural_error`
- `duplicate_attribute_fails_fast_for_start_and_empty_elements`
- `load_network_fails_fast_on_malformed_attribute_in_plain_xml_file`
- `highm_route_and_connector_fragments_parse_and_extract_sampled_fields`
- `highm_route_unquoted_lane_num_and_duplicate_road_no_fail_fast`
- `highm_connector_unquoted_to_edge_and_duplicate_to_edge_fail_fast`
- `bad_numeric_route_attributes_still_fall_back_after_fail_fast`

#### `src/network_doc.rs`

- `save_refuses_document_whose_attribute_has_an_illegal_xml_char`
- `parse_rejects_illegal_char_in_non_editable_nodes`
- `is_legal_xml_char_matches_the_xml_1_0_char_production`
- `save_allows_legal_control_chars_and_non_bmp_text`
- `save_guard_covers_element_name_attr_name_and_injected_comment`
- `is_legal_xml_name_matches_the_xml_1_0_name_production`
- `save_guard_covers_xml_structural_violations`
- `from_text_rejects_duplicate_attributes_at_parse_time`
- `save_guard_rejects_duplicate_attribute_names`
- `rendering_stays_infallible_and_only_saving_refuses`
- `roundtrip_preserves_unknown_elements_attrs_order_comments_and_text`
- `base64_input_is_decoded_and_reencoded_as_base64`
- `attr_and_find_helpers_edit_in_place`
- `malformed_documents_are_rejected`
- `save_to_roundtrips_and_leaves_no_tmp_file`
- `default_network_if_present_roundtrips_in_both_encodings`
- `escapes_special_characters_in_text_and_attrs`

#### `src/network_edit/table_family.rs`

- `xml_attribute_resolves_shared_fields_and_rejects_unknown_names`
- `required_i32_missing_or_bad_is_reported_with_tag_and_attr`
- `optional_f64_missing_defaults_to_zero`
- `optional_f64_non_finite_is_rejected`
- `text_missing_defaults_to_empty_string`
- `row_element_writes_attrs_in_declaration_order`
- `write_attrs_updates_in_place_and_keeps_document_order`
- `text_kind_preserves_surrounding_whitespace_on_read_and_write`
- `section_table_passes_model_context_to_validator`
- `root_last_takes_last_row_and_section_missing_is_empty`

#### `src/network_edit.rs`

- `reads_routes_lanes_and_nmv_views`
- `reads_route_type_id_with_default_zero`
- `updates_only_target_attrs_and_preserves_unknowns`
- `invalid_updates_leave_doc_and_dirty_unchanged`
- `negative_zero_is_rejected_by_finite_non_negative_validators`
- `nmv_add_update_remove_roundtrip_and_empty_section_removal`
- `nmv_validation_rejects_bad_values_without_mutation`
- `route_geometry_update_rewrites_geom_and_length_only`
- `invalid_route_geometry_is_rejected_without_mutation`
- `malformed_geom_attribute_is_reported_when_reading_doc`
- `lane_num_outer_increase_appends_complete_default_lanes`
- `lane_num_outer_decrease_trims_tail_and_restores`
- `lane_num_decrease_is_blocked_by_any_connector_kind`
- `lane_width_update_syncs_route_width_to_lane_sum`
- `node_coords_update_touches_only_xyz_and_preserves_everything_else`
- `node_coords_reject_unknown_node_and_non_finite_without_mutation`
- `duplicate_node_num_is_rejected_when_reading`
- `connector_shape_and_length_match_original_highm_fixture`
- `connector_uturn_branch_uses_quadratic_curve`
- `add_remove_and_rebuild_connectors`
- `rebuild_connectors_updates_shape_after_geometry_change`
- `connector_ref_validation_rejects_out_of_range_lane`
- `lane_decrease_drops_referencing_connectors_but_blocks_on_rd_ramp`
- `inner_lane_modes_remap_connector_lane_numbers`
- `unified_lane_engine_reindexes_inner_connectors_and_updates_width`
- `default_network_if_present_loads_edits_and_saves`
- `save_and_validate_writes_file_under_original_wrapping`
- `legacy_sections_preserve_edit_and_last_row_xml_bytes`
- `car_input_reports_first_invalid_field_in_read_order`
- `reads_car_input_capture_point_and_signal_timing_views`
- `updates_new_tables_preserving_nested_vehicle_properties_and_unknown_attrs`
- `adds_and_removes_new_tables_creating_and_dropping_sections`
- `rejects_invalid_values_for_new_tables_without_side_effects`
- `saved_new_tables_roundtrip_and_load_network_sees_car_input`
- `imports_real_original_timing_xml_and_round_trips`
- `signal_timing_xml_escapes_and_round_trips_special_characters`
- `signal_timing_xml_import_accepts_base64_and_full_network_and_preserves_other_sections`
- `signal_timing_xml_import_rejects_invalid_inputs_without_side_effects`
- `real_four_parent_sample_with_raw_volume_over_100_stays_editable`
- `reads_car_routes_and_static_car_routes_and_preserves_unknowns_on_update`
- `car_route_crud_roundtrip_cascades_parent_number_and_preserves_unknown_section`
- `invalid_car_route_and_static_route_updates_leave_state_unchanged`
- `default_network_car_routes_if_present_load_and_save_roundtrip`
- `duplicate_car_routes_section_is_rejected_at_parse_time`
- `table_family_car_routes_preserve_saved_xml_bytes`
- `car_route_missing_static_number_and_allcar_type_parse_and_update_writes_it`
- `car_route_parent_renumber_cascade_and_same_number_keeps_missing_attr`
- `car_route_bounds_and_missing_document_errors_return_exact_strings_without_side_effects`
- `car_route_validator_first_error_order_and_parent_remove_syncs_view`
- `rsu_and_nmv_saved_xml_matches_pre_migration_bytes`
- `rsu_add_after_invalid_row_counts_only_same_named_elements`
- `nmv_update_checks_route_after_fields_and_preserves_both_views_on_failure`
- `rsu_view_update_add_remove_and_unknown_attrs_are_preserved`
- `rsu_reads_absent_and_falls_back_like_the_network_parser`
- `rsu_read_eligibility_matches_simulation_loader`
- `rsu_mixed_children_update_targets_last_valid_even_before_invalid_tail`
- `rsu_mixed_children_remove_and_readd_preserve_non_rows`
- `rsu_multiple_elements_edit_last_valid_and_preserve_unknown_children`
- `transect_and_greenbelt_preserve_saved_xml_bytes`
- `greenbelt_view_update_add_remove_and_validation`
- `greenbelt_reads_missing_section_and_rejects_bad_attrs`
- `transect_view_update_add_remove_and_validation`
- `transect_reads_missing_section_defaults_and_rejects_bad_attrs`
- `queue_counter_view_update_add_remove_and_validation`
- `queue_counter_reads_missing_section_defaults_and_rejects_bad_attrs`
- `expected_speed_view_update_add_remove_and_validation`
- `expected_speed_reads_missing_section_defaults_and_rejects_bad_attrs`
- `queue_counter_remove_second_row_keeps_first_and_unknown_children`
- `expected_speed_remove_second_row_keeps_first_and_unknown_children`
- `queue_and_expected_speed_add_validate_against_model_context`
- `ped_area_and_input_view_update_add_remove_and_validation`
- `ped_infos_missing_sections_defaults_and_empty_removal`
- `zebra_crossing_view_update_add_remove_and_validation`
- `zebra_crossing_reads_missing_section_defaults_and_rejects_bad_attrs`
- `trunk_line_view_update_add_remove_and_validation`
- `trunk_line_reads_missing_and_rejects_bad_attrs`
- `remove_trunk_line_keeps_document_when_reread_fails`
- `duplicate_known_table_sections_are_rejected`
- `update_drone_route_validates_only_changed_fields`
- `drone_routes_view_update_add_remove_and_validation`
- `drone_routes_reads_missing_section_defaults_and_rejects_bad_attrs`
- `save_refuses_preexisting_illegal_char_until_the_field_is_fixed`
- `table_family_declarations_pin_attr_schema`
- `table_family_pilot_preserves_saved_xml_bytes`
- `table_family_extended_pilot_preserves_saved_xml_bytes`
- `drone_route_mixed_children_follow_matching_ordinals`
- `drone_route_writes_fail_before_mutating_document_or_view`
- `highm_saved_xml_matches_frozen_pre_migration_baseline`
- `table_family_nested_families_preserve_saved_xml_bytes`
- `ped_area_removal_guard_blocks_referenced_area_without_side_effects`
- `nested_sections_keep_unknown_children_and_cleanup_layer_by_layer`
- `nested_families_remove_non_first_row_updates_view_doc_and_reread`
- `nested_families_index_same_name_ordinal_not_physical_position`
- `nested_families_add_validation_uses_declared_context`

#### `src/nmv_api.rs`

- `nmv_commands_are_all_claimed`
- `dispatch_does_not_claim_other_families_or_unknown_commands`
- `nmv_commands_always_report_unbound`
- `nmv_get_single_validation_order`
- `nmv_add_validation_order`
- `nmv_move_and_remove_validation_order`
- `nmv_snake_case_aliases`
- `all_id_commands_share_one_missing_id_response`
- `nmv_id_list_zero_param_validation`
- `nmv_bound_commands_success_and_error_paths`
- `first_present_falls_back_only_when_primary_null`
- `int_value_truncates_and_saturates_like_java`
- `helper_shape_strings_are_distinct`
- `nmv_attributes_explicit_null_is_missing_at_socket_layer`
- `nmv_bound_write_commands_keep_outer_validation_before_id_parse`

#### `src/nmv_path.rs`

- `builds_curve_and_next_straight_for_rd_connector`
- `straight_rd_connector_skips_curve_without_panicking`
- `route_target_tracks_lane_offset_and_curve_tangent`
- `forces_include_self_propulsion_repulsion_and_wall`
- `external_add_move_remove_queue_order_is_in_runtime_tests`

#### `src/nmv_runtime.rs`

- `empty_inputs_do_not_bind`
- `schedule_matches_original_formula_and_edge_cases`
- `update_spawns_with_type_distribution_terminal_and_determinism`
- `cross_road_path_advances_curve_and_reaches_end`
- `external_commands_apply_immediately_and_match_socket_contract`
- `reset_restores_time_agents_and_rng`
- `xml_parser_reads_nmv_inputs_section`

#### `src/obstacle.rs`

- `vertex_count_is_in_6_to_13_and_varies`
- `vertex_angles_are_exactly_two_pi_over_n`
- `radius_within_0_7_to_1_3_of_size`
- `radius_scale_follows_size_linearly`
- `absolute_points_are_local_plus_center`
- `same_seed_produces_bit_identical_polygon`
- `different_draw_index_produces_different_polygon`
- `first_polygon_matches_the_fixed_seed_reference_sequence`
- `id_is_always_rock_0`
- `type_is_always_luoshi`
- `view_returns_the_latest_rock_for_the_same_id`

#### `src/obstacle_api.rs`

- `add_rock_returns_success_string`
- `missing_size_is_request_failure`
- `non_numeric_size_is_request_failure`
- `missing_x_is_request_failure`
- `missing_y_is_request_failure`
- `string_number_is_rejected_as_type_error`
- `nan_and_infinite_are_rejected_as_type_errors`
- `missing_type_is_request_failure`
- `non_string_type_is_request_failure`
- `collapse_type_reports_not_implemented`
- `unknown_type_reports_type_name_with_space_after_colon`
- `hostile_params_never_panic_and_connection_survives`
- `type_checked_before_size`
- `outer_parses_precede_family_errors`
- `outer_parses_precede_unknown_type_error`
- `f32_narrowing_changes_the_stored_value`
- `center_point_is_stored_verbatim_without_projection`
- `dispatch_claims_add_obstacle_only`
- `reset_clears_obstacles`
- `obstacle_rng_resets_with_simulator`
- `protocol_writes_constant_id_and_type_regardless_of_input`
- `large_coordinate_uses_round_double_not_round_float`
- `center_point_narrows_to_f32_before_readback`
- `two_rocks_grow_list_but_share_one_map_key`
- `second_rock_overwrites_first_in_map`
- `empty_list_skips_unknown_attribute_check`
- `unknown_attribute_errors_when_obstacle_exists`
- `attributes_shape_checked_even_when_list_empty`
- `empty_attributes_with_obstacles_yields_empty_inner_map`
- `read_three_attributes_returns_all_three_keys`
- `obstacle_type_is_luoshi_verbatim`
- `center_point_is_input_unchanged`
- `points_count_matches_vertex_count_and_are_pairs`
- `read_twice_is_bit_identical`
- `attributes_missing_key_is_not_list`
- `attributes_non_string_element_rejected`
- `attributes_non_string_precheck_precedes_unknown_attribute`
- `reset_makes_the_read_side_return_empty_object`
- `reset_restores_shape_sequence_on_the_read_side`
- `dispatch_claims_all_two_obstacle_commands`
- `obstacle_family_entry_appears_exactly_once_this_file`
- `duplicate_attributes_are_idempotent`
- `empty_attribute_name_is_reported_as_unknown`
- `unknown_attribute_before_known_is_reported_first`

#### `src/people.rs`

- `push_add_pends_until_process_pending`
- `has_id_ignores_pending_and_landing_keeps_duplicates`
- `landing_preserves_insertion_order`
- `push_move_pends_until_process_pending`
- `removals_land_before_moves_so_moves_hit_the_survivor`
- `adds_land_before_removals_in_same_window`

#### `src/people_api.rs`

- `add_people_xy_returns_success_and_pends`
- `duplicate_after_landing_reports_exists`
- `same_window_double_add_enqueues_both`
- `outer_parse_errors_use_request_failed_prefix`
- `people_type_id_rejects_double_to_string_scientific_notation`
- `parse_order_is_id_then_type_then_coords`
- `non_integer_people_id_is_early_failure`
- `move_returns_success_and_applies_after_step`
- `move_missing_person_reports_spaces_and_raw_id`
- `remove_returns_success_and_string_dedupes`
- `remove_missing_person_reports_cannot_remove`
- `move_then_remove_in_same_window_moves_are_skipped`
- `remove_then_add_in_same_window_add_reports_exists`
- `add_then_move_in_same_window_move_reports_missing`
- `move_sets_velocity_with_java_trig`
- `reset_clears_table_and_all_pending`
- `move_and_remove_parse_order`
- `dispatch_claims_all_three_people_write_commands`
- `get_people_id_list_returns_java_list_text`
- `pending_boundary_add_then_list`
- `four_attributes_use_round_double_and_f32_narrowing`
- `angle_is_recovered_by_atan2_and_wraps`
- `segment1_precedes_shape_checks`
- `attributes_shape_and_precheck`
- `unknown_attribute_reports_one_space_after_colon`
- `dispatch_claims_all_five_people_commands`

#### `src/proto_util.rs`

- `java_list_matches_java_arraylist_to_string`
- `int_param_matches_java_parse_int_surface`
- `int_param_accepts_only_below_1e7_like_java_parse_int`
- `java_int_value_truncates_and_saturates_like_java`
- `string_list_pre_checks_all_elements`
- `int_list_converts_numbers_via_java_int_value`
- `finite_f32_param_narrows_at_1e6`
- `java_double_text_keeps_java_double_to_string_shape`
- `java_number_text_entries_are_not_interchangeable`
- `java_number_text_non_finite_forms`

#### `src/protocol.rs`

- `family_all_lists_every_variant_exactly_once`
- `all_match_arm_lists_every_variant_not_wildcard`
- `detector_family_entry_appears_exactly_once_in_this_file`
- `obstacle_family_entry_appears_exactly_once_in_this_file`
- `people_family_entry_appears_exactly_once_this_file`
- `nmv_family_entry_appears_exactly_once_this_file`
- `family_command_tables_cover_68_commands_grouped_by_family`
- `family_command_tables_have_no_duplicate_command_names`
- `every_command_name_is_claimed_by_exactly_one_family`
- `dispatch_uses_family_tables_and_has_no_or_else_chain`
- `or_else_chain_scan_ignores_comments_and_strings_but_catches_code`
- `result_family_entry_appears_exactly_once_this_file`
- `every_protocol_failure_prefix_is_registered_and_verbatim`
- `every_family_prefix_table_matches_its_constant`
- `no_production_failure_literal_outside_prefix_declarations`

#### `src/queue_stat.rs`

- `queue_rows_only_cover_signalized_lanes_and_render_float_text`
- `queue_rows_are_one_per_lane_per_step_in_ascending_order`
- `queue_length_ignores_vehicles_at_or_above_the_speed_threshold`
- `queue_length_uses_the_geometric_lane_length_not_the_xml_attribute`
- `queue_length_excludes_vehicles_in_the_connector_phase`
- `queue_columns_use_float_text_for_time_and_length`
- `queue_aggregation_survives_degenerate_lanes_and_threshold_edges`
- `queue_ignores_nan_speed_vehicles`
- `real_network_queue_rows_cover_exactly_nine_lanes`

#### `src/result.rs`

- `headers_are_the_verbatim_source_text`
- `both_files_are_exactly_header_plus_crlf`
- `recorder_accumulates_then_clear_empties_both_tables`
- `queue_rows_view_reads_typed_rows_without_csv_roundtrip`
- `trajectory_row_is_the_probed_original_line_verbatim`
- `integral_sim_time_and_speed_keep_a_single_dot_zero`
- `trajectory_rows_are_grouped_by_vehicle_id_lexicographically`
- `trajectory_groups_are_keyed_by_vehicle_id_in_lexicographic_order`
- `record_step_samples_every_vehicle_once_per_call`
- `record_step_row_columns_follow_the_probed_semantics`
- `record_step_without_vehicles_produces_no_samples`
- `record_step_survives_missing_road_and_non_finite_position`

#### `src/result_api.rs`

- `one_call_creates_exactly_two_correctly_named_non_empty_files`
- `on_disk_bytes_are_header_plus_crlf_for_both_files`
- `two_calls_produce_four_distinct_names_and_never_overwrite`
- `client_params_never_change_where_files_land`
- `unwritable_target_still_returns_success_and_recovers_afterwards`
- `create_failure_still_returns_success_and_writes_no_queue_file`
- `write_failure_still_returns_success_and_leaves_an_empty_file`
- `write_path_contains_no_panicking_error_handling`
- `temp_dir_drop_reports_cleanup_failure`
- `family_claims_exactly_show_simulation_result`
- `no_samples_means_no_trajectory_file_but_queue_is_always_written`
- `should_write_gates_queue_always_and_trajectory_by_rows`
- `name_collision_bumps_the_millisecond_until_free`
- `default_result_dir_is_the_hardcoded_windows_path`
- `resolve_result_dir_uses_override_or_production_default`

#### `src/result_stats.rs`

- `phase_capacity_matches_saturation_flow_and_chart_filter`
- `lane_utilization_factor_replicates_unreachable_chain_source_fact`
- `stop_delay_and_exit_index_follow_step_semantics`
- `cycle_buckets_and_csv_texts_match_source_format`
- `clear_empties_every_stat_table`
- `recorder_clear_resets_stats_and_step_records_them`

#### `src/road_api.rs`

- `edge_id_list_is_java_list_text_verbatim`
- `edge_id_list_empty_network_is_exactly_empty_brackets`
- `edge_id_list_is_sorted_ascending_regardless_of_insertion_order`
- `edge_id_list_ignores_extra_params`
- `single_edge_info_empty_attributes_yields_empty_object`
- `single_edge_info_attribute_errors_verbatim`
- `single_edge_info_checks_all_strings_before_whitelist`
- `single_edge_info_missing_edge_precedes_attribute_errors`
- `single_edge_info_bad_edge_id_is_request_level_error`
- `single_edge_info_accepts_integral_float_edge_id`
- `name_is_empty_string_verbatim`
- `name_is_passthrough_of_route_name_attribute`
- `name_is_per_edge_in_multiple_and_all_queries`
- `name_with_json_metacharacters_stays_valid_and_verbatim`
- `name_edge_values_are_not_trimmed_or_dropped`
- `lane_number_is_lane_table_size`
- `lane_number_prefers_lane_table_over_lane_num_attr`
- `lane_number_is_lane_table_size_with_fixture_fallback`
- `halting_number_is_strictly_less_than_threshold`
- `vehicle_number_excludes_connector_phase_and_other_edges`
- `vehicle_average_speed_without_cars_is_minus_one`
- `vehicle_average_speed_is_mean_and_uses_float_shortest_form`
- `time_series_attrs_shape_matches_golden`
- `time_average_speed_without_cars_is_zero_not_minus_one`
- `time_series_attrs_are_empty_objects_when_no_data`
- `time_series_values_use_int_saturating_rounding`
- `falsify_extreme_bucket_keys_do_not_panic`
- `multiple_edges_missing_id_fails_whole_command`
- `multiple_edges_missing_ids_keep_request_order`
- `multiple_edges_all_present_returns_each_requested_attr`
- `multiple_edges_rejects_bad_edge_id_list`
- `multiple_edges_accepts_integral_and_truncates_fractional_numbers`
- `multiple_edges_saturates_huge_edge_id_like_java`
- `lane_and_vehicle_int_list_still_reject_fractional_values`
- `falsify_empty_edge_id_list_never_errors`
- `multiple_edges_attribute_error_wins_over_missing_id`
- `dispatch_claims_exactly_the_four_road_commands`
- `single_edge_info_all_nine_attrs`
- `falsify_attributes_null_and_null_element`
- `falsify_bad_edge_id_is_an_error_string`
- `falsify_weird_attribute_names_still_report_unknown`
- `all_edges_info_returns_every_edge`
- `all_edges_info_requires_attribute_list`
- `all_edges_info_empty_network_is_empty_object`
- `read_commands_do_not_mutate_state`
- `float_attr_saturates_at_java_int_max_not_long_max`
- `float_round_matches_java_math_round_semantics`
- `float_round_uses_f64_addition_in_precision_band`
- `bucket_key_format_is_stable_across_precision_fix`

#### `src/server.rs`

- `set_rsu_speed_limit_validates_parameters_and_rsu`
- `bsm_unknown_rsu_id_reports_original_error`
- `bsm_cursor_beyond_last_sequence_reports_invalid_cursor`
- `bsm_attribute_validation_and_empty_buffer_fields`
- `server_routes_signal_command_to_signal_api`
- `server_routes_road_and_lane_commands_to_their_modules`
- `response_newlines_do_not_break_framing`
- `oversized_request_line_disconnects_and_service_keeps_accepting`
- `idle_client_is_disconnected_by_read_timeout_without_failing_the_server`
- `well_formed_request_still_gets_its_exact_bytes_over_the_socket`
- `line_limit_boundary_accepts_exactly_at_limit_and_rejects_one_byte_more`
- `line_framing_reads_chunked_lines_and_refills_buffer`
- `line_framing_enforces_limit_at_exact_boundary`
- `line_framing_handles_partial_eof_and_invalid_utf8`
- `line_framing_distinguishes_idle_timeout_line_deadline_and_early_timer`
- `slow_segmented_request_exceeding_line_deadline_disconnects_and_service_recovers`
- `segmented_request_within_line_deadline_gets_exact_response`
- `line_deadline_resets_for_each_request_on_long_connection`
- `idle_half_line_is_disconnected_by_line_deadline_without_failing_the_server`
- `idle_before_first_byte_is_disconnected_by_read_timeout_not_line_deadline`
- `partial_request_without_newline_at_eof_is_still_processed`
- `invalid_utf8_request_line_disconnects_and_server_keeps_accepting`
- `blank_lines_are_skipped_without_response`
- `frame_response_is_exactly_one_line`
- `server_routes_detector_command_to_detector_api`
- `server_routes_obstacle_command_to_obstacle_api`
- `server_start_clears_obstacles`
- `server_routes_people_command_to_people_api`
- `server_start_clears_people`
- `server_simulation_restart_clears_people`
- `server_routes_nmv_command_to_nmv_api`
- `every_table_command_is_claimed_by_exactly_one_family`
- `every_table_command_is_dispatchable_and_unknown_commands_fall_back`
- `legacy_commands_are_registered_in_table_and_the_total_is_68`
- `vehicle_family_claim_set_has_23_commands_and_all_are_dispatchable`
- `server_routes_result_command_to_result_api`
- `client_params_never_change_where_result_files_land`
- `server_start_clears_result_recorder`
- `server_simulation_restart_clears_result_recorder`
- `trajectory_file_has_one_row_per_vehicle_per_step`
- `trajectory_groups_are_lexicographic_by_vehicle_id`
- `every_step_is_recorded_without_any_command_call`
- `trajectory_columns_match_the_current_vehicle_state`
- `start_clears_trajectory_samples_between_rounds`
- `empty_scene_does_not_create_a_trajectory_file`
- `vehicle_id_with_newline_or_comma_does_not_break_the_command`
- `req_log_path_is_cwd_relative_not_hardcoded`
- `serve_wires_result_dir_through_resolve_result_dir`
- `inc_serve_rejects_invalid_dt_before_touching_the_network`

#### `src/server_state.rs`

- `reset_round_clears_sim_and_recorder`
- `step_and_record_advances_sim_once`

#### `src/signal.rs`

- `build_intersection_from_real_network`
- `all_six_connectors_are_green_on_default_network`
- `semantic_readers_keep_phase_and_link_order`
- `state_chars_map_by_one_based_link_index`
- `remaining_green_time_equals_phase_time_minus_clock`
- `remaining_green_time_adds_next_phase_when_next_green`
- `remaining_green_time_saturates_on_huge_duration`
- `remaining_green_time_none_for_unknown_node`
- `state_shorter_than_link_index_degrades_with_warning`
- `broken_phase_chain_degrades_without_panic`
- `open_phase_ring_without_return_degrades_without_hang`
- `phase_key_must_equal_phase_no`
- `nonzero_offset_is_stored_with_warning_and_not_aligned`
- `node_without_timings_has_empty_phases_and_no_lights`
- `unrecognized_state_char_is_none_with_warning`
- `phase_change_flips_on_the_tick_that_reaches_phase_time`
- `phase_change_refreshes_now_light_from_the_new_phase`
- `phase_change_wraps_now_cycle_time_to_one`
- `phase_change_skips_intersections_without_timings`
- `rebuild_from_net_matches_xml_config`
- `apply_state_does_not_refresh_now_light_until_next_tick`
- `apply_state_checks_length_before_chars`
- `overshot_clock_survives_many_ticks_without_panic`
- `nonpositive_link_index_is_never_mapped`
- `apply_state_rebuilds_all_link_indices_not_just_old_keys`
- `apply_state_counts_chars_not_bytes`
- `rejected_writes_leave_state_untouched`
- `phase_change_equality_mutation_is_killed_by_now_cycle_time_overshoot`
- `apply_duration_preserves_cycle_clock`
- `apply_duration_shift_formula_is_source_faithful`
- `apply_duration_does_not_hang_on_broken_chain`
- `apply_duration_hangs_without_step_guard`
- `apply_duration_rolls_back_duration_when_chain_broken`
- `apply_duration_keeps_lights`
- `apply_duration_huge_duration_does_not_overflow`
- `apply_duration_rebuilds_phase_time_and_cycle`
- `apply_phase_moves_clock_to_exact_phase_start`
- `real_network_build_matches_embedded_facts`
- `signal_table_builds_from_an_inline_network_text_string`
- `ring_order_classifies_four_outcomes`
- `ring_times_accumulates_end_times_with_floor_at_zero`
- `build_warnings_distinguish_three_ring_breaks`
- `apply_duration_rejects_all_three_ring_breaks_with_zero_state_change`
- `broken_chain_reports_command_phase_not_break_site`
- `apply_duration_on_empty_phases_returns_no_phase`

#### `src/signal_api.rs`

- `id_list_is_all_nodes_not_only_tl`
- `id_list_is_java_list_text_not_json`
- `id_list_empty_network_returns_empty_brackets`
- `dispatch_claims_only_signal_commands`
- `id_list_ignores_extra_or_invalid_params`
- `single_info_all_attrs_matches_original`
- `single_info_partial_attrs_returns_only_requested`
- `is_cycle_point_is_computed_not_constant_zero`
- `single_info_rejects_missing_attributes`
- `single_info_rejects_non_string_attr`
- `single_info_rejects_non_string_before_unknown_in_mixed_attribute_list`
- `single_info_rejects_unknown_attribute`
- `single_info_unknown_intersection`
- `single_info_rejects_bad_traffic_light_id`
- `multiple_info_two_ids_matches_original`
- `multiple_info_truncates_fractional_traffic_light_id_like_java`
- `multiple_info_skips_missing_ids`
- `multiple_info_rejects_non_list_and_non_numeric`
- `multiple_info_attr_error_fails_whole_command`
- `all_info_requires_attribute_list`
- `all_info_returns_every_intersection`
- `multi_and_all_survive_hostile_input`
- `err_message_colon_asymmetry_matches_original`
- `phase_not_found_messages`
- `set_phase_state_validates_length_then_chars`
- `write_commands_return_success_strings_verbatim`
- `set_current_phase_updates_read_surface_immediately`
- `set_phase_state_takes_effect_on_next_tick`
- `write_commands_do_not_touch_vehicles`
- `write_commands_survive_hostile_params`
- `write_commands_accept_integral_floats`
- `set_phase_duration_rejects_non_positive`
- `set_phase_duration_error_messages`
- `set_phase_duration_rebuilds_cycle`
- `set_phase_duration_preserves_cycle_clock`
- `set_phase_duration_does_not_hang_on_broken_chain`
- `set_phase_duration_keeps_lights`
- `set_phase_duration_survives_hostile_params`
- `signal_prefixes_are_locked_verbatim`

#### `src/sim/demand.rs`

- `early_return_paths_do_not_consume_a_draw`
- `weighted_sampling_draws_once_per_call_and_follows_the_buckets`
- `negative_ratios_do_not_shrink_the_sampling_total`
- `negative_ratio_does_not_shrink_the_accumulator`
- `tie_at_bucket_boundary_belongs_to_the_earlier_type`

#### `src/sim/lane_change.rs`

- `gain_choice_prefers_larger_threshold_margin_when_both_sides_legal_and_safe`
- `gain_choice_falls_back_to_willing_side_when_both_sides_legal_but_unsafe`
- `gain_choice_reports_dir_not_allowed_when_willing_side_is_the_blocked_one`
- `gain_choice_reports_both_directions_blocked_when_neither_side_is_legal`
- `gain_choice_picks_the_sole_legal_side_when_it_is_also_willing`
- `pick_lane_candidate_prefers_reaching_lane_over_crowded_one`
- `pick_lane_candidate_picks_fewer_vehicles_when_priority_ties`
- `pick_lane_candidate_keeps_first_seen_on_full_tie`
- `pick_lane_candidate_tie_break_semantics_stay_distinct`
- `pick_lane_candidate_returns_none_for_empty_candidates`
- `first_seen_candidates_carry_no_vehicle_count`
- `fewer_vehicles_treats_unknown_count_as_most_crowded`
- `leftmost_lane_has_no_left_direction`
- `rightmost_lane_has_no_right_direction`
- `middle_lane_has_both_directions`
- `solid_line_at_position_blocks_only_that_side`
- `solid_line_within_lookahead_blocks_even_when_position_is_clear`
- `solid_line_behind_position_does_not_block`
- `road_length_bound_none_falls_back_to_solid_line_semantics`
- `road_length_bound_blocks_both_directions_outside_road`
- `single_lane_road_disables_both_directions`
- `solid_directions_ignore_road_bound_while_final_directions_apply_it`
- `road_bound_field_requires_an_actually_vetoed_direction`
- `line_bound_off_leaves_final_directions_equal_to_solid`
- `accel_escape_moves_away_from_occupied_right_acceleration_lane`
- `accel_escape_moves_away_from_occupied_left_acceleration_lane`
- `accel_escape_checks_left_neighbour_first_when_both_sides_occupied`
- `accel_escape_does_not_trigger_without_occupied_acceleration_lane`

#### `src/sim/protocol.rs`

- `protocol_rsu_active_matches_enabled_name_only`

#### `src/sim/stats.rs`

- `types_resolve_through_the_sim_reexport`
- `debug_field_order_starts_with_the_first_listed_field`
- `edge_stat_averages_are_none_without_samples`
- `add_assign_touches_every_field`

#### `src/sim/tests/capture_points.rs`

- `ac1_passing_vehicle_is_counted_at_the_capture_point`
- `c4_same_second_average_uses_this_step_speed_per_vehicle`
- `ac2_reset_zeroes_samples_but_keeps_current_points`
- `ac3_one_step_across_two_points_records_both`
- `has_moved_reports_nan_as_not_moved`
- `ac4_step_below_guard_produces_no_sample`
- `ac5_crossing_node_samples_up_to_road_end_only`
- `ac3_exit_step_samples_up_to_road_end`
- `ac4_landing_step_samples_overflow_on_downstream_edge`
- `ac6_reset_equals_freshly_constructed_simulator`
- `ac7_network_without_points_keeps_table_empty_throughout`

#### `src/sim/tests/chain.rs`

- `chain_cap_conn_admission_gates_on_entry_clear_reach_and_connector_tail`
- `chain_cap_lc_yield_returns_cap_and_counts_only_when_binding`
- `chain_cap_lookahead_reads_downstream_lane_only_when_enabled`
- `chain_call_from_update_vehicles_applies_conn_admission_cap`

#### `src/sim/tests/config.rs`

- `env_flag_tristate_semantics`
- `env_flag_default_on_tristate_semantics`
- `env_switches_wire_to_correct_polarity`
- `env_switch_lists_match_from_lookup_and_field_map_bidirectionally`
- `spawn_hold_steps_lookup_lands_on_pinned_endpoints`
- `inc_dt_must_be_a_positive_finite_number`
- `inc_dt_upper_bound_is_strictly_below_one_second`
- `inc_dt_arg_is_parsed_and_validated_in_one_step`
- `inc_port_arg_rejects_unparseable_and_out_of_range_values`
- `parse_seed_accepts_decimal_hex_and_rejects_garbage`
- `seed_config_tristate_semantics`
- `demand_seed_reproduces_buckets_independently`

#### `src/sim/tests/demand.rs`

- `safe_init_speed_matches_java_reference_pointwise`
- `init_gap_consistent_switch_is_wired`
- `safe_init_speed_is_monotone_in_gap_and_leader_speed`
- `internal_id_generation_skips_ids_taken_by_external_vehicles`

#### `src/sim/tests/halt_counter.rs`

- `diagnostic_halt_counters_use_the_predicate_caliber`

#### `src/sim/tests/history.rs`

- `history_record_birth_entrance_count_only_with_timestamp`
- `history_record_vehicle_samples_use_explicit_ids_slice`

#### `src/sim/tests/lane_change.rs`

- `account_lc_no_target_keeps_public_identity`
- `classify_forced_lc_matches_source_semantics`
- `no_final_target_leaves_mandatory_decision_untouched`
- `final_target_lane_hook_moves_one_neighbour_per_step`
- `final_target_lane_survives_edge_change`
- `arrived_target_suppresses_lane_change`
- `blocked_target_keeps_mandatory_without_changing_side`
- `esc_prob_drop_stays_zero_when_escape_switch_is_off`
- `esc_prob_drop_ignores_non_escape_probability_drops`
- `esc_prob_drop_counts_escape_attempts_discarded_by_probability_gate`
- `esc_start_and_prob_drop_are_disjoint`

#### `src/sim/tests/motion.rs`

- `motion_road_phase_advance_sets_speed_accel_distance_and_position`
- `motion_cross_node_enters_connector_phase_with_negative_position`
- `motion_one_step_landing_sets_entrance_time_and_exit_removes_vehicle`

#### `src/sim/tests/routing.rs`

- `route_between_prefers_fewest_hops_and_is_deterministic`
- `route_between_handles_degenerate_nets_without_panic`
- `refresh_route_applies_only_when_plan_hits_current_edge`
- `route_edge_distinguishes_planned_minus_one_from_exhausted`
- `route_plan_takes_effect_on_edge_entry_and_survives_plan_exhaustion`
- `plan_with_unknown_edges_never_fires`
- `route_on_edge_entry_seam_keeps_trim_plan_and_exhaustion_semantics`

#### `src/sim/tests/vehicle.rs`

- `pedestrian_stop_hold_counts_old_speed_and_releases_at_ten`
- `pedestrian_stop_hold_is_step_based_and_saturates_safely`
- `next_pedestrian_stop_hold_matches_stateful_helper`
- `pedestrian_stop_hold_overrides_free_flow_then_releases_on_tenth_frame`
- `pedestrian_stop_hold_does_not_intercept_controlled_or_frozen_vehicles`
- `pedestrian_stop_hold_runs_during_natural_spawn_hold`
- `spawn_hold_steps_hold_naturally_spawned_speed`
- `spawn_hold_limits_acceleration_but_allows_braking`

#### `src/sim/tests/zipper.rs`

- `zip_release_frames_config_tristate_semantics`
- `zip_release_off_still_caps_to_zero`
- `zip_release_after_n_frames_with_moving_partner`
- `zip_release_keeps_capping_when_partner_is_stopped`
- `zip_release_requires_reaching_n_frames`
- `zipper_ignores_red_connectors`
- `zipper_keeps_all_when_green`
- `zipper_skips_when_filter_leaves_one`
- `zipper_ignores_red_connector_vehicles`
- `conn_leader_same_conn_hides_the_other_connector`
- `zipper_inert_on_default_network`
- `conn_index_matches_linear_scan_on_real_network`
- `conn_index_first_wins_on_duplicate_quadruple`
- `zipper_gate_filter_is_safe_on_unmapped_lights`
- `zipper_prunes_every_non_green_and_survives_all_red`

#### `src/sim/tests.rs`

- `connector_position_extrapolates_upstream`
- `landing_on_connector_endpoint_overlaps_conn_length`
- `lane_offset_is_consistent_between_interpolate_and_extrapolate`
- `degenerate_geometry_falls_back_to_first_point`
- `interpolate_follows_per_segment_normal_on_multi_segment_road`
- `interpolate_uses_true_last_segment_when_tail_vertex_reappears_mid_polyline`
- `interpolate_skips_zero_length_segments_and_handles_empty_geometry`
- `new_simulator_has_inert_extensions`
- `set_inject_speed_writes_next_frame_speed`
- `set_final_target_lane_writes_and_accepts_none`
- `set_route_plan_writes_plan_and_preserves_route_edge`
- `set_route_edge_writes_three_states`
- `freeze_is_idempotent_and_keeps_speed`
- `reset_gives_round_two_the_same_trajectory_as_a_fresh_sim`
- `write_methods_are_order_independent`
- `reset_clears_extensions`
- `reset_leaves_no_command_written_state_for_next_round`
- `step_clears_departed_tick`
- `veh_stats_records_entrance_and_sample`
- `arrived_tick_only_on_exit`
- `interpolate_uses_geom_lane_center_offset`
- `controlled_vehicle_ignores_target_lane_for_one_step`
- `frozen_vehicle_keeps_position_and_speed`
- `frozen_vehicle_applies_injected_speed_without_moving`
- `unfrozen_vehicle_with_injection_still_moves`
- `veh_stats_samples_once_per_step`
- `lane_speed_cap_matches_type_cap_at_default`
- `lane_speed_cap_reads_overlay_after_set_speed_limit`
- `lane_speed_cap_overlay_respects_type_cap`
- `follow_lane_cap_switch_caps_follow_branch_only`
- `free_flow_speed_is_capped_by_overlay_limit`
- `injected_vehicle_keeps_initial_speed_for_four_steps`
- `naturally_spawned_vehicle_holds_four_steps_from_step_one`
- `injected_vehicles_hold_speed_independently`
- `reinjected_vehicle_restarts_hold_counter`
- `lc_lane_width_switch_uses_lane_width_not_road_width`
- `lc_reset_hop_clears_gains_only_on_connection_hops`
- `sim_stats_field_names_and_order_match_pre_macro_declaration`
- `add_assign_is_equivalent_to_hand_written_fieldwise_sum`
- `merge_stats_accumulates_like_add_assign`
- `krauss_stop_speed_reproduces_documented_gap10_solution`
- `krauss_follow_speed_at_rest_uses_closed_form_over_gap_minus_min_gap`
- `krauss_follow_speed_emergency_branch_clamps_to_max_decel`
- `krauss_follow_speed_boundaries_stay_finite_and_non_negative`
- `lc_probability_normal_branch_matches_source_closed_form`
- `lc_probability_with_zero_gap2pred_skips_division_and_stays_finite`
- `lc_probability_exp_overflow_saturates_without_nan`
- `lc_probability_floor_clamps_small_probability_to_half`
- `is_safe_for_target_uses_source_max_decel_owner_per_branch`
- `conn_progress_maps_negative_position_to_clamped_progress`
- `conn_progress_survives_malformed_connector_length`
- `conn_progress_round_trips_within_connector`
- `zipper_constraints_order_by_remaining_distance_to_merge_point`
- `zipper_constraints_tie_breaks_by_id_not_hashmap_order`
- `phase_flips_on_21st_whole_second_tick`
- `non_default_dt_clock_accumulates_and_ticks_whole_seconds`
- `new_simulator_builds_signal_table`
- `phase_cycle_wraps_at_cycle_time`
- `duration_unit_is_sim_seconds_not_steps`
- `reset_rebuilds_signal_table`
- `phase_change_is_inert_on_default_network`
- `gating_stops_at_len_minus_5_5_when_red`
- `gating_blocks_crossing_when_red`
- `gating_releases_when_green`
- `gating_is_inert_when_all_green`
- `gating_skips_connector_vehicles_and_non_leaders`
- `green_light_lookahead_only_when_under_3s`
- `gating_survives_node_without_signal_timing`
- `gating_with_negative_gap_stops_without_panic`
- `gating_survives_absurdly_short_lane`
- `gating_treats_yellow_like_red`
- `green_lookahead_does_not_overflow_on_huge_duration`
- `new_simulator_has_empty_time_series_and_overlay`
- `demand_stack_builds_identity_without_changing_bucket_counts`
- `demand_stack_pops_lifo_and_requeues_identity_to_next_second`
- `demand_stack_id_collision_bumps_bucket_index`
- `demand_lambda_two_decimals_matches_source_rounding`
- `demand_lambda_2dp_switch_changes_sampled_demand`
- `entrance_count_counts_spawns_per_edge_and_bucket`
- `entrance_count_ignores_entering_a_new_edge`
- `exit_travel_time_equals_leave_minus_enter`
- `time_average_speed_is_zero_for_empty_edge_and_mean_for_loaded_edge`
- `speed_accel_written_every_step_including_all_zero`
- `on_road_phase_agrees_with_pos_sign_for_both_phases`
- `reset_clears_all_three_time_series_tables`
- `reset_clears_lane_overlay`
- `falsify_spawn_at_time_zero_lands_in_bucket_zero`
- `falsify_extreme_times_do_not_overflow_or_panic`
- `falsify_same_second_buckets_merge_despite_float_error`
- `falsify_unknown_edge_returns_empty_without_panic`
- `lane_availability_predicates_have_three_distinct_truth_tables`
- `emergency_lane_blocks_departure_and_hop_but_not_target`
- `closed_lane_is_not_a_departure_lane`
- `closed_current_lane_blocks_both_change_directions`
- `closed_current_lane_blocks_lane_change_decision`
- `closed_target_lane_still_accepts_a_lane_change`
- `banned_lane_is_not_a_gain_change_target`
- `banned_lane_is_still_a_mandatory_change_target`
- `mandatory_target_prefers_the_less_crowded_side`
- `closed_lane_is_not_a_next_hop`
- `empty_overlay_leaves_every_predicate_true_on_every_lane`
- `falsify_all_lanes_closed_spawns_nothing_without_hanging`
- `falsify_non_positive_lane_numbers_are_rejected`
- `lane_existence_follows_xml_lane_numbers_not_the_interval`
- `falsify_unknown_edge_is_rejected_by_all_predicates`
- `falsify_banned_types_with_duplicates_and_extremes_are_deterministic`
- `closing_a_lane_does_not_evict_its_vehicles`
- `cars_on_lane_is_subset_of_cars_on_edge`
- `spawn_pipeline_lane_pick_shares_formula_but_seeds_differ_by_path`
- `birth_sources_share_defaults_but_keep_documented_differences`
- `conn_leader_index_filters_same_connector_excludes_me_and_leaves_downstream_to_fallback`
- `conn_tail_progress_index_takes_min_same_connector_skips_me_and_handles_illegal_len`
- `conn_leader_tie_at_equal_progress_resolves_by_rank`
- `emit_bsms_uses_explicit_ids_slice_not_step_ids_field`
- `stat_edge_time_series_uses_explicit_ids_slice_not_step_ids_field`
- `step_publishes_sorted_snapshot_for_post_step_reads_and_skips_removed_ids`
- `update_vehicles_returns_sorted_snapshot_and_leaves_step_ids_to_step`
- `simulator_binds_and_steps_nmv_runtime_only_when_inputs_exist`

#### `src/sim/view/tests.rs`

- `static_view_carries_the_schema_version_and_is_deterministic`
- `roads_lanes_connectors_nodes_are_sorted_by_their_contract_keys`
- `curved_connector_is_sampled_as_an_eleven_point_bezier`
- `connector_path_endpoints_match_the_kernel_lane_points`
- `lane_edges_are_half_width_from_the_centerline`
- `bounds_cover_every_centerline_point`
- `signals_match_the_kernel_intersection_table`
- `rsu_view_has_vsl_zone_matches_the_kernel_predicate`
- `vehicle_types_are_deduplicated_and_sorted`
- `capture_points_are_sorted_and_empty_on_a_net_without_them`
- `view_static_is_a_pure_projection_of_the_simulator`
- `frame_header_fields_come_straight_from_the_kernel`
- `frame_vehicles_mirror_the_observer_seam_and_are_sorted_by_id`
- `frame_vehicle_with_negative_pos_but_no_conn_is_not_on_a_connector`
- `frame_vehicle_on_connector_endpoint_is_still_on_the_connector`
- `frame_vehicle_on_a_connector_keeps_a_negative_pos_and_its_identity`
- `frame_events_are_the_kernel_tick_increments`
- `frame_signals_report_the_current_light_per_link`
- `signal_state_carries_the_runtime_phase_clock`
- `frame_lane_overlays_carry_only_written_fields_as_none_or_some`
- `frame_rsu_state_matches_the_kernel_rsu_status`
- `frame_rsu_state_is_none_without_an_rsu`
- `frame_dynamic_tables_are_empty_and_sorted_on_a_plain_net`
- `frame_obstacles_people_detectors_follow_their_tables`
- `frame_people_are_deduplicated_and_sorted_by_id`
- `frame_obstacles_are_the_append_list_not_a_by_id_view`
- `frame_nmv_projects_the_runtime_agents_sorted_by_id`
- `view_frame_with_nmv_is_read_only`
- `frame_detector_views_carry_the_current_second_values`
- `view_frame_is_read_only_against_a_parallel_simulator`
- `view_frame_is_read_only_across_a_reset`
- `view_frame_does_not_perturb_the_vehicle_id_sequence`
- `static_view_and_frame_view_survive_a_json_round_trip`
- `node_views_carry_positions_from_route_endpoints_excluding_rd_connectors`
- `deserialization_rejects_an_older_schema_version`
- `deserialization_rejects_unknown_fields`
- `integer_typed_fields_serialize_without_a_decimal_point`
- `every_dto_declares_deny_unknown_fields`
- `view_dto_field_sets_are_bound_to_network_sources`
- `degenerate_connector_has_empty_path_and_no_control`
- `empty_network_bounds_are_all_zero`
- `push_point_ignores_non_finite_and_keeps_finite_box`

#### `src/sim/vsl.rs`

- `vsl_control_semantic_entries_own_zone_broadcast_and_phy_cleanup`
- `trim_bsms_drops_oldest_when_over_capacity`
- `rsu_set_speed_limit_seam_owns_validation_and_texts`
- `build_vsl_zone_tail_is_capped_at_100m`
- `build_vsl_zone_tail_is_clamped_to_a_short_upstream_road`
- `vsl_vehicle_state_reports_zone_latch_and_leader_gap`
- `build_vsl_zone_limits_vehicle_inside_the_upstream_tail`
- `bsm_carries_source_attribute_set`
- `vsl_control_default_equals_a_fresh_round`
- `rsu_speed_limit_broadcast_is_deferred_to_whole_second_phase`
- `rsu_status_struct_fields_follow_the_source_state`
- `phy_vsl_applies_on_downlink_and_records_broadcast`
- `phy_vsl_downlink_loss_keeps_old_value_then_tx_power_restores_update`
- `phy_vsl_outside_zone_ignores_then_entering_applies`
- `phy_vsl_leaving_zone_clears_at_10hz_and_reentry_reapplies`
- `phy_vsl_vehicle_exit_prunes_state_and_reset_clears_everything`
- `phy_vsl_disabled_rsu_does_not_broadcast_or_apply`
- `phy_vsl_clear_keeps_other_vehicle_state_but_restores_shared_cap`
- `phy_vsl_in_flight_downlink_drops_when_receiver_vehicle_exits`
- `phy_vsl_in_flight_downlink_still_delivers_after_rsu_disabled`

#### `src/sim/wireless.rs`

- `mode_parse_accepts_only_phy_and_defaults_to_ideal`
- `mode_parse_accepts_phy_mac_without_changing_phy_and_ideal`
- `path_loss_matches_java_formula_and_zero_distance_is_infinite_power`
- `doppler_noise_hits_the_java_cap_for_moving_vehicles`
- `radial_speed_matches_java_receiver_relative_to_sender`
- `phy_accepts_high_power_and_drops_below_sensitivity`
- `sensitivity_and_sir_equality_boundaries_are_accepting`
- `arrival_time_equals_generation_plus_propagation_plus_frame_duration`
- `drain_uses_strict_less_than_boundary`
- `same_instant_delivery_keeps_submission_order_and_distance_orders_arrival`
- `shadow_cache_is_reused_only_while_positions_are_unchanged`
- `shared_shadowing_cache_is_order_independent_and_reuses_only_at_same_position`
- `shadow_keys_distinguish_single_and_pair_with_same_text`
- `independent_seed_stream_is_reproducible_and_excludes_sim_seed`
- `gamma_fading_has_unit_mean_for_default_parameters`
- `config_reads_wireless_mode_and_independent_seed_with_fallbacks`
- `phy_mode_power_changes_uplink_reception_while_ideal_is_circle_based`
- `phy_mode_only_rsu_sensitivity_change_also_moves_reception_boundary`
- `in_flight_event_survives_vehicle_exit_and_reset_clears_pending`
- `wireless_seed_moves_channel_rng_but_not_traffic_trajectory`
- `non_positive_or_non_finite_phy_rate_is_dropped_not_queued_forever`
- `disabled_rsu_drops_due_arrivals_instead_of_caching_them`
- `load_obu_false_vehicles_do_not_transmit_in_phy_mode`
- `estimated_generation_order_does_not_leak_into_phy_sequence`
- `downlink_vsl_frame_bits_matches_java_string_lengths`
- `downlink_vsl_uses_rsu_tx_power_and_not_obu_tx_power`
- `downlink_vsl_arrival_formula_and_drain_order`

#### `src/sim/wireless_mac/app_tests.rs`

- `obu_bsm_ticks_reach_rsu_cache_in_arrival_order`
- `network_dedup_drops_repeated_source_sequence`
- `rsu_vsl_tick_enqueues_broadcast_with_m2b_frame_bits_and_accounts`
- `obu_vsl_delivery_applies_in_zone_and_clears_on_expiry_tick`
- `phy_mac_prunes_phy_vsl_when_vehicle_no_longer_has_obu`
- `stats_are_none_outside_phy_mac_and_zero_for_empty_phy_mac`
- `phy_mac_seed_replays_identically_and_never_moves_trajectory`
- `bad_phy_rate_programmatic_network_still_transmits_bsm`
- `defer_nav_and_tx_counters_visible_through_stats_accessor`

#### `src/sim/wireless_mac/channel.rs`

- `broadcast_reaches_all_other_nodes_and_sender_ends_transmitting`
- `on_rx_start_rx_busy_when_already_receiving`
- `delayed_overlapping_transmission_raises_interference_and_fails_sir`
- `interference_outside_range_is_not_counted`
- `sensitivity_and_sir_equality_boundaries_are_accepting`
- `nav_is_written_only_for_tx_reachable_nodes`
- `physical_carrier_sense_uses_energy_detection_threshold_zero`
- `shadow_cache_reuses_until_positions_move`
- `deterministic_replay_and_seed_isolation_for_channel`
- `unicast_only_schedules_target_and_missing_target_is_not_sent`
- `frame_duration_matches_fixed_six_mbps_java_formula`

#### `src/sim/wireless_mac/mac_tests.rs`

- `data_retry_after_lost_ack_succeeds`
- `rts_retry_after_lost_cts_succeeds`
- `enqueue_assigns_sequence_and_tick_is_noop_when_empty_or_busy`
- `broadcast_transmits_after_difs_plus_backoff_then_returns_idle`
- `unicast_small_data_direct_and_ack_completes`
- `unicast_large_data_uses_rts_cts_ack_handshake`
- `rts_threshold_is_strictly_greater_than_1500_bits`
- `nav_busy_delays_difs_and_backoff_starts_only_after_idle`
- `retry_exhaustion_drops_unicast_data_after_four_attempts`
- `rts_timeout_retries_and_drops_at_data_limit_source_quirk`
- `ack_timeout_after_cts_switches_back_to_rts_without_retry_increment`
- `ack_is_scheduled_sifs_after_data_reception_end`
- `broadcast_queue_chains_next_frame_after_first_tx_end`
- `second_unicast_frame_dropped_due_to_zero_ack_sequence_source_quirk`
- `update_node_state_normalizes_bad_phy_rate_like_xml_fallback`

#### `src/sim/wireless_mac/tests.rs`

- `event_time_equality_matches_total_order`
- `advance_to_uses_strict_less_than_boundary`
- `same_instant_events_dispatch_in_insertion_order`
- `application_and_mac_periodic_timers_match_java_schedule`
- `rsu_vsl_periodic_ticks_continue_without_target_or_zone`
- `stepping_deadlines_matches_single_horizon_without_loss_or_duplicate`
- `independent_rng_seed_reproduces_sequence_and_moves_only_mac_offsets`
- `periodic_streams_are_not_scheduled_when_start_reaches_end_time`
- `removed_node_events_are_dropped_and_reregistration_is_a_new_generation`
- `phy_mac_registers_obu_vehicles_and_enabled_rsu_only`
- `first_step_timers_start_at_current_time_and_advance_to_current_plus_dt`
- `removed_vehicle_and_disabled_rsu_stop_new_events_and_drop_scheduled`
- `reset_restores_initial_state_and_replay_matches_fresh_sim`
- `phy_mac_never_runs_ideal_circle_or_m2_single_rsu_paths`
- `phy_mac_wireless_seed_moves_wireless_timers_but_not_traffic`
- `empty_node_set_steps_are_harmless`
- `production_source_has_no_unbounded_app_request_queue`

#### `src/vehicle_api.rs`

- `all_22_attributes_present`
- `is_transfer_is_integer`
- `transfer_edge_is_upstream`
- `max_speed_reads_shared_type_value`
- `route_edge_id_vs_next_edge_id`
- `unknown_attribute_errors_on_new_command`
- `get_multiple_vehicles_info_fails_whole_on_missing_id`
- `legacy_attributes_unchanged_except_a_half`
- `acceleration_overflow_is_clamped_not_null`
- `round_double_large_finite_values_keep_precision`
- `round_double_regular_values_keep_four_decimals`
- `round_double_clamps_overflow_like_java_math_round`
- `round_double_applies_to_protocol_values_only`
- `constant_and_derived_attributes`
- `angle_follows_multisegment_geom_contract`
- `segment_angle_handles_unknown_edge`
- `set_single_vehicle_speed_one_step_semantics`
- `set_single_vehicle_speed_rejects_unknown_id_and_clamps_at_application`
- `set_multiple_vehicles_speed_validation_and_no_rollback`
- `set_single_vehicle_acceleration_adds_a_dt`
- `set_single_vehicle_max_speed_is_shared`
- `empty_list_semantics_differ_per_command`
- `controlled_vehicle_skips_lane_change_decisions`
- `controlled_vehicle_skips_zip_and_following`
- `write_commands_reject_non_finite_values`
- `set_single_vehicle_target_lane_writes_field_without_teleport`
- `set_single_vehicle_target_lane_rejects_bad_lane_and_missing_id`
- `set_multiple_vehicles_target_lane_implements_intent`
- `set_single_vehicle_route_writes_plan_and_refreshes_on_hit`
- `set_single_vehicle_route_refresh_uses_plan_shortcut`
- `set_single_vehicle_route_no_ops_below_two_tokens`
- `set_single_vehicle_route_checks_vehicle_before_parsing`
- `set_single_vehicle_route_reports_java_parse_message`
- `set_single_vehicle_route_accepts_unknown_edges_without_effect`
- `route_hit_with_unknown_target_echoes_the_planned_edge`
- `route_plan_fires_only_after_entering_the_planned_edge`
- `set_multiple_vehicles_route_batch_semantics`
- `add_vehicle_places_car_in_active_table`
- `add_vehicle_validation_order_is_type_id_edge_lane`
- `add_vehicle_does_not_write_edge_entrance_time`
- `add_vehicle_xy_resolves_geometry`
- `move_single_vehicle_freezes_at_target`
- `moved_vehicle_accepts_speed_write_without_displacing`
- `moved_vehicle_extreme_speed_writes_stay_pinned`
- `move_multiple_vehicles_validates_all_lists`
- `remove_vehicle_keeps_stats_but_not_arrived`
- `tick_lists_are_step_deltas`
- `statistics_cover_every_seen_vehicle`
- `lane_boundary_distances_three_flavors`
- `forward_path_points_semantics`
- `text_replies_are_java_lists_not_json`
- `empty_vehicle_id_is_rejected`
- `acceleration_is_computed_on_read`
- `acceleration_of_natural_vehicle_matches_kernel_cache`
- `integer_params_reject_out_of_range_values`
- `other_numeric_entries_do_not_truncate`
- `round_double_overflow_keeps_a_number`
- `fail_with_joins_prefix_and_body_verbatim`
- `fail_with_accepts_any_display_body`
- `fail_with_survives_hostile_bodies`
- `protocol_prefixes_are_locked_verbatim`

#### `src/vehicle_attrs.rs`

- `vehicle_attrs_keys_match_the_declared_list`
- `placement_keeps_upstream_edge_on_connector_phase`
- `next_edge_id_falls_back_to_minus_one`

共 **1101** 个测试。
<!-- doc_sync:end -->
