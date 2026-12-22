mod analyzer;
mod array_capacity;
mod borrowing;
mod boxed;
mod boxed_views;
mod calls;
mod cleanup;
mod conditional_origins;
mod conditional_reads;
mod conditional_tries;
mod console_form;
mod copy_types;
mod declared_parts;
mod distinct_places;
mod dotted_calls;
mod dynamic;
mod enums;
mod errors;
mod evaluation_steps;
mod expression_types;
mod facts;
mod fix_suggestions;
mod generated_locals;
mod generics;
mod history;
mod implied_releases;
mod intrinsic_arguments;
mod intrinsic_verbs;
mod intrinsics;
mod loans;
mod methods;
mod model;
mod name_suggestion;
mod nested_tries;
mod origins;
mod ownership;
mod packs;
mod parentheses;
mod patterns;
mod pending_loans;
mod print_validation;
mod program_facts;
mod repr;
mod returned_views;
mod roles;
mod scopes;
mod serialization;
mod stack_limit;
mod state;
mod structs;
mod target_filter;
mod try_positions;
mod types;
mod view_values;
mod volatile;
mod written_names;
mod zeroed_elements;

pub(crate) use analyzer::validate_bounded_recursion;
pub use analyzer::{Analysis, analyze, analyze_program};
pub(crate) use analyzer::{analyze_accepted, analyze_decided, analyze_resolved};
pub(crate) use analyzer::{
    validate_stack_limit_dynamic_dispatch, validate_stack_limit_native_claims,
    validate_stack_limit_recursion,
};
pub(crate) use calls::{parse_type_name_key, print_uses_label};
pub use cleanup::{
    BoxCall, CleanupAction, LoopExitKind, LoopUnwindPlan, PlaceReplacement, ReplacedPlace,
    ScopeCleanup, TemporaryRelease, UnwindPlan, VerbCleanup,
};
use distinct_places::assert_distinct_places;
pub(crate) use dotted_calls::{dotted_call_reached_analysis, report_dotted_calls};
pub use errors::{
    ArenaHolderError, ArrayCopyError, BoxedFormError, BranchConstruct, BranchReleaseFault,
    Conditional, ConsoleFormRewrite, ConstantError, DottedCallRewrite, DuplicatePerformance,
    EndlessInstances, EscapingFieldView, FreshViewOwner, GuardAction, GuardFault,
    HeldBranchMismatch, IntrinsicDeclarationError, LocalArenaEscape, OversizedValue,
    PackLayoutError, RealtimeError, ReturnFault, RoleMethodError, ScalarViewTypeError,
    SemanticError, SemanticErrorKind, UnhandledCarrier, UnhandledValue, UnusedBinding,
    ValueFieldMove, ZeroedElementsError, ZeroedPart,
};
pub use expression_types::{
    Agreement, BodyTypes, NodeYield, ProgramTypes, TypeFault, TypeFaultKind,
};
pub use facts::{
    BindingFact, DeclarationFact, FactsUnavailable, IndexedTypeFact, PackFact, PackFieldFact,
    SemanticFacts, SerializationFact, SerializationSectionFact, TargetCapability, TargetFacts,
    TargetPlatform, layout_endianness_label,
};
pub(crate) use fix_suggestions::{SuggestedFix, SuggestionApplicability, suggest_semantic_fixes};
pub(crate) use generated_locals::normalize_program as normalize_generated_locals;
pub(crate) use generics::substitution::TypeSubstitution;
pub use history::{
    HistoryDisagreement, OwnershipCause, OwnershipEvent, OwnershipEventKind, OwnershipHistory,
    PlaceState, state_at,
};
pub(crate) use methods::ReceiverDecisions;
pub use model::{
    ArgumentRoleFact, ArgumentRoleSource, Binding, BorrowRecord, ConditionalFact, DynamicRoleType,
    ExclusiveLoan, ExplicitDrop, FatPointerLayout, GenericInstance, ImpliedRelease, LiteralFact,
    PackFieldContract, PackLayoutContract, ReachablePerformance, ReceiverCallFact,
    ReceiverCallTarget, ReleasePlace, SemanticModel, SerializationContract, VerbBody,
    VerbReceiverCall,
};
pub(crate) use name_suggestion::closest_name;
pub use program_facts::UnitFacts;
pub(crate) use program_facts::check_program;
pub use stack_limit::validate_stack_limit_backend_target;
pub use state::{AccessState, OwnershipState, ResourceState};
pub use target_filter::{filter_program_for_target, filter_program_for_target_checked};
use try_positions::misplaced_try;
pub use types::{SemanticType, TypeRegistry};
pub use zeroed_elements::ZeroedParameters;
pub(crate) use zeroed_elements::reject_zeroed_instances;

#[cfg(test)]
mod tests;
