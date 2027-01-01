#[path = "semantic/abs_field_views.rs"]
mod abs_field_views;
#[path = "semantic/abs_view_results.rs"]
mod abs_view_results;
#[path = "semantic/arena_cleanup.rs"]
mod arena_cleanup;
#[path = "semantic/arena_ends.rs"]
mod arena_ends;
#[path = "semantic/arena_holders.rs"]
mod arena_holders;
#[path = "semantic/arenas.rs"]
mod arenas;
#[path = "semantic/argument_types.rs"]
mod argument_types;
#[path = "semantic/arm_escapes.rs"]
mod arm_escapes;
#[path = "semantic/arm_joins.rs"]
mod arm_joins;
#[path = "semantic/array_copy.rs"]
mod array_copy;
#[path = "semantic/arrays.rs"]
mod arrays;
#[path = "semantic/bool_coverage.rs"]
mod bool_coverage;
#[path = "semantic/borrowing.rs"]
mod borrowing;
#[path = "semantic/boxed.rs"]
mod boxed;
#[path = "semantic/branch_local_views.rs"]
mod branch_local_views;
#[path = "semantic/branch_releases.rs"]
mod branch_releases;
#[path = "semantic/branch_state_messages.rs"]
mod branch_state_messages;
#[path = "semantic/branch_value_types.rs"]
mod branch_value_types;
#[path = "semantic/branch_views.rs"]
mod branch_views;
#[path = "semantic/call_path_targets.rs"]
mod call_path_targets;
#[path = "semantic/call_result_views.rs"]
mod call_result_views;
#[path = "semantic/case_arm_values.rs"]
mod case_arm_values;
#[path = "semantic/case_branch_returns.rs"]
mod case_branch_returns;
#[path = "semantic/case_literal_arms.rs"]
mod case_literal_arms;
#[path = "semantic/case_received_types.rs"]
mod case_received_types;
#[path = "semantic/case_view_scope.rs"]
mod case_view_scope;
#[path = "semantic/casts.rs"]
mod casts;
#[path = "semantic/chosen_elements.rs"]
mod chosen_elements;
#[path = "semantic/compound_places.rs"]
mod compound_places;
#[path = "semantic/conditional_assignment_values.rs"]
mod conditional_assignment_values;
#[path = "semantic/conditional_reads.rs"]
mod conditional_reads;
#[path = "semantic/conditional_types.rs"]
mod conditional_types;
#[path = "semantic/conditional_values.rs"]
mod conditional_values;
#[path = "semantic/console_form.rs"]
mod console_form;
#[path = "semantic/constant_arguments.rs"]
mod constant_arguments;
#[path = "semantic/constant_reads.rs"]
mod constant_reads;
#[path = "semantic/constructor_call_graph.rs"]
mod constructor_call_graph;
#[path = "semantic/constructor_resolution.rs"]
mod constructor_resolution;
#[path = "semantic/contextual_constructor_types.rs"]
mod contextual_constructor_types;
#[path = "semantic/contract_messages.rs"]
mod contract_messages;
#[path = "semantic/dotted_call_resolution.rs"]
mod dotted_call_resolution;
#[path = "semantic/drop.rs"]
mod drop;
#[path = "semantic/dynamic.rs"]
mod dynamic;
#[path = "semantic/element_reads.rs"]
mod element_reads;
#[path = "semantic/endless_instances.rs"]
mod endless_instances;
#[path = "semantic/enum_payload_moves.rs"]
mod enum_payload_moves;
#[path = "semantic/enum_redundant_wildcard.rs"]
mod enum_redundant_wildcard;
#[path = "semantic/enum_view_payloads.rs"]
mod enum_view_payloads;
#[path = "semantic/enums.rs"]
mod enums;
#[path = "semantic/erg_argument_moves.rs"]
mod erg_argument_moves;
#[path = "semantic/escaping_views.rs"]
mod escaping_views;
#[path = "semantic/exit_lists.rs"]
mod exit_lists;
#[path = "semantic/explicit_copy_packs.rs"]
mod explicit_copy_packs;
#[path = "semantic/explicit_copy_types.rs"]
mod explicit_copy_types;
#[path = "semantic/explicit_intrinsic_forms.rs"]
mod explicit_intrinsic_forms;
#[path = "semantic/explicit_receiver_call_graph.rs"]
mod explicit_receiver_call_graph;
#[path = "semantic/explicit_receiver_parity.rs"]
mod explicit_receiver_parity;
#[path = "semantic/explicit_receiver_parity_checks.rs"]
mod explicit_receiver_parity_checks;
#[path = "semantic/explicit_receiver_parity_guards.rs"]
mod explicit_receiver_parity_guards;
#[path = "semantic/explicit_receiver_parity_views.rs"]
mod explicit_receiver_parity_views;
#[path = "semantic/field_read_objects.rs"]
mod field_read_objects;
#[path = "semantic/float_negation.rs"]
mod float_negation;
#[path = "semantic/for_range_types.rs"]
mod for_range_types;
#[path = "semantic/fresh_before_leave.rs"]
mod fresh_before_leave;
#[path = "semantic/fresh_view_fields.rs"]
mod fresh_view_fields;
#[path = "semantic/generics.rs"]
mod generics;
#[path = "semantic/guard_observation.rs"]
mod guard_observation;
#[path = "semantic/guard_values.rs"]
mod guard_values;
#[path = "semantic/held_fresh_owners.rs"]
mod held_fresh_owners;
#[path = "semantic/held_views.rs"]
mod held_views;
#[path = "semantic/integer_comparisons.rs"]
mod integer_comparisons;
#[path = "semantic/integer_operands.rs"]
mod integer_operands;
#[path = "semantic/intrinsic_roles.rs"]
mod intrinsic_roles;
#[path = "semantic/intrinsic_verbs.rs"]
mod intrinsic_verbs;
#[path = "semantic/judged_operands.rs"]
mod judged_operands;
#[path = "semantic/language_action_numbers.rs"]
mod language_action_numbers;
#[path = "semantic/leaving_operands.rs"]
mod leaving_operands;
#[path = "semantic/literal_contexts.rs"]
mod literal_contexts;
#[path = "semantic/literal_range.rs"]
mod literal_range;
#[path = "semantic/loans.rs"]
mod loans;
#[path = "semantic/local_arenas.rs"]
mod local_arenas;
#[path = "semantic/loop_breaks.rs"]
mod loop_breaks;
#[path = "semantic/loop_moves.rs"]
mod loop_moves;
#[path = "semantic/made_type_identities.rs"]
mod made_type_identities;
#[path = "semantic/message_names.rs"]
mod message_names;
#[path = "semantic/method_call_form.rs"]
mod method_call_form;
#[path = "semantic/misleading_messages.rs"]
mod misleading_messages;
#[path = "semantic/move_only_fields.rs"]
mod move_only_fields;
#[path = "semantic/move_out_of_view.rs"]
mod move_out_of_view;
#[path = "semantic/named_like_the_language.rs"]
mod named_like_the_language;
#[path = "semantic/numeric_parameters.rs"]
mod numeric_parameters;
#[path = "semantic/observed_part_changes.rs"]
mod observed_part_changes;
#[path = "semantic/observed_parts.rs"]
mod observed_parts;
#[path = "semantic/observing_slots.rs"]
mod observing_slots;
#[path = "semantic/offered_types.rs"]
mod offered_types;
#[path = "semantic/operand_conditionals.rs"]
mod operand_conditionals;
#[path = "semantic/operator_paths.rs"]
mod operator_paths;
#[path = "semantic/origins.rs"]
mod origins;
#[path = "semantic/owned_temporaries.rs"]
mod owned_temporaries;
#[path = "semantic/owner_handover.rs"]
mod owner_handover;
#[path = "semantic/pack_field_views.rs"]
mod pack_field_views;
#[path = "semantic/packs.rs"]
mod packs;
#[path = "semantic/partial_field_moves.rs"]
mod partial_field_moves;
#[path = "semantic/participant_roles.rs"]
mod participant_roles;
#[path = "semantic/pattern_literals.rs"]
mod pattern_literals;
#[path = "semantic/pattern_messages.rs"]
mod pattern_messages;
#[path = "semantic/pattern_ownership.rs"]
mod pattern_ownership;
#[path = "semantic/performed_instances.rs"]
mod performed_instances;
#[path = "semantic/performed_verb_types.rs"]
mod performed_verb_types;
#[path = "semantic/place_replacements.rs"]
mod place_replacements;
#[path = "semantic/raw_slice_views.rs"]
mod raw_slice_views;
#[path = "semantic/realtime_recursion.rs"]
mod realtime_recursion;
#[path = "semantic/reassignment.rs"]
mod reassignment;
#[path = "semantic/receiver_call_recursion.rs"]
mod receiver_call_recursion;
#[path = "semantic/receiver_calls.rs"]
mod receiver_calls;
#[path = "semantic/recorded_operands.rs"]
mod recorded_operands;
#[path = "semantic/recursive_types.rs"]
mod recursive_types;
#[path = "semantic/ref_branch_views.rs"]
mod ref_branch_views;
#[path = "semantic/release_contracts.rs"]
mod release_contracts;
#[path = "semantic/repr.rs"]
mod repr;
#[path = "semantic/resolved_call_budget.rs"]
mod resolved_call_budget;
#[path = "semantic/returned_integer_types.rs"]
mod returned_integer_types;
#[path = "semantic/returned_payload_types.rs"]
mod returned_payload_types;
#[path = "semantic/role_receivers.rs"]
mod role_receivers;
#[path = "semantic/roles.rs"]
mod roles;
#[path = "semantic/scalar_values.rs"]
mod scalar_values;
#[path = "semantic/scalar_view_arguments.rs"]
mod scalar_view_arguments;
#[path = "semantic/scalar_view_values.rs"]
mod scalar_view_values;
#[path = "semantic/stack_limit.rs"]
mod stack_limit;
#[path = "semantic/state.rs"]
mod state;
#[path = "semantic/stored_participants.rs"]
mod stored_participants;
#[path = "semantic/stored_slot_roles.rs"]
mod stored_slot_roles;
#[path = "semantic/stored_value_types.rs"]
mod stored_value_types;
#[path = "semantic/string_values.rs"]
mod string_values;
#[path = "semantic/structs.rs"]
mod structs;
#[path = "semantic/suite.rs"]
mod suite;
#[path = "semantic/temporaries.rs"]
mod temporaries;
#[path = "semantic/temporary_holder_views.rs"]
mod temporary_holder_views;
#[path = "semantic/try_arm_fields.rs"]
mod try_arm_fields;
#[path = "semantic/try_operands.rs"]
mod try_operands;
#[path = "semantic/try_positions.rs"]
mod try_positions;
#[path = "semantic/type_error_locations.rs"]
mod type_error_locations;
#[path = "semantic/unhandled_results.rs"]
mod unhandled_results;
#[path = "semantic/unheld_parts.rs"]
mod unheld_parts;
#[path = "semantic/unused_result_bindings.rs"]
mod unused_result_bindings;
#[path = "semantic/unwritten_hand_over.rs"]
mod unwritten_hand_over;
#[path = "semantic/value_field_moves.rs"]
mod value_field_moves;
#[path = "semantic/view_lifetimes.rs"]
mod view_lifetimes;
#[path = "semantic/view_origins.rs"]
mod view_origins;
#[path = "semantic/void_patterns.rs"]
mod void_patterns;
#[path = "semantic/void_places.rs"]
mod void_places;
#[path = "semantic/void_slots.rs"]
mod void_slots;
#[path = "semantic/void_values.rs"]
mod void_values;
#[path = "semantic/volatile_address_moves.rs"]
mod volatile_address_moves;
#[path = "semantic/whole_owners.rs"]
mod whole_owners;
