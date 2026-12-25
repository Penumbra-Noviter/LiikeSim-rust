# 测试清单（`doc_sync` 机械标记 `test_list`）

> 2026-12-10 自 `CODE_WIKI.md` §9 分卷而来；**本文件由 `python scripts/doc_sync.py --write` 自动重写**，
> 手改会被 `--check` 判漂移。基线与验证命令见 `CODE_WIKI.md` §9。
> **口径**：标记区末尾「共 **N** 个测试」= 源码 `#[test] fn` 去重后的**独立测试函数数**；
> `cargo test --release` 的 `passed` 是各 target 累计（T-111E 起 `src/main.rs` 不再双写 `mod`、模块测试只编一遍；累计与本文件的独立函数数仍是两套口径，不可直接互等——见 `CODE_WIKI.md` §9）。

### 机械标记：测试清单

<!-- doc_sync:begin test_list -->
行号指向 `#[test]` 标记。

#### `src/attr_query.rs`

- 71 `eager_checks_non_string_before_unknown`
- 82 `eager_reports_first_unknown_in_request_order_with_entity`
- 93 `missing_or_non_list_attributes_is_a_shape_error`
- 105 `lazy_returns_names_preserving_order_and_whitelist_is_checked_by_projection`
- 113 `check_known_reuses_the_same_message`

#### `src/bin/traj_diag.rs`

- 156 `fixed_formatter_matches_std`

#### `src/command_table.rs`

- 84 `dispatch_selects_effect_variant_and_returns_none_for_unknown`

#### `src/detector.rs`

- 256 `rebuild_builds_both_indexes_consistently`
- 292 `empty_table_samples_without_effect`
- 314 `interval_is_half_open_at_the_end`
- 350 `start_and_end_are_narrowed_to_f32_like_the_source`
- 375 `average_speed_is_equal_weighted_and_order_independent`
- 417 `sample_records_every_point_in_bucket_not_just_the_first`
- 437 `inverted_or_zero_width_interval_records_nothing`
- 460 `hostile_nan_and_infinite_values_do_not_panic`

#### `src/detector_api.rs`

- 543 `get_data_capture_id_list_returns_java_list_text`
- 568 `id_list_parses_to_the_expected_id_set`
- 579 `id_list_output_is_independent_of_xml_insertion_order`
- 590 `empty_network_returns_empty_list_and_reset_keeps_it_empty`
- 624 `dispatch_claims_all_four_detector_commands`
- 647 `dispatch_does_not_claim_other_families_or_unknown_commands`
- 703 `ac1_validation_order_matches_source`
- 832 `ac2_statistical_attributes_validate_interval_lazily`
- 878 `c1_param_parse_errors_use_request_failed_prefix`
- 917 `c1_domain_errors_keep_the_family_prefix`
- 958 `typed_window_sample_matches_protocol_values_and_errors`
- 1012 `ac3_average_speed_sentinel_is_minus_one_float`
- 1038 `ac4_full_attribute_set_has_exact_keys_values_and_types`
- 1068 `ac5_unknown_attribute_reports_with_one_space_after_colon`
- 1087 `ac6_window_average_is_weighted_by_vehicle_count`
- 1130 `ac7_failure_message_echoes_user_content_verbatim`
- 1184 `mc1_mc2_multiple_reports_missing_but_empty_list_yields_empty_object`
- 1221 `mc3_multiple_rejects_non_list`
- 1234 `mc4_multiple_rejects_non_number_elements`
- 1251 `mc5_multiple_normalises_float_ids_to_int_text`
- 1269 `ac6_get_all_returns_empty_object`
- 1296 `ac7_get_all_has_zero_validation_before_the_loop`
- 1349 `degenerate_commands_share_exactly_one_empty_speed_table`

#### `src/geom.rs`

- 839 `forward_path_points_on_single_segment_road`
- 854 `forward_path_points_collects_vertices_then_one_crossing_point`
- 872 `real_network_lane_midpoints_project_back_to_themselves`
- 897 `forward_path_points_rejects_non_positive_distance_and_degenerate_input`
- 921 `segment_longitudinal_radian_follows_the_segment_of_the_position`
- 943 `segment_longitudinal_radian_handles_negative_and_degenerate_positions`
- 971 `lane_polyline_len_is_the_geometric_polyline_length`
- 988 `lane_polyline_len_survives_degenerate_geometry`
- 1007 `lane_boundary_distance_of_own_lane_is_half_width`
- 1025 `lane_boundary_distance_uses_vehicle_position_and_side_sign`
- 1040 `lane_boundary_distance_picks_segment_by_vehicle_position`
- 1063 `lane_boundary_distance_rejects_unknown_lane_and_non_finite`
- 1086 `project_to_connector_reports_progress_inside_corridor`
- 1104 `project_to_connector_clamps_progress_to_corridor_ends`
- 1116 `project_to_connector_skips_unresolvable_connectors`
- 1145 `connector_endpoint_len_is_straight_line_between_lane_ends`
- 1194 `connector_endpoint_len_uses_third_point_branch_at_turnaround`
- 1219 `connector_endpoint_len_uses_axis_intersection_at_mid_angle`
- 1245 `connector_endpoint_len_falls_back_to_midpoint_on_degenerate_axes`
- 1268 `vector_angle_deg_matches_javafx_point2d_angle`
- 1292 `project_to_lane_returns_projection_without_clamping_to_declared_length`
- 1308 `project_to_lane_boundary_between_lanes_belongs_to_no_lane`
- 1329 `project_to_lane_breaks_cross_edge_overlaps_by_distance_then_ids`
- 1352 `project_to_lane_rejects_points_outside_network_and_non_finite`
- 1365 `project_to_lane_handles_degenerate_geometry_without_panicking`
- 1399 `lane_center_offset_places_lane_centers_symmetrically`
- 1413 `lane_center_offset_survives_degenerate_roads`
- 1427 `java_float_matches_ticket_literals`
- 1443 `java_float_keeps_non_finite_readable`
- 1455 `java_float_matches_java_round_float_oracle_cases`

#### `src/halt.rs`

- 82 `threshold_speed_itself_is_not_halted`
- 88 `just_below_threshold_is_halted`
- 94 `negative_speed_is_halted`
- 103 `narrowing_to_f32_keeps_the_original_float_value_comparison`
- 119 `nan_speed_is_not_halted`

#### `src/java_number.rs`

- 313 `round_float_uses_f32_arithmetic_and_f32_text`
- 359 `round_float_saturates_at_java_int_max`
- 397 `round_double_matches_java_math_round_long_saturation`
- 448 `round_double_half_values_go_toward_positive_infinity`
- 499 `round_double_is_not_round_float`
- 564 `round_double_saturation_forms_coincide_across_band`
- 669 `float_text_keeps_java_float_to_string_shape`
- 706 `double_text_covers_java_scientific_thresholds_and_nonfinite`

#### `src/lane_api.rs`

- 581 `dispatch_claims_all_six_lane_commands`
- 597 `dispatch_does_not_claim_road_or_unknown_commands`
- 618 `lane_id_list_is_java_list_text`
- 633 `lane_id_list_uses_its_own_prefix`
- 645 `lane_id_list_handles_empty_table_and_float_edge_id`
- 676 `lane_id_list_rejects_bad_edge_ids_without_panicking`
- 698 `fixture_matches_real_lane_counts`
- 717 `lane_length_rounding_uses_long_saturation`
- 745 `speed_limit_one_billion_reads_back_as_214748_36`
- 764 `empty_attributes_yield_empty_object`
- 781 `lane_length_is_geometry_for_all_eleven_lanes`
- 828 `lane_length_differs_from_road_length_attribute`
- 864 `all_seven_lane_attributes_are_present`
- 895 `is_open_is_integer_not_bool`
- 930 `vehicle_type_restriction_is_double_array`
- 985 `vehicle_stats_exclude_transfer_and_use_strict_threshold`
- 1017 `empty_lane_reports_minus_one_average_speed`
- 1036 `error_strings_match_golden_verbatim`
- 1085 `validation_order_is_edge_then_lane_then_attributes`
- 1106 `all_lanes_info_is_two_level_nested`
- 1150 `all_lanes_info_error_strings`
- 1179 `all_lanes_info_attributes_error_is_lazy`
- 1199 `write_success_strings_match_golden`
- 1221 `write_failure_prefixes_match_golden`
- 1244 `writes_validate_edge_before_lane`
- 1263 `set_lane_open_accepts_int_and_float_forms`
- 1283 `restriction_rejects_non_numeric_elements`
- 1307 `writes_round_trip_through_the_overlay`
- 1351 `falsify_speed_limit_hostile_values`
- 1403 `falsify_is_open_two_means_open`
- 1440 `falsify_is_open_fractional_is_rejected`
- 1466 `falsify_non_string_attribute_element`
- 1481 `falsify_closing_lane_does_not_evict_vehicles`
- 1507 `falsify_hostile_params_never_panic`

#### `src/lane_state.rs`

- 220 `empty_overlay_returns_caller_defaults`
- 232 `set_speed_limit_round_trips_and_isolates_lanes`
- 244 `set_open_round_trips_and_isolates_lanes`
- 258 `banned_types_and_is_banned_semantics`
- 280 `speed_limit_stores_hostile_values_verbatim`
- 300 `emergency_defaults_false_and_round_trips`
- 317 `partial_write_keeps_other_fields_on_caller_defaults`
- 336 `hostile_keys_do_not_collide`

#### `src/legacy_api.rs`

- 339 `simulation_speed_and_time_texts_are_locked`
- 354 `get_single_vehicle_info_missing_vehicle_returns_legacy_error`
- 364 `set_rsu_speed_limit_success_submits_target`
- 378 `get_rsu_received_bsms_projects_messages_attributes_and_status`
- 439 `bsm_cursor_is_exclusive_and_next_sequence_holds_when_no_new_messages`

#### `src/main.rs`

- 255 `serve_args_missing_value_is_rejected_for_every_valued_flag`
- 289 `serve_usage_text_is_the_documented_one`
- 303 `serve_args_rejects_invalid_port_values`
- 327 `serve_args_rejects_equals_form_for_every_valued_flag`
- 355 `serve_args_rejects_flag_like_values_for_every_valued_flag`
- 382 `serve_args_keeps_single_dash_values_and_equals_inside_values`
- 410 `serve_args_keeps_defaults_and_accepts_port_zero`

#### `src/network.rs`

- 1140 `decodes_base64_and_parses_roads`
- 1162 `parse_network_text_accepts_a_base64_string_with_surrounding_whitespace`
- 1177 `parse_network_text_accepts_a_plain_xml_string_without_a_file`
- 1205 `radio_attrs_from_obu_and_rsu_with_defaults_and_bad_value_fallback`
- 1273 `radio_attrs_reject_non_positive_or_non_finite_phy_rate`
- 1319 `route_name_attribute_is_preserved_per_road`
- 1336 `route_name_defaults_to_empty_when_attribute_absent`
- 1356 `pos_within_road_covers_closed_interval_boundaries`
- 1369 `pos_within_road_treats_nan_as_outside`
- 1410 `parse_connector_records_link_index_and_kind`
- 1436 `highm_connectors_expose_link_index_and_kind`
- 1469 `signal_phase_records_offset_and_int_duration`
- 1488 `connector_and_signal_timing_fall_back_on_missing_or_malformed_values`
- 1527 `capture_point_specs_are_parsed_field_by_field`
- 1560 `absent_data_capture_points_section_leaves_capture_points_empty`
- 1582 `malformed_capture_point_attributes_fall_back_without_panic`
- 1643 `capture_point_id_list_is_ascending_and_independent_of_xml_order`
- 1677 `real_network_connector_signal_facts_match_sample`
- 1718 `node_id_is_parsed_from_the_lane_attribute`
- 1750 `every_parsed_lane_has_a_node_id`
- 1810 `node_id_is_zero_without_lane_elements`
- 1847 `fallback_lanes_do_not_carry_parsed_node_ids`
- 1883 `real_network_lane_node_id_set_matches_the_ticket`
- 1934 `parsed_road_length_is_the_geom_polyline_length`
- 1991 `zero_length_geometry_falls_back_to_attribute_length_with_warning`
- 2038 `route_without_polyline_geometry_is_not_admitted`
- 2072 `parsed_connector_length_is_endpoint_geometry_not_attribute`
- 2107 `degenerate_connector_endpoints_fall_back_to_attribute_with_warning`
- 2147 `real_network_connector_lengths_are_geometric`
- 2314 `malformed_attribute_in_start_element_fails_fast_with_tag_and_reason`
- 2321 `malformed_attribute_in_empty_element_fails_fast_with_tag_and_reason`
- 2329 `unclosed_quote_tag_is_still_rejected_as_structural_error`
- 2337 `duplicate_attribute_fails_fast_for_start_and_empty_elements`
- 2346 `load_network_fails_fast_on_malformed_attribute_in_plain_xml_file`
- 2369 `highm_route_and_connector_fragments_parse_and_extract_sampled_fields`
- 2385 `highm_route_unquoted_lane_num_and_duplicate_road_no_fail_fast`
- 2399 `highm_connector_unquoted_to_edge_and_duplicate_to_edge_fail_fast`
- 2413 `bad_numeric_route_attributes_still_fall_back_after_fail_fast`

#### `src/network_doc.rs`

- 719 `save_refuses_document_whose_attribute_has_an_illegal_xml_char`
- 740 `parse_rejects_illegal_char_in_non_editable_nodes`
- 759 `is_legal_xml_char_matches_the_xml_1_0_char_production`
- 773 `save_allows_legal_control_chars_and_non_bmp_text`
- 793 `save_guard_covers_element_name_attr_name_and_injected_comment`
- 828 `is_legal_xml_name_matches_the_xml_1_0_name_production`
- 840 `save_guard_covers_xml_structural_violations`
- 891 `from_text_rejects_duplicate_attributes_at_parse_time`
- 901 `save_guard_rejects_duplicate_attribute_names`
- 956 `rendering_stays_infallible_and_only_saving_refuses`
- 963 `roundtrip_preserves_unknown_elements_attrs_order_comments_and_text`
- 985 `base64_input_is_decoded_and_reencoded_as_base64`
- 1000 `attr_and_find_helpers_edit_in_place`
- 1017 `malformed_documents_are_rejected`
- 1027 `save_to_roundtrips_and_leaves_no_tmp_file`
- 1041 `default_network_if_present_roundtrips_in_both_encodings`
- 1062 `escapes_special_characters_in_text_and_attrs`

#### `src/network_edit/table_family.rs`

- 1870 `xml_attribute_resolves_shared_fields_and_rejects_unknown_names`
- 1921 `required_i32_missing_or_bad_is_reported_with_tag_and_attr`
- 1936 `optional_f64_missing_defaults_to_zero`
- 1946 `optional_f64_non_finite_is_rejected`
- 1957 `text_missing_defaults_to_empty_string`
- 1965 `row_element_writes_attrs_in_declaration_order`
- 1984 `write_attrs_updates_in_place_and_keeps_document_order`
- 2020 `text_kind_preserves_surrounding_whitespace_on_read_and_write`
- 2052 `section_table_passes_model_context_to_validator`
- 2096 `root_last_takes_last_row_and_section_missing_is_empty`

#### `src/network_edit.rs`

- 2861 `reads_routes_lanes_and_nmv_views`
- 2877 `reads_route_type_id_with_default_zero`
- 2904 `updates_only_target_attrs_and_preserves_unknowns`
- 2951 `invalid_updates_leave_doc_and_dirty_unchanged`
- 3009 `negative_zero_is_rejected_by_finite_non_negative_validators`
- 3123 `nmv_add_update_remove_roundtrip_and_empty_section_removal`
- 3173 `nmv_validation_rejects_bad_values_without_mutation`
- 3201 `route_geometry_update_rewrites_geom_and_length_only`
- 3256 `invalid_route_geometry_is_rejected_without_mutation`
- 3291 `malformed_geom_attribute_is_reported_when_reading_doc`
- 3301 `lane_num_outer_increase_appends_complete_default_lanes`
- 3385 `lane_num_outer_decrease_trims_tail_and_restores`
- 3439 `lane_num_decrease_is_blocked_by_any_connector_kind`
- 3483 `lane_width_update_syncs_route_width_to_lane_sum`
- 3522 `node_coords_update_touches_only_xyz_and_preserves_everything_else`
- 3583 `node_coords_reject_unknown_node_and_non_finite_without_mutation`
- 3608 `duplicate_node_num_is_rejected_when_reading`
- 3668 `connector_shape_and_length_match_original_highm_fixture`
- 3704 `connector_uturn_branch_uses_quadratic_curve`
- 3733 `add_remove_and_rebuild_connectors`
- 3789 `rebuild_connectors_updates_shape_after_geometry_change`
- 3824 `connector_ref_validation_rejects_out_of_range_lane`
- 3835 `lane_decrease_drops_referencing_connectors_but_blocks_on_rd_ramp`
- 3881 `inner_lane_modes_remap_connector_lane_numbers`
- 3989 `unified_lane_engine_reindexes_inner_connectors_and_updates_width`
- 4015 `default_network_if_present_loads_edits_and_saves`
- 4046 `save_and_validate_writes_file_under_original_wrapping`
- 4107 `legacy_sections_preserve_edit_and_last_row_xml_bytes`
- 4213 `car_input_reports_first_invalid_field_in_read_order`
- 4228 `reads_car_input_capture_point_and_signal_timing_views`
- 4246 `updates_new_tables_preserving_nested_vehicle_properties_and_unknown_attrs`
- 4270 `adds_and_removes_new_tables_creating_and_dropping_sections`
- 4332 `rejects_invalid_values_for_new_tables_without_side_effects`
- 4377 `saved_new_tables_roundtrip_and_load_network_sees_car_input`
- 4405 `imports_real_original_timing_xml_and_round_trips`
- 4460 `signal_timing_xml_escapes_and_round_trips_special_characters`
- 4513 `signal_timing_xml_import_accepts_base64_and_full_network_and_preserves_other_sections`
- 4553 `signal_timing_xml_import_rejects_invalid_inputs_without_side_effects`
- 4705 `real_four_parent_sample_with_raw_volume_over_100_stays_editable`
- 4762 `reads_car_routes_and_static_car_routes_and_preserves_unknowns_on_update`
- 4831 `car_route_crud_roundtrip_cascades_parent_number_and_preserves_unknown_section`
- 4935 `invalid_car_route_and_static_route_updates_leave_state_unchanged`
- 5062 `default_network_car_routes_if_present_load_and_save_roundtrip`
- 5110 `duplicate_car_routes_section_is_rejected_at_parse_time`
- 5136 `table_family_car_routes_preserve_saved_xml_bytes`
- 5748 `car_route_missing_static_number_and_allcar_type_parse_and_update_writes_it`
- 5773 `car_route_parent_renumber_cascade_and_same_number_keeps_missing_attr`
- 5802 `car_route_bounds_and_missing_document_errors_return_exact_strings_without_side_effects`
- 5883 `car_route_validator_first_error_order_and_parent_remove_syncs_view`
- 5954 `rsu_and_nmv_saved_xml_matches_pre_migration_bytes`
- 6027 `rsu_add_after_invalid_row_counts_only_same_named_elements`
- 6043 `nmv_update_checks_route_after_fields_and_preserves_both_views_on_failure`
- 6059 `rsu_view_update_add_remove_and_unknown_attrs_are_preserved`
- 6181 `rsu_reads_absent_and_falls_back_like_the_network_parser`
- 6225 `rsu_read_eligibility_matches_simulation_loader`
- 6254 `rsu_mixed_children_update_targets_last_valid_even_before_invalid_tail`
- 6281 `rsu_mixed_children_remove_and_readd_preserve_non_rows`
- 6299 `rsu_multiple_elements_edit_last_valid_and_preserve_unknown_children`
- 6338 `transect_and_greenbelt_preserve_saved_xml_bytes`
- 6444 `greenbelt_view_update_add_remove_and_validation`
- 6600 `greenbelt_reads_missing_section_and_rejects_bad_attrs`
- 6631 `transect_view_update_add_remove_and_validation`
- 6724 `transect_reads_missing_section_defaults_and_rejects_bad_attrs`
- 6761 `queue_counter_view_update_add_remove_and_validation`
- 6860 `queue_counter_reads_missing_section_defaults_and_rejects_bad_attrs`
- 6905 `expected_speed_view_update_add_remove_and_validation`
- 7030 `expected_speed_reads_missing_section_defaults_and_rejects_bad_attrs`
- 7092 `queue_counter_remove_second_row_keeps_first_and_unknown_children`
- 7111 `expected_speed_remove_second_row_keeps_first_and_unknown_children`
- 7133 `queue_and_expected_speed_add_validate_against_model_context`
- 7170 `ped_area_and_input_view_update_add_remove_and_validation`
- 7308 `ped_infos_missing_sections_defaults_and_empty_removal`
- 7377 `zebra_crossing_view_update_add_remove_and_validation`
- 7492 `zebra_crossing_reads_missing_section_defaults_and_rejects_bad_attrs`
- 7548 `trunk_line_view_update_add_remove_and_validation`
- 7642 `trunk_line_reads_missing_and_rejects_bad_attrs`
- 7679 `remove_trunk_line_keeps_document_when_reread_fails`
- 7712 `duplicate_known_table_sections_are_rejected`
- 7742 `update_drone_route_validates_only_changed_fields`
- 7785 `drone_routes_view_update_add_remove_and_validation`
- 7881 `drone_routes_reads_missing_section_defaults_and_rejects_bad_attrs`
- 7952 `save_refuses_preexisting_illegal_char_until_the_field_is_fixed`
- 7988 `table_family_declarations_pin_attr_schema`
- 8237 `table_family_pilot_preserves_saved_xml_bytes`
- 8431 `table_family_extended_pilot_preserves_saved_xml_bytes`
- 8653 `drone_route_mixed_children_follow_matching_ordinals`
- 8681 `drone_route_writes_fail_before_mutating_document_or_view`
- 8729 `highm_saved_xml_matches_frozen_pre_migration_baseline`
- 8825 `table_family_nested_families_preserve_saved_xml_bytes`
- 9269 `ped_area_removal_guard_blocks_referenced_area_without_side_effects`
- 9325 `nested_sections_keep_unknown_children_and_cleanup_layer_by_layer`
- 9386 `nested_families_remove_non_first_row_updates_view_doc_and_reread`
- 9414 `nested_families_index_same_name_ordinal_not_physical_position`
- 9499 `nested_families_add_validation_uses_declared_context`

#### `src/nmv_api.rs`

- 435 `nmv_commands_are_all_claimed`
- 447 `dispatch_does_not_claim_other_families_or_unknown_commands`
- 466 `nmv_commands_always_report_unbound`
- 493 `nmv_get_single_validation_order`
- 527 `nmv_add_validation_order`
- 581 `nmv_move_and_remove_validation_order`
- 614 `nmv_snake_case_aliases`
- 674 `all_id_commands_share_one_missing_id_response`
- 713 `nmv_id_list_zero_param_validation`
- 724 `nmv_bound_commands_success_and_error_paths`
- 883 `first_present_falls_back_only_when_primary_null`
- 904 `int_value_truncates_and_saturates_like_java`
- 930 `helper_shape_strings_are_distinct`
- 974 `nmv_attributes_explicit_null_is_missing_at_socket_layer`
- 1005 `nmv_bound_write_commands_keep_outer_validation_before_id_parse`

#### `src/nmv_path.rs`

- 1073 `builds_curve_and_next_straight_for_rd_connector`
- 1090 `straight_rd_connector_skips_curve_without_panicking`
- 1102 `route_target_tracks_lane_offset_and_curve_tangent`
- 1129 `forces_include_self_propulsion_repulsion_and_wall`
- 1147 `external_add_move_remove_queue_order_is_in_runtime_tests`

#### `src/nmv_runtime.rs`

- 543 `empty_inputs_do_not_bind`
- 549 `schedule_matches_original_formula_and_edge_cases`
- 564 `update_spawns_with_type_distribution_terminal_and_determinism`
- 598 `cross_road_path_advances_curve_and_reaches_end`
- 650 `external_commands_apply_immediately_and_match_socket_contract`
- 690 `reset_restores_time_agents_and_rng`
- 711 `xml_parser_reads_nmv_inputs_section`

#### `src/obstacle.rs`

- 232 `vertex_count_is_in_6_to_13_and_varies`
- 256 `vertex_angles_are_exactly_two_pi_over_n`
- 280 `radius_within_0_7_to_1_3_of_size`
- 299 `radius_scale_follows_size_linearly`
- 322 `absolute_points_are_local_plus_center`
- 349 `same_seed_produces_bit_identical_polygon`
- 362 `different_draw_index_produces_different_polygon`
- 383 `first_polygon_matches_the_fixed_seed_reference_sequence`
- 411 `id_is_always_rock_0`
- 428 `type_is_always_luoshi`
- 450 `view_returns_the_latest_rock_for_the_same_id`

#### `src/obstacle_api.rs`

- 304 `add_rock_returns_success_string`
- 321 `missing_size_is_request_failure`
- 330 `non_numeric_size_is_request_failure`
- 339 `missing_x_is_request_failure`
- 348 `missing_y_is_request_failure`
- 361 `string_number_is_rejected_as_type_error`
- 381 `nan_and_infinite_are_rejected_as_type_errors`
- 421 `missing_type_is_request_failure`
- 434 `non_string_type_is_request_failure`
- 453 `collapse_type_reports_not_implemented`
- 469 `unknown_type_reports_type_name_with_space_after_colon`
- 487 `hostile_params_never_panic_and_connection_survives`
- 522 `type_checked_before_size`
- 538 `outer_parses_precede_family_errors`
- 555 `outer_parses_precede_unknown_type_error`
- 577 `f32_narrowing_changes_the_stored_value`
- 605 `center_point_is_stored_verbatim_without_projection`
- 631 `dispatch_claims_add_obstacle_only`
- 668 `reset_clears_obstacles`
- 687 `obstacle_rng_resets_with_simulator`
- 720 `protocol_writes_constant_id_and_type_regardless_of_input`
- 778 `large_coordinate_uses_round_double_not_round_float`
- 800 `center_point_narrows_to_f32_before_readback`
- 818 `two_rocks_grow_list_but_share_one_map_key`
- 834 `second_rock_overwrites_first_in_map`
- 855 `empty_list_skips_unknown_attribute_check`
- 869 `unknown_attribute_errors_when_obstacle_exists`
- 884 `attributes_shape_checked_even_when_list_empty`
- 897 `empty_attributes_with_obstacles_yields_empty_inner_map`
- 911 `read_three_attributes_returns_all_three_keys`
- 939 `obstacle_type_is_luoshi_verbatim`
- 955 `center_point_is_input_unchanged`
- 978 `points_count_matches_vertex_count_and_are_pairs`
- 1007 `read_twice_is_bit_identical`
- 1021 `attributes_missing_key_is_not_list`
- 1043 `attributes_non_string_element_rejected`
- 1062 `attributes_non_string_precheck_precedes_unknown_attribute`
- 1077 `reset_makes_the_read_side_return_empty_object`
- 1097 `reset_restores_shape_sequence_on_the_read_side`
- 1112 `dispatch_claims_all_two_obstacle_commands`
- 1142 `obstacle_family_entry_appears_exactly_once_this_file`
- 1156 `duplicate_attributes_are_idempotent`
- 1171 `empty_attribute_name_is_reported_as_unknown`
- 1187 `unknown_attribute_before_known_is_reported_first`

#### `src/people.rs`

- 287 `push_add_pends_until_process_pending`
- 304 `has_id_ignores_pending_and_landing_keeps_duplicates`
- 319 `landing_preserves_insertion_order`
- 334 `push_move_pends_until_process_pending`
- 365 `removals_land_before_moves_so_moves_hit_the_survivor`
- 393 `adds_land_before_removals_in_same_window`

#### `src/people_api.rs`

- 557 `add_people_xy_returns_success_and_pends`
- 578 `duplicate_after_landing_reports_exists`
- 607 `same_window_double_add_enqueues_both`
- 625 `outer_parse_errors_use_request_failed_prefix`
- 696 `people_type_id_rejects_double_to_string_scientific_notation`
- 741 `parse_order_is_id_then_type_then_coords`
- 792 `non_integer_people_id_is_early_failure`
- 829 `move_returns_success_and_applies_after_step`
- 856 `move_missing_person_reports_spaces_and_raw_id`
- 893 `remove_returns_success_and_string_dedupes`
- 932 `remove_missing_person_reports_cannot_remove`
- 956 `move_then_remove_in_same_window_moves_are_skipped`
- 979 `remove_then_add_in_same_window_add_reports_exists`
- 999 `add_then_move_in_same_window_move_reports_missing`
- 1024 `move_sets_velocity_with_java_trig`
- 1076 `reset_clears_table_and_all_pending`
- 1105 `move_and_remove_parse_order`
- 1156 `dispatch_claims_all_three_people_write_commands`
- 1225 `get_people_id_list_returns_java_list_text`
- 1273 `pending_boundary_add_then_list`
- 1312 `four_attributes_use_round_double_and_f32_narrowing`
- 1381 `angle_is_recovered_by_atan2_and_wraps`
- 1412 `segment1_precedes_shape_checks`
- 1463 `attributes_shape_and_precheck`
- 1519 `unknown_attribute_reports_one_space_after_colon`
- 1558 `dispatch_claims_all_five_people_commands`

#### `src/proto_util.rs`

- 409 `java_list_matches_java_arraylist_to_string`
- 450 `int_param_matches_java_parse_int_surface`
- 493 `int_param_accepts_only_below_1e7_like_java_parse_int`
- 564 `java_int_value_truncates_and_saturates_like_java`
- 614 `string_list_pre_checks_all_elements`
- 652 `int_list_converts_numbers_via_java_int_value`
- 702 `finite_f32_param_narrows_at_1e6`
- 778 `java_double_text_keeps_java_double_to_string_shape`
- 807 `java_number_text_entries_are_not_interchangeable`
- 851 `java_number_text_non_finite_forms`

#### `src/protocol.rs`

- 245 `family_all_lists_every_variant_exactly_once`
- 262 `all_match_arm_lists_every_variant_not_wildcard`
- 371 `detector_family_entry_appears_exactly_once_in_this_file`
- 380 `obstacle_family_entry_appears_exactly_once_in_this_file`
- 390 `people_family_entry_appears_exactly_once_this_file`
- 399 `nmv_family_entry_appears_exactly_once_this_file`
- 418 `family_command_tables_cover_68_commands_grouped_by_family`
- 446 `family_command_tables_have_no_duplicate_command_names`
- 470 `every_command_name_is_claimed_by_exactly_one_family`
- 504 `dispatch_uses_family_tables_and_has_no_or_else_chain`
- 533 `result_family_entry_appears_exactly_once_this_file`
- 640 `every_protocol_failure_prefix_is_registered_and_verbatim`
- 707 `every_family_prefix_table_matches_its_constant`
- 980 `no_production_failure_literal_outside_prefix_declarations`

#### `src/queue_stat.rs`

- 187 `queue_rows_only_cover_signalized_lanes_and_render_float_text`
- 214 `queue_rows_are_one_per_lane_per_step_in_ascending_order`
- 258 `queue_length_ignores_vehicles_at_or_above_the_speed_threshold`
- 278 `queue_length_uses_the_geometric_lane_length_not_the_xml_attribute`
- 298 `queue_length_excludes_vehicles_in_the_connector_phase`
- 324 `queue_columns_use_float_text_for_time_and_length`
- 356 `queue_aggregation_survives_degenerate_lanes_and_threshold_edges`
- 391 `queue_ignores_nan_speed_vehicles`
- 409 `real_network_queue_rows_cover_exactly_nine_lanes`

#### `src/result.rs`

- 371 `headers_are_the_verbatim_source_text`
- 388 `both_files_are_exactly_header_plus_crlf`
- 415 `recorder_accumulates_then_clear_empties_both_tables`
- 437 `queue_rows_view_reads_typed_rows_without_csv_roundtrip`
- 464 `trajectory_row_is_the_probed_original_line_verbatim`
- 481 `integral_sim_time_and_speed_keep_a_single_dot_zero`
- 499 `trajectory_rows_are_grouped_by_vehicle_id_lexicographically`
- 524 `trajectory_groups_are_keyed_by_vehicle_id_in_lexicographic_order`
- 540 `record_step_samples_every_vehicle_once_per_call`
- 571 `record_step_row_columns_follow_the_probed_semantics`
- 596 `record_step_without_vehicles_produces_no_samples`
- 613 `record_step_survives_missing_road_and_non_finite_position`

#### `src/result_api.rs`

- 502 `one_call_creates_exactly_two_correctly_named_non_empty_files`
- 556 `on_disk_bytes_are_header_plus_crlf_for_both_files`
- 603 `two_calls_produce_four_distinct_names_and_never_overwrite`
- 646 `client_params_never_change_where_files_land`
- 692 `unwritable_target_still_returns_success_and_recovers_afterwards`
- 778 `create_failure_still_returns_success_and_writes_no_queue_file`
- 950 `write_failure_still_returns_success_and_leaves_an_empty_file`
- 1106 `write_path_contains_no_panicking_error_handling`
- 1146 `temp_dir_drop_reports_cleanup_failure`
- 1196 `family_claims_exactly_show_simulation_result`
- 1219 `no_samples_means_no_trajectory_file_but_queue_is_always_written`
- 1256 `should_write_gates_queue_always_and_trajectory_by_rows`
- 1289 `name_collision_bumps_the_millisecond_until_free`
- 1324 `default_result_dir_is_the_hardcoded_windows_path`
- 1337 `resolve_result_dir_uses_override_or_production_default`

#### `src/result_stats.rs`

- 1044 `phase_capacity_matches_saturation_flow_and_chart_filter`
- 1069 `lane_utilization_factor_replicates_unreachable_chain_source_fact`
- 1109 `stop_delay_and_exit_index_follow_step_semantics`
- 1201 `cycle_buckets_and_csv_texts_match_source_format`
- 1278 `clear_empties_every_stat_table`
- 1292 `recorder_clear_resets_stats_and_step_records_them`

#### `src/road_api.rs`

- 566 `edge_id_list_is_java_list_text_verbatim`
- 577 `edge_id_list_empty_network_is_exactly_empty_brackets`
- 586 `edge_id_list_is_sorted_ascending_regardless_of_insertion_order`
- 593 `edge_id_list_ignores_extra_params`
- 619 `single_edge_info_empty_attributes_yields_empty_object`
- 636 `single_edge_info_attribute_errors_verbatim`
- 681 `single_edge_info_checks_all_strings_before_whitelist`
- 699 `single_edge_info_missing_edge_precedes_attribute_errors`
- 721 `single_edge_info_bad_edge_id_is_request_level_error`
- 752 `single_edge_info_accepts_integral_float_edge_id`
- 776 `name_is_empty_string_verbatim`
- 793 `name_is_passthrough_of_route_name_attribute`
- 808 `name_is_per_edge_in_multiple_and_all_queries`
- 842 `name_with_json_metacharacters_stays_valid_and_verbatim`
- 864 `name_edge_values_are_not_trimmed_or_dropped`
- 885 `lane_number_is_lane_table_size`
- 905 `lane_number_prefers_lane_table_over_lane_num_attr`
- 925 `lane_number_is_lane_table_size_with_fixture_fallback`
- 943 `halting_number_is_strictly_less_than_threshold`
- 965 `vehicle_number_excludes_connector_phase_and_other_edges`
- 986 `vehicle_average_speed_without_cars_is_minus_one`
- 1015 `vehicle_average_speed_is_mean_and_uses_float_shortest_form`
- 1051 `time_series_attrs_shape_matches_golden`
- 1107 `time_average_speed_without_cars_is_zero_not_minus_one`
- 1142 `time_series_attrs_are_empty_objects_when_no_data`
- 1176 `time_series_values_use_int_saturating_rounding`
- 1208 `falsify_extreme_bucket_keys_do_not_panic`
- 1242 `multiple_edges_missing_id_fails_whole_command`
- 1259 `multiple_edges_missing_ids_keep_request_order`
- 1284 `multiple_edges_all_present_returns_each_requested_attr`
- 1304 `multiple_edges_rejects_bad_edge_id_list`
- 1354 `multiple_edges_accepts_integral_and_truncates_fractional_numbers`
- 1382 `multiple_edges_saturates_huge_edge_id_like_java`
- 1417 `lane_and_vehicle_int_list_still_reject_fractional_values`
- 1449 `falsify_empty_edge_id_list_never_errors`
- 1470 `multiple_edges_attribute_error_wins_over_missing_id`
- 1510 `dispatch_claims_exactly_the_four_road_commands`
- 1562 `single_edge_info_all_nine_attrs`
- 1590 `falsify_attributes_null_and_null_element`
- 1626 `falsify_bad_edge_id_is_an_error_string`
- 1671 `falsify_weird_attribute_names_still_report_unknown`
- 1700 `all_edges_info_returns_every_edge`
- 1717 `all_edges_info_requires_attribute_list`
- 1743 `all_edges_info_empty_network_is_empty_object`
- 1762 `read_commands_do_not_mutate_state`
- 1811 `float_attr_saturates_at_java_int_max_not_long_max`
- 1851 `float_round_matches_java_math_round_semantics`
- 1900 `float_round_uses_f64_addition_in_precision_band`
- 1936 `bucket_key_format_is_stable_across_precision_fix`

#### `src/server.rs`

- 408 `set_rsu_speed_limit_validates_parameters_and_rsu`
- 434 `bsm_unknown_rsu_id_reports_original_error`
- 445 `bsm_cursor_beyond_last_sequence_reports_invalid_cursor`
- 457 `bsm_attribute_validation_and_empty_buffer_fields`
- 493 `server_routes_signal_command_to_signal_api`
- 521 `server_routes_road_and_lane_commands_to_their_modules`
- 556 `response_newlines_do_not_break_framing`
- 580 `oversized_request_line_disconnects_and_service_keeps_accepting`
- 634 `idle_client_is_disconnected_by_read_timeout_without_failing_the_server`
- 666 `well_formed_request_still_gets_its_exact_bytes_over_the_socket`
- 696 `line_limit_boundary_accepts_exactly_at_limit_and_rejects_one_byte_more`
- 808 `line_framing_reads_chunked_lines_and_refills_buffer`
- 849 `line_framing_enforces_limit_at_exact_boundary`
- 907 `line_framing_handles_partial_eof_and_invalid_utf8`
- 946 `line_framing_distinguishes_idle_timeout_line_deadline_and_early_timer`
- 1030 `slow_segmented_request_exceeding_line_deadline_disconnects_and_service_recovers`
- 1064 `segmented_request_within_line_deadline_gets_exact_response`
- 1089 `line_deadline_resets_for_each_request_on_long_connection`
- 1117 `idle_half_line_is_disconnected_by_line_deadline_without_failing_the_server`
- 1140 `idle_before_first_byte_is_disconnected_by_read_timeout_not_line_deadline`
- 1162 `partial_request_without_newline_at_eof_is_still_processed`
- 1186 `invalid_utf8_request_line_disconnects_and_server_keeps_accepting`
- 1214 `blank_lines_are_skipped_without_response`
- 1246 `frame_response_is_exactly_one_line`
- 1270 `server_routes_detector_command_to_detector_api`
- 1299 `server_routes_obstacle_command_to_obstacle_api`
- 1336 `server_start_clears_obstacles`
- 1391 `server_routes_people_command_to_people_api`
- 1432 `server_start_clears_people`
- 1479 `server_simulation_restart_clears_people`
- 1551 `server_routes_nmv_command_to_nmv_api`
- 1609 `every_table_command_is_claimed_by_exactly_one_family`
- 1644 `every_table_command_is_dispatchable_and_unknown_commands_fall_back`
- 1686 `legacy_commands_are_registered_in_table_and_the_total_is_68`
- 1722 `vehicle_family_claim_set_has_23_commands_and_all_are_dispatchable`
- 1784 `server_routes_result_command_to_result_api`
- 1820 `client_params_never_change_where_result_files_land`
- 1857 `server_start_clears_result_recorder`
- 1890 `server_simulation_restart_clears_result_recorder`
- 1978 `trajectory_file_has_one_row_per_vehicle_per_step`
- 2007 `trajectory_groups_are_lexicographic_by_vehicle_id`
- 2035 `every_step_is_recorded_without_any_command_call`
- 2067 `trajectory_columns_match_the_current_vehicle_state`
- 2101 `start_clears_trajectory_samples_between_rounds`
- 2132 `empty_scene_does_not_create_a_trajectory_file`
- 2168 `vehicle_id_with_newline_or_comma_does_not_break_the_command`
- 2190 `req_log_path_is_cwd_relative_not_hardcoded`
- 2210 `serve_wires_result_dir_through_resolve_result_dir`
- 2231 `inc_serve_rejects_invalid_dt_before_touching_the_network`

#### `src/server_state.rs`

- 108 `reset_round_clears_sim_and_recorder`
- 133 `step_and_record_advances_sim_once`

#### `src/signal.rs`

- 961 `build_intersection_from_real_network`
- 993 `all_six_connectors_are_green_on_default_network`
- 1024 `semantic_readers_keep_phase_and_link_order`
- 1073 `state_chars_map_by_one_based_link_index`
- 1100 `remaining_green_time_equals_phase_time_minus_clock`
- 1135 `remaining_green_time_adds_next_phase_when_next_green`
- 1170 `remaining_green_time_saturates_on_huge_duration`
- 1191 `remaining_green_time_none_for_unknown_node`
- 1208 `state_shorter_than_link_index_degrades_with_warning`
- 1228 `broken_phase_chain_degrades_without_panic`
- 1249 `open_phase_ring_without_return_degrades_without_hang`
- 1268 `phase_key_must_equal_phase_no`
- 1306 `nonzero_offset_is_stored_with_warning_and_not_aligned`
- 1325 `node_without_timings_has_empty_phases_and_no_lights`
- 1341 `unrecognized_state_char_is_none_with_warning`
- 1370 `phase_change_flips_on_the_tick_that_reaches_phase_time`
- 1390 `phase_change_refreshes_now_light_from_the_new_phase`
- 1413 `phase_change_wraps_now_cycle_time_to_one`
- 1431 `phase_change_skips_intersections_without_timings`
- 1451 `rebuild_from_net_matches_xml_config`
- 1483 `apply_state_does_not_refresh_now_light_until_next_tick`
- 1527 `apply_state_checks_length_before_chars`
- 1565 `overshot_clock_survives_many_ticks_without_panic`
- 1608 `nonpositive_link_index_is_never_mapped`
- 1646 `apply_state_rebuilds_all_link_indices_not_just_old_keys`
- 1690 `apply_state_counts_chars_not_bytes`
- 1711 `rejected_writes_leave_state_untouched`
- 1766 `phase_change_equality_mutation_is_killed_by_now_cycle_time_overshoot`
- 1842 `apply_duration_preserves_cycle_clock`
- 1901 `apply_duration_shift_formula_is_source_faithful`
- 1952 `apply_duration_does_not_hang_on_broken_chain`
- 1996 `apply_duration_hangs_without_step_guard`
- 2012 `apply_duration_rolls_back_duration_when_chain_broken`
- 2043 `apply_duration_keeps_lights`
- 2085 `apply_duration_huge_duration_does_not_overflow`
- 2113 `apply_duration_rebuilds_phase_time_and_cycle`
- 2143 `apply_phase_moves_clock_to_exact_phase_start`
- 2189 `real_network_build_matches_embedded_facts`
- 2222 `signal_table_builds_from_an_inline_network_text_string`
- 2289 `ring_order_classifies_four_outcomes`
- 2314 `ring_times_accumulates_end_times_with_floor_at_zero`
- 2340 `build_warnings_distinguish_three_ring_breaks`
- 2390 `apply_duration_rejects_all_three_ring_breaks_with_zero_state_change`
- 2420 `broken_chain_reports_command_phase_not_break_site`
- 2439 `apply_duration_on_empty_phases_returns_no_phase`

#### `src/signal_api.rs`

- 533 `id_list_is_all_nodes_not_only_tl`
- 548 `id_list_is_java_list_text_not_json`
- 561 `id_list_empty_network_returns_empty_brackets`
- 568 `dispatch_claims_only_signal_commands`
- 584 `id_list_ignores_extra_or_invalid_params`
- 609 `single_info_all_attrs_matches_original`
- 645 `single_info_partial_attrs_returns_only_requested`
- 679 `is_cycle_point_is_computed_not_constant_zero`
- 715 `single_info_rejects_missing_attributes`
- 733 `single_info_rejects_non_string_attr`
- 749 `single_info_rejects_non_string_before_unknown_in_mixed_attribute_list`
- 762 `single_info_rejects_unknown_attribute`
- 790 `single_info_unknown_intersection`
- 812 `single_info_rejects_bad_traffic_light_id`
- 850 `multiple_info_two_ids_matches_original`
- 891 `multiple_info_truncates_fractional_traffic_light_id_like_java`
- 910 `multiple_info_skips_missing_ids`
- 934 `multiple_info_rejects_non_list_and_non_numeric`
- 965 `multiple_info_attr_error_fails_whole_command`
- 984 `all_info_requires_attribute_list`
- 1003 `all_info_returns_every_intersection`
- 1028 `multi_and_all_survive_hostile_input`
- 1075 `err_message_colon_asymmetry_matches_original`
- 1100 `phase_not_found_messages`
- 1123 `set_phase_state_validates_length_then_chars`
- 1150 `write_commands_return_success_strings_verbatim`
- 1170 `set_current_phase_updates_read_surface_immediately`
- 1206 `set_phase_state_takes_effect_on_next_tick`
- 1249 `write_commands_do_not_touch_vehicles`
- 1329 `write_commands_survive_hostile_params`
- 1444 `write_commands_accept_integral_floats`
- 1477 `set_phase_duration_rejects_non_positive`
- 1498 `set_phase_duration_error_messages`
- 1533 `set_phase_duration_rebuilds_cycle`
- 1575 `set_phase_duration_preserves_cycle_clock`
- 1606 `set_phase_duration_does_not_hang_on_broken_chain`
- 1634 `set_phase_duration_keeps_lights`
- 1668 `set_phase_duration_survives_hostile_params`
- 1748 `signal_prefixes_are_locked_verbatim`

#### `src/sim/demand.rs`

- 602 `early_return_paths_do_not_consume_a_draw`
- 626 `weighted_sampling_draws_once_per_call_and_follows_the_buckets`
- 648 `negative_ratios_do_not_shrink_the_sampling_total`
- 666 `negative_ratio_does_not_shrink_the_accumulator`
- 685 `tie_at_bucket_boundary_belongs_to_the_earlier_type`

#### `src/sim/lane_change.rs`

- 1494 `gain_choice_prefers_larger_threshold_margin_when_both_sides_legal_and_safe`
- 1520 `gain_choice_falls_back_to_willing_side_when_both_sides_legal_but_unsafe`
- 1558 `gain_choice_reports_dir_not_allowed_when_willing_side_is_the_blocked_one`
- 1590 `gain_choice_reports_both_directions_blocked_when_neither_side_is_legal`
- 1607 `gain_choice_picks_the_sole_legal_side_when_it_is_also_willing`
- 1639 `pick_lane_candidate_prefers_reaching_lane_over_crowded_one`
- 1653 `pick_lane_candidate_picks_fewer_vehicles_when_priority_ties`
- 1667 `pick_lane_candidate_keeps_first_seen_on_full_tie`
- 1679 `pick_lane_candidate_tie_break_semantics_stay_distinct`
- 1690 `pick_lane_candidate_returns_none_for_empty_candidates`
- 1700 `first_seen_candidates_carry_no_vehicle_count`
- 1724 `fewer_vehicles_treats_unknown_count_as_most_crowded`
- 1787 `leftmost_lane_has_no_left_direction`
- 1796 `rightmost_lane_has_no_right_direction`
- 1805 `middle_lane_has_both_directions`
- 1814 `solid_line_at_position_blocks_only_that_side`
- 1824 `solid_line_within_lookahead_blocks_even_when_position_is_clear`
- 1834 `solid_line_behind_position_does_not_block`
- 1844 `road_length_bound_none_falls_back_to_solid_line_semantics`
- 1870 `road_length_bound_blocks_both_directions_outside_road`
- 1887 `single_lane_road_disables_both_directions`
- 1900 `solid_directions_ignore_road_bound_while_final_directions_apply_it`
- 1919 `road_bound_field_requires_an_actually_vetoed_direction`
- 1935 `line_bound_off_leaves_final_directions_equal_to_solid`
- 1963 `accel_escape_moves_away_from_occupied_right_acceleration_lane`
- 1969 `accel_escape_moves_away_from_occupied_left_acceleration_lane`
- 1977 `accel_escape_checks_left_neighbour_first_when_both_sides_occupied`
- 1983 `accel_escape_does_not_trigger_without_occupied_acceleration_lane`

#### `src/sim/protocol.rs`

- 326 `protocol_rsu_active_matches_enabled_name_only`

#### `src/sim/stats.rs`

- 291 `types_resolve_through_the_sim_reexport`
- 307 `debug_field_order_starts_with_the_first_listed_field`
- 324 `edge_stat_averages_are_none_without_samples`
- 342 `add_assign_touches_every_field`

#### `src/sim/tests/capture_points.rs`

- 14 `ac1_passing_vehicle_is_counted_at_the_capture_point`
- 62 `c4_same_second_average_uses_this_step_speed_per_vehicle`
- 99 `ac2_reset_zeroes_samples_but_keeps_current_points`
- 129 `ac3_one_step_across_two_points_records_both`
- 167 `has_moved_reports_nan_as_not_moved`
- 192 `ac4_step_below_guard_produces_no_sample`
- 229 `ac5_crossing_node_samples_up_to_road_end_only`
- 291 `ac3_exit_step_samples_up_to_road_end`
- 329 `ac4_landing_step_samples_overflow_on_downstream_edge`
- 372 `ac6_reset_equals_freshly_constructed_simulator`
- 411 `ac7_network_without_points_keeps_table_empty_throughout`

#### `src/sim/tests/chain.rs`

- 18 `chain_cap_conn_admission_gates_on_entry_clear_reach_and_connector_tail`
- 98 `chain_cap_lc_yield_returns_cap_and_counts_only_when_binding`
- 146 `chain_cap_lookahead_reads_downstream_lane_only_when_enabled`
- 223 `chain_call_from_update_vehicles_applies_conn_admission_cap`

#### `src/sim/tests/config.rs`

- 28 `env_flag_tristate_semantics`
- 59 `env_flag_default_on_tristate_semantics`
- 114 `env_switches_wire_to_correct_polarity`
- 259 `env_switch_lists_match_from_lookup_and_field_map_bidirectionally`
- 402 `spawn_hold_steps_lookup_lands_on_pinned_endpoints`
- 434 `inc_dt_must_be_a_positive_finite_number`
- 484 `inc_dt_upper_bound_is_strictly_below_one_second`
- 537 `inc_dt_arg_is_parsed_and_validated_in_one_step`
- 560 `inc_port_arg_rejects_unparseable_and_out_of_range_values`
- 592 `parse_seed_accepts_decimal_hex_and_rejects_garbage`
- 618 `seed_config_tristate_semantics`
- 634 `demand_seed_reproduces_buckets_independently`

#### `src/sim/tests/demand.rs`

- 17 `safe_init_speed_matches_java_reference_pointwise`
- 57 `init_gap_consistent_switch_is_wired`
- 87 `safe_init_speed_is_monotone_in_gap_and_leader_speed`
- 120 `internal_id_generation_skips_ids_taken_by_external_vehicles`

#### `src/sim/tests/halt_counter.rs`

- 10 `diagnostic_halt_counters_use_the_predicate_caliber`

#### `src/sim/tests/history.rs`

- 3 `history_record_birth_entrance_count_only_with_timestamp`
- 20 `history_record_vehicle_samples_use_explicit_ids_slice`

#### `src/sim/tests/lane_change.rs`

- 6 `account_lc_no_target_keeps_public_identity`
- 31 `classify_forced_lc_matches_source_semantics`
- 51 `no_final_target_leaves_mandatory_decision_untouched`
- 69 `final_target_lane_hook_moves_one_neighbour_per_step`
- 99 `final_target_lane_survives_edge_change`
- 129 `arrived_target_suppresses_lane_change`
- 151 `blocked_target_keeps_mandatory_without_changing_side`
- 175 `esc_prob_drop_stays_zero_when_escape_switch_is_off`
- 212 `esc_prob_drop_ignores_non_escape_probability_drops`
- 235 `esc_prob_drop_counts_escape_attempts_discarded_by_probability_gate`
- 260 `esc_start_and_prob_drop_are_disjoint`

#### `src/sim/tests/motion.rs`

- 16 `motion_road_phase_advance_sets_speed_accel_distance_and_position`
- 44 `motion_cross_node_enters_connector_phase_with_negative_position`
- 96 `motion_one_step_landing_sets_entrance_time_and_exit_removes_vehicle`

#### `src/sim/tests/routing.rs`

- 2 `route_between_prefers_fewest_hops_and_is_deterministic`
- 38 `route_between_handles_degenerate_nets_without_panic`
- 62 `refresh_route_applies_only_when_plan_hits_current_edge`
- 110 `route_edge_distinguishes_planned_minus_one_from_exhausted`
- 150 `route_plan_takes_effect_on_edge_entry_and_survives_plan_exhaustion`
- 202 `plan_with_unknown_edges_never_fires`
- 227 `route_on_edge_entry_seam_keeps_trim_plan_and_exhaustion_semantics`

#### `src/sim/tests/vehicle.rs`

- 1 `pedestrian_stop_hold_counts_old_speed_and_releases_at_ten`
- 28 `pedestrian_stop_hold_is_step_based_and_saturates_safely`
- 45 `next_pedestrian_stop_hold_matches_stateful_helper`
- 63 `pedestrian_stop_hold_overrides_free_flow_then_releases_on_tenth_frame`
- 85 `pedestrian_stop_hold_does_not_intercept_controlled_or_frozen_vehicles`
- 105 `pedestrian_stop_hold_runs_during_natural_spawn_hold`
- 145 `spawn_hold_steps_hold_naturally_spawned_speed`
- 205 `spawn_hold_limits_acceleration_but_allows_braking`

#### `src/sim/tests/zipper.rs`

- 5 `zip_release_frames_config_tristate_semantics`
- 28 `zip_release_off_still_caps_to_zero`
- 43 `zip_release_after_n_frames_with_moving_partner`
- 62 `zip_release_keeps_capping_when_partner_is_stopped`
- 77 `zip_release_requires_reaching_n_frames`
- 99 `zipper_ignores_red_connectors`
- 131 `zipper_keeps_all_when_green`
- 183 `zipper_skips_when_filter_leaves_one`
- 213 `zipper_ignores_red_connector_vehicles`
- 242 `conn_leader_same_conn_hides_the_other_connector`
- 295 `zipper_inert_on_default_network`
- 360 `conn_index_matches_linear_scan_on_real_network`
- 429 `conn_index_first_wins_on_duplicate_quadruple`
- 480 `zipper_gate_filter_is_safe_on_unmapped_lights`
- 583 `zipper_prunes_every_non_green_and_survives_all_red`

#### `src/sim/tests.rs`

- 38 `connector_position_extrapolates_upstream`
- 60 `landing_on_connector_endpoint_overlaps_conn_length`
- 92 `lane_offset_is_consistent_between_interpolate_and_extrapolate`
- 119 `degenerate_geometry_falls_back_to_first_point`
- 164 `interpolate_follows_per_segment_normal_on_multi_segment_road`
- 194 `interpolate_uses_true_last_segment_when_tail_vertex_reappears_mid_polyline`
- 206 `interpolate_skips_zero_length_segments_and_handles_empty_geometry`
- 231 `new_simulator_has_inert_extensions`
- 249 `set_inject_speed_writes_next_frame_speed`
- 268 `set_final_target_lane_writes_and_accepts_none`
- 289 `set_route_plan_writes_plan_and_preserves_route_edge`
- 314 `set_route_edge_writes_three_states`
- 333 `freeze_is_idempotent_and_keeps_speed`
- 358 `reset_gives_round_two_the_same_trajectory_as_a_fresh_sim`
- 409 `write_methods_are_order_independent`
- 437 `reset_clears_extensions`
- 484 `reset_leaves_no_command_written_state_for_next_round`
- 519 `step_clears_departed_tick`
- 530 `veh_stats_records_entrance_and_sample`
- 549 `arrived_tick_only_on_exit`
- 575 `interpolate_uses_geom_lane_center_offset`
- 592 `controlled_vehicle_ignores_target_lane_for_one_step`
- 618 `frozen_vehicle_keeps_position_and_speed`
- 642 `frozen_vehicle_applies_injected_speed_without_moving`
- 679 `unfrozen_vehicle_with_injection_still_moves`
- 695 `veh_stats_samples_once_per_step`
- 756 `lane_speed_cap_matches_type_cap_at_default`
- 790 `lane_speed_cap_reads_overlay_after_set_speed_limit`
- 822 `lane_speed_cap_overlay_respects_type_cap`
- 859 `follow_lane_cap_switch_caps_follow_branch_only`
- 912 `free_flow_speed_is_capped_by_overlay_limit`
- 1081 `injected_vehicle_keeps_initial_speed_for_four_steps`
- 1130 `naturally_spawned_vehicle_holds_four_steps_from_step_one`
- 1179 `injected_vehicles_hold_speed_independently`
- 1212 `reinjected_vehicle_restarts_hold_counter`
- 1258 `lc_lane_width_switch_uses_lane_width_not_road_width`
- 1301 `lc_reset_hop_clears_gains_only_on_connection_hops`
- 1341 `sim_stats_field_names_and_order_match_pre_macro_declaration`
- 1400 `add_assign_is_equivalent_to_hand_written_fieldwise_sum`
- 1496 `merge_stats_accumulates_like_add_assign`
- 1549 `krauss_stop_speed_reproduces_documented_gap10_solution`
- 1575 `krauss_follow_speed_at_rest_uses_closed_form_over_gap_minus_min_gap`
- 1613 `krauss_follow_speed_emergency_branch_clamps_to_max_decel`
- 1641 `krauss_follow_speed_boundaries_stay_finite_and_non_negative`
- 1674 `lc_probability_normal_branch_matches_source_closed_form`
- 1701 `lc_probability_with_zero_gap2pred_skips_division_and_stays_finite`
- 1738 `lc_probability_exp_overflow_saturates_without_nan`
- 1781 `lc_probability_floor_clamps_small_probability_to_half`
- 1810 `is_safe_for_target_uses_source_max_decel_owner_per_branch`
- 1905 `conn_progress_maps_negative_position_to_clamped_progress`
- 1930 `conn_progress_survives_malformed_connector_length`
- 1944 `conn_progress_round_trips_within_connector`
- 1973 `zipper_constraints_order_by_remaining_distance_to_merge_point`
- 2003 `zipper_constraints_tie_breaks_by_id_not_hashmap_order`
- 2096 `phase_flips_on_21st_whole_second_tick`
- 2124 `non_default_dt_clock_accumulates_and_ticks_whole_seconds`
- 2173 `new_simulator_builds_signal_table`
- 2196 `phase_cycle_wraps_at_cycle_time`
- 2222 `duration_unit_is_sim_seconds_not_steps`
- 2250 `reset_rebuilds_signal_table`
- 2278 `phase_change_is_inert_on_default_network`
- 2394 `gating_stops_at_len_minus_5_5_when_red`
- 2424 `gating_blocks_crossing_when_red`
- 2440 `gating_releases_when_green`
- 2469 `gating_is_inert_when_all_green`
- 2491 `gating_skips_connector_vehicles_and_non_leaders`
- 2559 `green_light_lookahead_only_when_under_3s`
- 2603 `gating_survives_node_without_signal_timing`
- 2631 `gating_with_negative_gap_stops_without_panic`
- 2661 `gating_survives_absurdly_short_lane`
- 2692 `gating_treats_yellow_like_red`
- 2753 `green_lookahead_does_not_overflow_on_huge_duration`
- 2855 `new_simulator_has_empty_time_series_and_overlay`
- 2871 `demand_stack_builds_identity_without_changing_bucket_counts`
- 2907 `demand_stack_pops_lifo_and_requeues_identity_to_next_second`
- 2962 `demand_stack_id_collision_bumps_bucket_index`
- 2986 `demand_lambda_two_decimals_matches_source_rounding`
- 3011 `demand_lambda_2dp_switch_changes_sampled_demand`
- 3040 `entrance_count_counts_spawns_per_edge_and_bucket`
- 3062 `entrance_count_ignores_entering_a_new_edge`
- 3092 `exit_travel_time_equals_leave_minus_enter`
- 3140 `time_average_speed_is_zero_for_empty_edge_and_mean_for_loaded_edge`
- 3185 `speed_accel_written_every_step_including_all_zero`
- 3220 `on_road_phase_agrees_with_pos_sign_for_both_phases`
- 3250 `reset_clears_all_three_time_series_tables`
- 3281 `reset_clears_lane_overlay`
- 3310 `falsify_spawn_at_time_zero_lands_in_bucket_zero`
- 3327 `falsify_extreme_times_do_not_overflow_or_panic`
- 3365 `falsify_same_second_buckets_merge_despite_float_error`
- 3442 `falsify_unknown_edge_returns_empty_without_panic`
- 3502 `lane_availability_predicates_have_three_distinct_truth_tables`
- 3538 `emergency_lane_blocks_departure_and_hop_but_not_target`
- 3561 `closed_lane_is_not_a_departure_lane`
- 3584 `closed_current_lane_blocks_both_change_directions`
- 3612 `closed_current_lane_blocks_lane_change_decision`
- 3662 `closed_target_lane_still_accepts_a_lane_change`
- 3707 `banned_lane_is_not_a_gain_change_target`
- 3793 `banned_lane_is_still_a_mandatory_change_target`
- 3830 `mandatory_target_prefers_the_less_crowded_side`
- 3873 `closed_lane_is_not_a_next_hop`
- 3939 `empty_overlay_leaves_every_predicate_true_on_every_lane`
- 3966 `falsify_all_lanes_closed_spawns_nothing_without_hanging`
- 3988 `falsify_non_positive_lane_numbers_are_rejected`
- 4009 `lane_existence_follows_xml_lane_numbers_not_the_interval`
- 4026 `falsify_unknown_edge_is_rejected_by_all_predicates`
- 4040 `falsify_banned_types_with_duplicates_and_extremes_are_deterministic`
- 4063 `closing_a_lane_does_not_evict_its_vehicles`
- 4098 `cars_on_lane_is_subset_of_cars_on_edge`
- 4149 `spawn_pipeline_lane_pick_shares_formula_but_seeds_differ_by_path`
- 4210 `birth_sources_share_defaults_but_keep_documented_differences`
- 4335 `conn_leader_index_filters_same_connector_excludes_me_and_leaves_downstream_to_fallback`
- 4384 `conn_tail_progress_index_takes_min_same_connector_skips_me_and_handles_illegal_len`
- 4431 `conn_leader_tie_at_equal_progress_resolves_by_rank`
- 4471 `emit_bsms_uses_explicit_ids_slice_not_step_ids_field`
- 4512 `stat_edge_time_series_uses_explicit_ids_slice_not_step_ids_field`
- 4564 `step_publishes_sorted_snapshot_for_post_step_reads_and_skips_removed_ids`
- 4594 `update_vehicles_returns_sorted_snapshot_and_leaves_step_ids_to_step`
- 4608 `simulator_binds_and_steps_nmv_runtime_only_when_inputs_exist`

#### `src/sim/view/tests.rs`

- 26 `static_view_carries_the_schema_version_and_is_deterministic`
- 36 `roads_lanes_connectors_nodes_are_sorted_by_their_contract_keys`
- 94 `curved_connector_is_sampled_as_an_eleven_point_bezier`
- 129 `connector_path_endpoints_match_the_kernel_lane_points`
- 161 `lane_edges_are_half_width_from_the_centerline`
- 211 `bounds_cover_every_centerline_point`
- 230 `signals_match_the_kernel_intersection_table`
- 269 `rsu_view_has_vsl_zone_matches_the_kernel_predicate`
- 335 `vehicle_types_are_deduplicated_and_sorted`
- 368 `capture_points_are_sorted_and_empty_on_a_net_without_them`
- 385 `view_static_is_a_pure_projection_of_the_simulator`
- 421 `frame_header_fields_come_straight_from_the_kernel`
- 434 `frame_vehicles_mirror_the_observer_seam_and_are_sorted_by_id`
- 480 `frame_vehicle_with_negative_pos_but_no_conn_is_not_on_a_connector`
- 500 `frame_vehicle_on_connector_endpoint_is_still_on_the_connector`
- 518 `frame_vehicle_on_a_connector_keeps_a_negative_pos_and_its_identity`
- 536 `frame_events_are_the_kernel_tick_increments`
- 553 `frame_signals_report_the_current_light_per_link`
- 597 `signal_state_carries_the_runtime_phase_clock`
- 655 `frame_lane_overlays_carry_only_written_fields_as_none_or_some`
- 678 `frame_rsu_state_matches_the_kernel_rsu_status`
- 692 `frame_rsu_state_is_none_without_an_rsu`
- 699 `frame_dynamic_tables_are_empty_and_sorted_on_a_plain_net`
- 712 `frame_obstacles_people_detectors_follow_their_tables`
- 746 `frame_people_are_deduplicated_and_sorted_by_id`
- 762 `frame_obstacles_are_the_append_list_not_a_by_id_view`
- 791 `frame_nmv_projects_the_runtime_agents_sorted_by_id`
- 857 `view_frame_with_nmv_is_read_only`
- 900 `frame_detector_views_carry_the_current_second_values`
- 1008 `view_frame_is_read_only_against_a_parallel_simulator`
- 1056 `view_frame_is_read_only_across_a_reset`
- 1094 `view_frame_does_not_perturb_the_vehicle_id_sequence`
- 1119 `static_view_and_frame_view_survive_a_json_round_trip`
- 1168 `node_views_carry_positions_from_route_endpoints_excluding_rd_connectors`
- 1208 `deserialization_rejects_an_older_schema_version`
- 1233 `deserialization_rejects_unknown_fields`
- 1271 `integer_typed_fields_serialize_without_a_decimal_point`
- 1301 `every_dto_declares_deny_unknown_fields`
- 1786 `view_dto_field_sets_are_bound_to_network_sources`
- 1910 `degenerate_connector_has_empty_path_and_no_control`
- 1958 `empty_network_bounds_are_all_zero`
- 1991 `push_point_ignores_non_finite_and_keeps_finite_box`

#### `src/sim/vsl.rs`

- 884 `vsl_control_semantic_entries_own_zone_broadcast_and_phy_cleanup`
- 1020 `trim_bsms_drops_oldest_when_over_capacity`
- 1034 `rsu_set_speed_limit_seam_owns_validation_and_texts`
- 1117 `build_vsl_zone_tail_is_capped_at_100m`
- 1147 `build_vsl_zone_tail_is_clamped_to_a_short_upstream_road`
- 1157 `vsl_vehicle_state_reports_zone_latch_and_leader_gap`
- 1188 `build_vsl_zone_limits_vehicle_inside_the_upstream_tail`
- 1208 `bsm_carries_source_attribute_set`
- 1253 `vsl_control_default_equals_a_fresh_round`
- 1322 `rsu_speed_limit_broadcast_is_deferred_to_whole_second_phase`
- 1382 `rsu_status_struct_fields_follow_the_source_state`
- 1463 `phy_vsl_applies_on_downlink_and_records_broadcast`
- 1484 `phy_vsl_downlink_loss_keeps_old_value_then_tx_power_restores_update`
- 1505 `phy_vsl_outside_zone_ignores_then_entering_applies`
- 1526 `phy_vsl_leaving_zone_clears_at_10hz_and_reentry_reapplies`
- 1560 `phy_vsl_vehicle_exit_prunes_state_and_reset_clears_everything`
- 1585 `phy_vsl_disabled_rsu_does_not_broadcast_or_apply`
- 1609 `phy_vsl_clear_keeps_other_vehicle_state_but_restores_shared_cap`
- 1637 `phy_vsl_in_flight_downlink_drops_when_receiver_vehicle_exits`
- 1657 `phy_vsl_in_flight_downlink_still_delivers_after_rsu_disabled`

#### `src/sim/wireless.rs`

- 601 `mode_parse_accepts_only_phy_and_defaults_to_ideal`
- 613 `mode_parse_accepts_phy_mac_without_changing_phy_and_ideal`
- 637 `path_loss_matches_java_formula_and_zero_distance_is_infinite_power`
- 648 `doppler_noise_hits_the_java_cap_for_moving_vehicles`
- 659 `radial_speed_matches_java_receiver_relative_to_sender`
- 676 `phy_accepts_high_power_and_drops_below_sensitivity`
- 693 `sensitivity_and_sir_equality_boundaries_are_accepting`
- 741 `arrival_time_equals_generation_plus_propagation_plus_frame_duration`
- 757 `drain_uses_strict_less_than_boundary`
- 773 `same_instant_delivery_keeps_submission_order_and_distance_orders_arrival`
- 802 `shadow_cache_is_reused_only_while_positions_are_unchanged`
- 813 `shared_shadowing_cache_is_order_independent_and_reuses_only_at_same_position`
- 830 `shadow_keys_distinguish_single_and_pair_with_same_text`
- 848 `independent_seed_stream_is_reproducible_and_excludes_sim_seed`
- 861 `gamma_fading_has_unit_mean_for_default_parameters`
- 872 `config_reads_wireless_mode_and_independent_seed_with_fallbacks`
- 915 `phy_mode_power_changes_uplink_reception_while_ideal_is_circle_based`
- 949 `phy_mode_only_rsu_sensitivity_change_also_moves_reception_boundary`
- 964 `in_flight_event_survives_vehicle_exit_and_reset_clears_pending`
- 1010 `wireless_seed_moves_channel_rng_but_not_traffic_trajectory`
- 1060 `non_positive_or_non_finite_phy_rate_is_dropped_not_queued_forever`
- 1074 `disabled_rsu_drops_due_arrivals_instead_of_caching_them`
- 1108 `load_obu_false_vehicles_do_not_transmit_in_phy_mode`
- 1133 `estimated_generation_order_does_not_leak_into_phy_sequence`
- 1168 `downlink_vsl_frame_bits_matches_java_string_lengths`
- 1182 `downlink_vsl_uses_rsu_tx_power_and_not_obu_tx_power`
- 1207 `downlink_vsl_arrival_formula_and_drain_order`

#### `src/sim/wireless_mac/app_tests.rs`

- 59 `obu_bsm_ticks_reach_rsu_cache_in_arrival_order`
- 90 `network_dedup_drops_repeated_source_sequence`
- 111 `rsu_vsl_tick_enqueues_broadcast_with_m2b_frame_bits_and_accounts`
- 147 `obu_vsl_delivery_applies_in_zone_and_clears_on_expiry_tick`
- 180 `phy_mac_prunes_phy_vsl_when_vehicle_no_longer_has_obu`
- 192 `stats_are_none_outside_phy_mac_and_zero_for_empty_phy_mac`
- 221 `phy_mac_seed_replays_identically_and_never_moves_trajectory`
- 245 `bad_phy_rate_programmatic_network_still_transmits_bsm`
- 272 `defer_nav_and_tx_counters_visible_through_stats_accessor`

#### `src/sim/wireless_mac/channel.rs`

- 657 `broadcast_reaches_all_other_nodes_and_sender_ends_transmitting`
- 689 `on_rx_start_rx_busy_when_already_receiving`
- 713 `delayed_overlapping_transmission_raises_interference_and_fails_sir`
- 751 `interference_outside_range_is_not_counted`
- 776 `sensitivity_and_sir_equality_boundaries_are_accepting`
- 814 `nav_is_written_only_for_tx_reachable_nodes`
- 839 `physical_carrier_sense_uses_energy_detection_threshold_zero`
- 872 `shadow_cache_reuses_until_positions_move`
- 896 `deterministic_replay_and_seed_isolation_for_channel`
- 918 `unicast_only_schedules_target_and_missing_target_is_not_sent`
- 942 `frame_duration_matches_fixed_six_mbps_java_formula`

#### `src/sim/wireless_mac/mac_tests.rs`

- 24 `data_retry_after_lost_ack_succeeds`
- 61 `rts_retry_after_lost_cts_succeeds`
- 146 `enqueue_assigns_sequence_and_tick_is_noop_when_empty_or_busy`
- 170 `broadcast_transmits_after_difs_plus_backoff_then_returns_idle`
- 201 `unicast_small_data_direct_and_ack_completes`
- 218 `unicast_large_data_uses_rts_cts_ack_handshake`
- 238 `rts_threshold_is_strictly_greater_than_1500_bits`
- 249 `nav_busy_delays_difs_and_backoff_starts_only_after_idle`
- 273 `retry_exhaustion_drops_unicast_data_after_four_attempts`
- 296 `rts_timeout_retries_and_drops_at_data_limit_source_quirk`
- 317 `ack_timeout_after_cts_switches_back_to_rts_without_retry_increment`
- 341 `ack_is_scheduled_sifs_after_data_reception_end`
- 358 `broadcast_queue_chains_next_frame_after_first_tx_end`
- 373 `second_unicast_frame_dropped_due_to_zero_ack_sequence_source_quirk`
- 390 `update_node_state_normalizes_bad_phy_rate_like_xml_fallback`

#### `src/sim/wireless_mac/tests.rs`

- 52 `event_time_equality_matches_total_order`
- 67 `advance_to_uses_strict_less_than_boundary`
- 85 `same_instant_events_dispatch_in_insertion_order`
- 112 `application_and_mac_periodic_timers_match_java_schedule`
- 155 `rsu_vsl_periodic_ticks_continue_without_target_or_zone`
- 175 `stepping_deadlines_matches_single_horizon_without_loss_or_duplicate`
- 199 `independent_rng_seed_reproduces_sequence_and_moves_only_mac_offsets`
- 229 `periodic_streams_are_not_scheduled_when_start_reaches_end_time`
- 257 `removed_node_events_are_dropped_and_reregistration_is_a_new_generation`
- 288 `phy_mac_registers_obu_vehicles_and_enabled_rsu_only`
- 329 `first_step_timers_start_at_current_time_and_advance_to_current_plus_dt`
- 360 `removed_vehicle_and_disabled_rsu_stop_new_events_and_drop_scheduled`
- 384 `reset_restores_initial_state_and_replay_matches_fresh_sim`
- 431 `phy_mac_never_runs_ideal_circle_or_m2_single_rsu_paths`
- 454 `phy_mac_wireless_seed_moves_wireless_timers_but_not_traffic`
- 506 `empty_node_set_steps_are_harmless`
- 519 `production_source_has_no_unbounded_app_request_queue`

#### `src/vehicle_api.rs`

- 1124 `all_22_attributes_present`
- 1139 `is_transfer_is_integer`
- 1154 `transfer_edge_is_upstream`
- 1175 `max_speed_reads_shared_type_value`
- 1197 `route_edge_id_vs_next_edge_id`
- 1236 `unknown_attribute_errors_on_new_command`
- 1266 `get_multiple_vehicles_info_fails_whole_on_missing_id`
- 1299 `legacy_attributes_unchanged_except_a_half`
- 1326 `acceleration_overflow_is_clamped_not_null`
- 1370 `round_double_large_finite_values_keep_precision`
- 1393 `round_double_regular_values_keep_four_decimals`
- 1428 `round_double_clamps_overflow_like_java_math_round`
- 1451 `round_double_applies_to_protocol_values_only`
- 1467 `constant_and_derived_attributes`
- 1488 `angle_follows_multisegment_geom_contract`
- 1505 `segment_angle_handles_unknown_edge`
- 1621 `set_single_vehicle_speed_one_step_semantics`
- 1638 `set_single_vehicle_speed_rejects_unknown_id_and_clamps_at_application`
- 1656 `set_multiple_vehicles_speed_validation_and_no_rollback`
- 1691 `set_single_vehicle_acceleration_adds_a_dt`
- 1716 `set_single_vehicle_max_speed_is_shared`
- 1748 `empty_list_semantics_differ_per_command`
- 1766 `controlled_vehicle_skips_lane_change_decisions`
- 1785 `controlled_vehicle_skips_zip_and_following`
- 1806 `write_commands_reject_non_finite_values`
- 1833 `set_single_vehicle_target_lane_writes_field_without_teleport`
- 1852 `set_single_vehicle_target_lane_rejects_bad_lane_and_missing_id`
- 1885 `set_multiple_vehicles_target_lane_implements_intent`
- 1973 `set_single_vehicle_route_writes_plan_and_refreshes_on_hit`
- 1998 `set_single_vehicle_route_refresh_uses_plan_shortcut`
- 2015 `set_single_vehicle_route_no_ops_below_two_tokens`
- 2050 `set_single_vehicle_route_checks_vehicle_before_parsing`
- 2100 `set_single_vehicle_route_reports_java_parse_message`
- 2129 `set_single_vehicle_route_accepts_unknown_edges_without_effect`
- 2149 `route_hit_with_unknown_target_echoes_the_planned_edge`
- 2180 `route_plan_fires_only_after_entering_the_planned_edge`
- 2215 `set_multiple_vehicles_route_batch_semantics`
- 2292 `add_vehicle_places_car_in_active_table`
- 2335 `add_vehicle_validation_order_is_type_id_edge_lane`
- 2384 `add_vehicle_does_not_write_edge_entrance_time`
- 2460 `add_vehicle_xy_resolves_geometry`
- 2558 `move_single_vehicle_freezes_at_target`
- 2623 `moved_vehicle_accepts_speed_write_without_displacing`
- 2682 `moved_vehicle_extreme_speed_writes_stay_pinned`
- 2734 `move_multiple_vehicles_validates_all_lists`
- 2784 `remove_vehicle_keeps_stats_but_not_arrived`
- 2809 `tick_lists_are_step_deltas`
- 2854 `statistics_cover_every_seen_vehicle`
- 2944 `lane_boundary_distances_three_flavors`
- 2990 `forward_path_points_semantics`
- 3044 `text_replies_are_java_lists_not_json`
- 3089 `empty_vehicle_id_is_rejected`
- 3118 `acceleration_is_computed_on_read`
- 3138 `acceleration_of_natural_vehicle_matches_kernel_cache`
- 3154 `integer_params_reject_out_of_range_values`
- 3218 `other_numeric_entries_do_not_truncate`
- 3256 `round_double_overflow_keeps_a_number`
- 3299 `fail_with_joins_prefix_and_body_verbatim`
- 3314 `fail_with_accepts_any_display_body`
- 3331 `fail_with_survives_hostile_bodies`
- 3351 `protocol_prefixes_are_locked_verbatim`

#### `src/vehicle_attrs.rs`

- 273 `vehicle_attrs_keys_match_the_declared_list`
- 305 `placement_keeps_upstream_edge_on_connector_phase`
- 330 `next_edge_id_falls_back_to_minus_one`

共 **1097** 个测试。
<!-- doc_sync:end -->
