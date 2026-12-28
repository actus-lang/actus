use crate::diagnostics::DiagnosticCode;
use crate::lexer::{LexError, LexErrorKind};
use crate::parser::ParseErrorCode;
use crate::semantic::{
    ArenaHolderError, ArrayCopyError, BoxedFormError, ConstantError, IntrinsicDeclarationError,
    PartObserver, RealtimeError, ReservedName, ReturnFault, RoleMethodError, SemanticErrorKind,
};

use super::packing;

pub(crate) fn lex_code(error: &LexError) -> DiagnosticCode {
    match error.kind {
        LexErrorKind::UnexpectedCharacter(_) => DiagnosticCode::LEX_UNEXPECTED_CHARACTER,
        LexErrorKind::UnterminatedString => DiagnosticCode::LEX_UNTERMINATED_STRING,
        LexErrorKind::UnterminatedDocString => DiagnosticCode::LEX_UNTERMINATED_DOC_STRING,
        LexErrorKind::InvalidIntegerType(_) => DiagnosticCode::LEX_INVALID_INTEGER_TYPE,
        LexErrorKind::InvalidHexLiteral(_) => DiagnosticCode::LEX_INVALID_HEX_LITERAL,
        LexErrorKind::InvalidFloatType(_) => DiagnosticCode::LEX_INVALID_FLOAT_TYPE,
        LexErrorKind::InvalidStringEscape(_)
        | LexErrorKind::NulStringEscape(_)
        | LexErrorKind::NulStringCharacter => DiagnosticCode::LEX_INVALID_STRING_ESCAPE,
    }
}

pub(crate) fn parse_code(code: ParseErrorCode) -> DiagnosticCode {
    match code {
        ParseErrorCode::UnexpectedToken => DiagnosticCode::PARSE_UNEXPECTED_TOKEN,
        ParseErrorCode::UnexpectedEndOfInput => DiagnosticCode::PARSE_UNEXPECTED_END_OF_INPUT,
        ParseErrorCode::DuplicateName => DiagnosticCode::PARSE_DUPLICATE_NAME,
        ParseErrorCode::UnknownKeyword => DiagnosticCode::PARSE_UNKNOWN_KEYWORD,
        ParseErrorCode::UnknownMetadata => DiagnosticCode::PARSE_UNKNOWN_METADATA,
        ParseErrorCode::UnsupportedTargetPlatform => {
            DiagnosticCode::PARSE_UNSUPPORTED_TARGET_PLATFORM
        }
        ParseErrorCode::ConflictingTargetPlatforms => {
            DiagnosticCode::PARSE_CONFLICTING_TARGET_PLATFORMS
        }
        ParseErrorCode::MetadataTargetNotAllowed => {
            DiagnosticCode::PARSE_METADATA_TARGET_NOT_ALLOWED
        }
        ParseErrorCode::MetadataFileScopeNotAllowed => {
            DiagnosticCode::PARSE_METADATA_FILE_SCOPE_NOT_ALLOWED
        }
        ParseErrorCode::UnsupportedLimitlessScope => {
            DiagnosticCode::PARSE_UNSUPPORTED_LIMITLESS_SCOPE
        }
        ParseErrorCode::DuplicateMetadata => DiagnosticCode::PARSE_DUPLICATE_METADATA,
        ParseErrorCode::FaultRequiresTest => DiagnosticCode::PARSE_FAULT_REQUIRES_TEST,
        ParseErrorCode::TestMetadataRequiresVerb => {
            DiagnosticCode::PARSE_TEST_METADATA_REQUIRES_VERB
        }
        ParseErrorCode::MalformedVerbContract => DiagnosticCode::PARSE_MALFORMED_VERB_CONTRACT,
        ParseErrorCode::OpenImportRequiresBlock => DiagnosticCode::PARSE_OPEN_IMPORT_REQUIRES_BLOCK,
        ParseErrorCode::MustUseRequiresReturn => DiagnosticCode::PARSE_MUST_USE_REQUIRES_RETURN,
        ParseErrorCode::UnsupportedEffect => DiagnosticCode::PARSE_UNSUPPORTED_EFFECT,
        ParseErrorCode::InvalidBoundedLimit => DiagnosticCode::PARSE_INVALID_BOUNDED_LIMIT,
        ParseErrorCode::InvalidStackLimit => DiagnosticCode::PARSE_INVALID_STACK_LIMIT,
        ParseErrorCode::UnsupportedCapability => DiagnosticCode::PARSE_UNSUPPORTED_CAPABILITY,
        ParseErrorCode::UnknownIntrinsic => DiagnosticCode::PARSE_UNKNOWN_INTRINSIC,
        ParseErrorCode::IntrinsicVerbBody => DiagnosticCode::PARSE_INTRINSIC_VERB_BODY,
        ParseErrorCode::LanguageTypeParameter => DiagnosticCode::PARSE_LANGUAGE_TYPE_PARAMETER,
        ParseErrorCode::ReturnWithoutValue => DiagnosticCode::MISSING_RETURN_VALUE,
        ParseErrorCode::ReturnWithoutResult => DiagnosticCode::RETURN_WITHOUT_RESULT,
        ParseErrorCode::UnsupportedRepresentation => {
            DiagnosticCode::PARSE_UNSUPPORTED_REPRESENTATION
        }
    }
}

pub(crate) fn semantic_code(kind: &SemanticErrorKind) -> &'static str {
    packing::code(kind)
        .or_else(|| super::branch_release::code(kind))
        .or_else(|| super::released_contracts::code(kind))
        .or_else(|| role_semantic_code(kind))
        .or_else(|| type_semantic_code(kind))
        .or_else(|| ownership_semantic_code(kind))
        .or_else(|| declaration_semantic_code(kind))
        .or_else(|| expression_semantic_code(kind))
        .unwrap_or_else(|| unreachable!("extended semantic diagnostic code handled above"))
        .as_str()
}

fn declaration_semantic_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::DuplicateVerbName { .. } => DiagnosticCode::DUPLICATE_VERB_NAME,
        SemanticErrorKind::DuplicateStructName { .. } | SemanticErrorKind::TypesOfOneName(..) => {
            DiagnosticCode::DUPLICATE_STRUCT_NAME
        }
        SemanticErrorKind::DuplicatePackName { .. } => DiagnosticCode::DUPLICATE_PACK_NAME,
        SemanticErrorKind::InvalidSerializationContract { .. } => {
            DiagnosticCode::INVALID_SERIALIZATION_CONTRACT
        }
        SemanticErrorKind::EmptyEnum { .. } => DiagnosticCode::EMPTY_ENUM,
        SemanticErrorKind::DuplicateConstantName { .. } => DiagnosticCode::DUPLICATE_CONSTANT_NAME,
        SemanticErrorKind::Constant(ConstantError::Cycle { .. }) => DiagnosticCode::CONSTANT_CYCLE,
        SemanticErrorKind::DuplicateStructField { .. } => DiagnosticCode::DUPLICATE_STRUCT_FIELD,
        SemanticErrorKind::UnknownStructField { .. } => DiagnosticCode::UNKNOWN_STRUCT_FIELD,
        SemanticErrorKind::MissingStructField { .. } => DiagnosticCode::MISSING_STRUCT_FIELD,
        SemanticErrorKind::StructFieldTypeMismatch { .. } => {
            DiagnosticCode::STRUCT_FIELD_TYPE_MISMATCH
        }
        SemanticErrorKind::InvalidStructFieldRole { .. } => {
            DiagnosticCode::INVALID_STRUCT_FIELD_ROLE
        }
        SemanticErrorKind::InvalidBindingRole { .. } => DiagnosticCode::INVALID_BINDING_ROLE,
        SemanticErrorKind::DottedCallForm { .. } => DiagnosticCode::METHOD_CALL_FORM,
        SemanticErrorKind::AmbiguousReceiverCall { .. } => DiagnosticCode::AMBIGUOUS_RECEIVER_CALL,
        SemanticErrorKind::FrozenStructField { .. } | SemanticErrorKind::ObservedElement(_) => {
            DiagnosticCode::FROZEN_STRUCT_FIELD
        }
        SemanticErrorKind::SelfAssignment { .. } => DiagnosticCode::SELF_ASSIGNMENT,
        SemanticErrorKind::InvalidReprC { .. } => DiagnosticCode::INVALID_REPR_C,
        SemanticErrorKind::InvalidCopyType { .. } => DiagnosticCode::INVALID_COPY_TYPE,
        SemanticErrorKind::ScalarViewField { .. } | SemanticErrorKind::ScalarViewType(_) => {
            DiagnosticCode::SCALAR_VIEW_FIELD
        }
        _ => return None,
    })
}

fn expression_semantic_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    expression_value_code(kind).or_else(|| expression_pattern_code(kind))
}

fn expression_value_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::TypeMismatch { .. } => DiagnosticCode::TYPE_MISMATCH,
        SemanticErrorKind::UnknownVerb { .. } => DiagnosticCode::UNKNOWN_VERB,
        SemanticErrorKind::UnresolvedResultConstructor { .. } => {
            DiagnosticCode::UNRESOLVED_RESULT_CONSTRUCTOR
        }
        SemanticErrorKind::NumericLiteralOutOfRange { .. } => {
            DiagnosticCode::NUMERIC_LITERAL_OUT_OF_RANGE
        }
        SemanticErrorKind::InvalidPrimitiveCast { .. } => DiagnosticCode::INVALID_PRIMITIVE_CAST,
        SemanticErrorKind::PrintIntegerTooWide { .. } => DiagnosticCode::PRINT_INTEGER_TOO_WIDE,
        SemanticErrorKind::PrimitiveCastOutOfRange { .. } => {
            DiagnosticCode::PRIMITIVE_CAST_OUT_OF_RANGE
        }
        SemanticErrorKind::Constant(ConstantError::RemainderByZero) => {
            DiagnosticCode::CONSTANT_REMAINDER_BY_ZERO
        }
        SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow { .. }) => {
            DiagnosticCode::CONSTANT_ARITHMETIC_OVERFLOW
        }
        SemanticErrorKind::Constant(ConstantError::ShiftCountOutOfRange { .. }) => {
            DiagnosticCode::CONSTANT_SHIFT_COUNT_OUT_OF_RANGE
        }
        SemanticErrorKind::MixedIntegerOperands { .. } => {
            DiagnosticCode::OPERANDS_OF_DIFFERENT_INTEGER_TYPES
        }
        SemanticErrorKind::VoidValue { .. } => DiagnosticCode::VOID_VALUE,
        SemanticErrorKind::AssignToConstant { .. } => DiagnosticCode::ASSIGN_TO_CONSTANT,
        SemanticErrorKind::Constant(ConstantError::RuntimeDependency { .. }) => {
            DiagnosticCode::CONSTANT_RUNTIME_DEPENDENCY
        }
        SemanticErrorKind::InvalidArenaCapacity { .. } => DiagnosticCode::INVALID_ARENA_CAPACITY,
        SemanticErrorKind::ArenaReferenceEscape { .. }
        | SemanticErrorKind::ArenaHolder(
            ArenaHolderError::LocalArena(_) | ArenaHolderError::TurnArena(_),
        ) => DiagnosticCode::ARENA_REFERENCE_ESCAPE,
        SemanticErrorKind::CrossArenaReference { .. } => DiagnosticCode::CROSS_ARENA_REFERENCE,
        SemanticErrorKind::ArenaReferenceLive { .. }
        | SemanticErrorKind::ArenaReferenceReleased { .. }
        | SemanticErrorKind::ArenaHolder(
            ArenaHolderError::LentArena { .. } | ArenaHolderError::GenericLoan { .. },
        ) => DiagnosticCode::ARENA_REFERENCE_LIVE,
        SemanticErrorKind::ArenaHolder(ArenaHolderError::FieldRole { .. }) => {
            DiagnosticCode::ARENA_FIELD_ROLE
        }
        SemanticErrorKind::ArenaHolder(ArenaHolderError::SelfReference { .. }) => {
            DiagnosticCode::ARENA_HOLDER_SELF_REFERENCE
        }
        SemanticErrorKind::ReturnTypeMismatch { .. } => DiagnosticCode::RETURN_TYPE_MISMATCH,
        SemanticErrorKind::BindingTypeMismatch { .. } => DiagnosticCode::BINDING_TYPE_MISMATCH,
        SemanticErrorKind::Return(fault) => return_fault_code(*fault),
        SemanticErrorKind::InvalidFieldAssignmentTarget { .. } => {
            DiagnosticCode::INVALID_FIELD_ASSIGNMENT_TARGET
        }
        SemanticErrorKind::FieldBorrowConflict { .. } => DiagnosticCode::FIELD_BORROW_CONFLICT,
        _ => return None,
    })
}

fn expression_pattern_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::InvalidReceiver { .. } => DiagnosticCode::INVALID_RECEIVER,
        SemanticErrorKind::ReceiverTypeMismatch { .. } => DiagnosticCode::TYPE_MISMATCH,
        SemanticErrorKind::UnknownEnumVariant { .. } => DiagnosticCode::UNKNOWN_ENUM_VARIANT,
        SemanticErrorKind::VoidPlace(_) => DiagnosticCode::VOID_VALUE,
        SemanticErrorKind::EnumVariantArgumentCount { .. }
        | SemanticErrorKind::EnumVariantWithoutParentheses(..) => {
            DiagnosticCode::ENUM_VARIANT_ARGUMENT_COUNT
        }
        SemanticErrorKind::EnumVariantArgumentName { .. }
        | SemanticErrorKind::EnumVariantArgumentUnnamed { .. } => {
            DiagnosticCode::ENUM_VARIANT_ARGUMENT_NAME
        }
        SemanticErrorKind::EnumVariantArgumentTypeMismatch { .. } => {
            DiagnosticCode::ENUM_VARIANT_ARGUMENT_TYPE_MISMATCH
        }
        SemanticErrorKind::RecursiveType { .. } => DiagnosticCode::RECURSIVE_TYPE,
        SemanticErrorKind::NonExhaustiveMatch { .. } => DiagnosticCode::NON_EXHAUSTIVE_MATCH,
        SemanticErrorKind::UnreachablePattern { .. } => DiagnosticCode::UNREACHABLE_PATTERN,
        SemanticErrorKind::DuplicatePattern { .. } => DiagnosticCode::DUPLICATE_PATTERN,
        SemanticErrorKind::PatternTypeMismatch { .. } => DiagnosticCode::PATTERN_TYPE_MISMATCH,
        _ => return None,
    })
}

fn ownership_semantic_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    ownership_binding_code(kind).or_else(|| ownership_call_code(kind))
}

fn ownership_binding_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::DuplicateBinding { .. } => DiagnosticCode::DUPLICATE_BINDING,
        SemanticErrorKind::ShadowedBinding { .. }
        | SemanticErrorKind::Constant(ConstantError::NameTaken { .. }) => {
            DiagnosticCode::SHADOWED_BINDING
        }
        SemanticErrorKind::UndeclaredIdentifier { .. } => DiagnosticCode::UNDECLARED_IDENTIFIER,
        SemanticErrorKind::InvalidBorrowTarget { .. } => DiagnosticCode::INVALID_BORROW_TARGET,
        SemanticErrorKind::FreshOwnerInViewField(_) => DiagnosticCode::FRESH_OWNER_IN_VIEW_FIELD,
        SemanticErrorKind::UseAfterMove { .. }
        | SemanticErrorKind::MovedInPreviousIteration { .. } => DiagnosticCode::USE_AFTER_MOVE,
        SemanticErrorKind::ArrayCopy(error) => match **error {
            ArrayCopyError::UseAfterMove { .. } => DiagnosticCode::USE_AFTER_MOVE,
            ArrayCopyError::Elements { .. } => DiagnosticCode::INVALID_INTRINSIC_ARGUMENT,
        },
        SemanticErrorKind::UseAfterDrop { .. } => DiagnosticCode::USE_AFTER_DROP,
        SemanticErrorKind::DoubleDrop { .. } => DiagnosticCode::DOUBLE_DROP,
        SemanticErrorKind::DropBorrow { .. } => DiagnosticCode::DROP_BORROW,
        SemanticErrorKind::DropFrozen { .. } => DiagnosticCode::DROP_FROZEN,
        SemanticErrorKind::InvalidDatArgument { .. } => DiagnosticCode::INVALID_DAT_ARGUMENT,
        SemanticErrorKind::MoveOutOfView { loan: true, .. } => DiagnosticCode::ESCAPING_LOAN,
        SemanticErrorKind::MoveOutOfView { loan: false, .. } => {
            DiagnosticCode::INVALID_DAT_ARGUMENT
        }
        SemanticErrorKind::MoveOutOfElement(..) => DiagnosticCode::INVALID_DAT_ARGUMENT,
        SemanticErrorKind::MoveOutOfValueField(..) => DiagnosticCode::INVALID_DAT_ARGUMENT,
        SemanticErrorKind::EndedWithoutPart(_) => DiagnosticCode::OWNER_ENDED_WITHOUT_PART,
        SemanticErrorKind::PartOfUnheldValue(observed) => match observed.observer {
            PartObserver::Binding(_) => DiagnosticCode::INVALID_DAT_ARGUMENT,
            PartObserver::Slot(_) => DiagnosticCode::FRESH_OWNER_IN_VIEW_FIELD,
        },
        SemanticErrorKind::MisplacedTry(_) => DiagnosticCode::INVALID_ARGUMENT_ROLE,
        SemanticErrorKind::ZeroOnDropFieldMove { .. } => DiagnosticCode::ZERO_ON_DROP_FIELD_MOVE,
        SemanticErrorKind::MoveFrozen { .. }
        | SemanticErrorKind::MutateFrozen { .. }
        | SemanticErrorKind::ViewOfReplaced(..) => DiagnosticCode::MOVE_OR_MUTATE_FROZEN,
        SemanticErrorKind::UnknownParameter { .. } => DiagnosticCode::UNKNOWN_PARAMETER,
        SemanticErrorKind::DuplicateArgument { .. } => DiagnosticCode::DUPLICATE_ARGUMENT,
        SemanticErrorKind::MixedArgumentModes { .. } => DiagnosticCode::MIXED_ARGUMENT_MODES,
        SemanticErrorKind::WrongArgumentCount { .. } => DiagnosticCode::WRONG_ARGUMENT_COUNT,
        SemanticErrorKind::InvalidArgumentRole { .. } => DiagnosticCode::INVALID_ARGUMENT_ROLE,
        _ => return None,
    })
}

/// Maps a realtime error to its stable diagnostic code.
fn realtime_code(error: &RealtimeError) -> DiagnosticCode {
    match error {
        RealtimeError::Effect { .. } => DiagnosticCode::REALTIME_EFFECT,
        RealtimeError::UnboundedLoop => DiagnosticCode::REALTIME_UNBOUNDED_LOOP,
        RealtimeError::FloatingPoint => DiagnosticCode::REALTIME_FLOATING_POINT,
        RealtimeError::UnboundedRecursion => DiagnosticCode::REALTIME_UNBOUNDED_RECURSION,
    }
}

fn reserved_name_code(name: &ReservedName) -> DiagnosticCode {
    match name {
        ReservedName::Constructor(_) | ReservedName::Drop { .. } => {
            DiagnosticCode::RESERVED_INTRINSIC_NAME
        }
        ReservedName::Role(_) => DiagnosticCode::DUPLICATE_ROLE_NAME,
    }
}

fn ownership_call_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::InvalidAbsReturnOrigin { .. } => {
            DiagnosticCode::INVALID_ABS_RETURN_ORIGIN
        }
        SemanticErrorKind::InvalidIntrinsicArgument { .. }
        | SemanticErrorKind::UnlabelledConsoleValue { .. } => {
            DiagnosticCode::INVALID_INTRINSIC_ARGUMENT
        }
        SemanticErrorKind::AmbiguousPositionalCall { .. } => {
            DiagnosticCode::AMBIGUOUS_POSITIONAL_CALL
        }
        SemanticErrorKind::BorrowedReturn { .. } | SemanticErrorKind::EscapingFieldView(_) => {
            DiagnosticCode::BORROWED_RETURN
        }
        SemanticErrorKind::InvalidOwnerInitializer { .. } => {
            DiagnosticCode::INVALID_OWNER_INITIALIZER
        }
        SemanticErrorKind::LoopControlOutsideLoop { .. } => {
            DiagnosticCode::LOOP_CONTROL_OUTSIDE_LOOP
        }
        SemanticErrorKind::ReservedIntrinsicName { .. } => DiagnosticCode::RESERVED_INTRINSIC_NAME,
        SemanticErrorKind::ReservedName(name) => reserved_name_code(name),
        SemanticErrorKind::ExclusiveLoanAlias { .. }
        | SemanticErrorKind::ObservedAndHandedOver(..) => DiagnosticCode::EXCLUSIVE_LOAN_ALIAS,
        SemanticErrorKind::EscapingLoan { .. } => DiagnosticCode::ESCAPING_LOAN,
        SemanticErrorKind::ReenteredDropContract(..) => DiagnosticCode::REENTERED_DROP_CONTRACT,
        SemanticErrorKind::MustUseIgnored { .. } | SemanticErrorKind::UnhandledValueIgnored(_) => {
            DiagnosticCode::MUST_USE_IGNORED
        }
        SemanticErrorKind::UndeclaredEffect { .. } => DiagnosticCode::UNDECLARED_EFFECT,
        SemanticErrorKind::UndeclaredCapability { .. } => DiagnosticCode::UNDECLARED_CAPABILITY,
        SemanticErrorKind::UnsupportedCapability { .. } => DiagnosticCode::UNSUPPORTED_CAPABILITY,
        SemanticErrorKind::NondeterministicCall { .. } => DiagnosticCode::NONDETERMINISTIC_CALL,
        SemanticErrorKind::DeterministicFloatingPoint => {
            DiagnosticCode::DETERMINISTIC_FLOATING_POINT
        }
        SemanticErrorKind::Realtime(error) => realtime_code(error),
        SemanticErrorKind::StackLimitRecursion => DiagnosticCode::STACK_LIMIT_RECURSION,
        SemanticErrorKind::MissingStackLimitClaim { .. } => {
            DiagnosticCode::MISSING_STACK_LIMIT_CLAIM
        }
        SemanticErrorKind::MissingImportedStackLimitClaim { .. } => {
            DiagnosticCode::MISSING_IMPORTED_STACK_LIMIT_CLAIM
        }
        SemanticErrorKind::UnsupportedStackLimitTarget { .. } => {
            DiagnosticCode::UNSUPPORTED_STACK_LIMIT_TARGET
        }
        SemanticErrorKind::OpenStackLimitDispatch { .. } => {
            DiagnosticCode::OPEN_STACK_LIMIT_DISPATCH
        }
        SemanticErrorKind::BoundedBudgetExceeded { .. } => DiagnosticCode::BOUNDED_BUDGET_EXCEEDED,
        SemanticErrorKind::RoleMethod(RoleMethodError::MustUseMismatch { .. }) => {
            DiagnosticCode::ROLE_METHOD_MUST_USE_MISMATCH
        }
        _ => return None,
    })
}

fn type_semantic_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::UnknownType { .. } => DiagnosticCode::UNKNOWN_TYPE,
        SemanticErrorKind::UnknownTypeParameter { .. }
        | SemanticErrorKind::UninferredTypeParameter { .. } => {
            DiagnosticCode::UNKNOWN_TYPE_PARAMETER
        }
        SemanticErrorKind::GenericArityMismatch { .. } => DiagnosticCode::GENERIC_ARITY_MISMATCH,
        SemanticErrorKind::GenericConstraintMismatch { .. } => {
            DiagnosticCode::GENERIC_CONSTRAINT_MISMATCH
        }
        SemanticErrorKind::InvalidMutation { .. } => DiagnosticCode::INVALID_MUTATION,
        SemanticErrorKind::InvalidArrayCapacity { .. } | SemanticErrorKind::HandedCapacity(_) => {
            DiagnosticCode::INVALID_ARRAY_CAPACITY
        }
        SemanticErrorKind::InvalidRegionElementType { .. } => {
            DiagnosticCode::INVALID_REGION_ELEMENT_TYPE
        }
        SemanticErrorKind::InvalidIndexType { .. } => DiagnosticCode::INVALID_INDEX_TYPE,
        SemanticErrorKind::IndexOutOfBounds { .. } => DiagnosticCode::INDEX_OUT_OF_BOUNDS,
        SemanticErrorKind::NonIndexableTarget { .. } => DiagnosticCode::NON_INDEXABLE_TARGET,
        SemanticErrorKind::IndexedElementTypeMismatch { .. } => {
            DiagnosticCode::INDEXED_ELEMENT_TYPE_MISMATCH
        }
        SemanticErrorKind::UnresolvedResultConstructor { .. } => {
            DiagnosticCode::UNRESOLVED_RESULT_CONSTRUCTOR
        }
        SemanticErrorKind::InvalidCaseRole { .. } => DiagnosticCode::INVALID_CASE_ROLE,
        SemanticErrorKind::InvalidGuardAccess { .. }
        | SemanticErrorKind::Guard(_)
        | SemanticErrorKind::GuardNeverAnswers(_) => DiagnosticCode::INVALID_GUARD_ACCESS,
        SemanticErrorKind::GuardTypeMismatch { .. }
        | SemanticErrorKind::ConditionTypeMismatch { .. } => {
            DiagnosticCode::GUARD_OR_CONDITION_TYPE_MISMATCH
        }
        SemanticErrorKind::BranchStateMismatch { .. }
        | SemanticErrorKind::HeldBranchMismatch(_) => DiagnosticCode::BRANCH_STATE_MISMATCH,
        SemanticErrorKind::DynamicRequiresAbs { .. } => DiagnosticCode::DYNAMIC_REQUIRES_ABS,
        SemanticErrorKind::UnknownDynamicRole { .. } => DiagnosticCode::UNKNOWN_DYNAMIC_ROLE,
        SemanticErrorKind::DynamicRoleMismatch { .. } => DiagnosticCode::DYNAMIC_ROLE_MISMATCH,
        _ => return None,
    })
}

fn role_semantic_code(kind: &SemanticErrorKind) -> Option<DiagnosticCode> {
    Some(match kind {
        SemanticErrorKind::DuplicateRoleName { .. } => DiagnosticCode::DUPLICATE_ROLE_NAME,
        SemanticErrorKind::UnknownRole { .. } => DiagnosticCode::UNKNOWN_ROLE,
        SemanticErrorKind::DuplicatePerformance(_) => DiagnosticCode::DUPLICATE_PERFORMANCE,
        SemanticErrorKind::DuplicateRoleMethod { .. } => DiagnosticCode::DUPLICATE_ROLE_METHOD,
        SemanticErrorKind::MissingRoleMethod { .. } => DiagnosticCode::MISSING_ROLE_METHOD,
        SemanticErrorKind::RoleMethod(
            RoleMethodError::Mismatch { .. } | RoleMethodError::PerformedReceiver { .. },
        ) => DiagnosticCode::ROLE_METHOD_MISMATCH,
        SemanticErrorKind::RoleMethod(RoleMethodError::EffectMismatch { .. }) => {
            DiagnosticCode::ROLE_METHOD_EFFECT_MISMATCH
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::CapabilityMismatch { .. }) => {
            DiagnosticCode::ROLE_METHOD_CAPABILITY_MISMATCH
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::RealtimeMismatch { .. }) => {
            DiagnosticCode::ROLE_METHOD_REALTIME_MISMATCH
        }
        SemanticErrorKind::RoleMethod(RoleMethodError::DeterministicMismatch { .. }) => {
            DiagnosticCode::ROLE_METHOD_DETERMINISTIC_MISMATCH
        }
        SemanticErrorKind::InvalidRoleReceiver { .. } => DiagnosticCode::INVALID_ROLE_RECEIVER,
        SemanticErrorKind::RoleMethod(RoleMethodError::ConcreteReceiver { .. }) => {
            DiagnosticCode::CONCRETE_ROLE_RECEIVER
        }
        SemanticErrorKind::Boxed(BoxedFormError::ArgumentNotInPlace { .. }) => {
            DiagnosticCode::BOX_ARGUMENT_NOT_BUILT_IN_PLACE
        }
        SemanticErrorKind::Boxed(BoxedFormError::ViewContents { .. }) => {
            DiagnosticCode::BOXED_VIEW_CONTENTS
        }
        SemanticErrorKind::Boxed(BoxedFormError::DropContract { .. })
        | SemanticErrorKind::RoleMethod(RoleMethodError::LanguageDropContract { .. }) => {
            DiagnosticCode::LANGUAGE_DROP_CONTRACT
        }
        SemanticErrorKind::OversizedValue(_) => DiagnosticCode::OVERSIZED_VALUE,
        SemanticErrorKind::EndlessInstances(_) => DiagnosticCode::ENDLESS_INSTANCES,
        SemanticErrorKind::Intrinsic(error) => intrinsic_declaration_code(error),
        SemanticErrorKind::ZeroedElements(_) => DiagnosticCode::ZEROED_ELEMENTS,
        SemanticErrorKind::Boxed(BoxedFormError::HoldsItself { .. }) => {
            DiagnosticCode::RECURSIVE_TYPE
        }
        _ => return None,
    })
}

fn intrinsic_declaration_code(error: &IntrinsicDeclarationError) -> DiagnosticCode {
    match error {
        IntrinsicDeclarationError::OutsideStandardLibrary { .. } => {
            DiagnosticCode::INTRINSIC_OUTSIDE_STD
        }
        IntrinsicDeclarationError::SignatureMismatch { .. } => {
            DiagnosticCode::INTRINSIC_SIGNATURE_MISMATCH
        }
    }
}

/// REQ-OWN-0097, REQ-OWN-0107: the code of a verb that ends or returns against its signature.
fn return_fault_code(fault: ReturnFault) -> DiagnosticCode {
    match fault {
        ReturnFault::MissingValue => DiagnosticCode::MISSING_RETURN_VALUE,
        ReturnFault::InVerbWithoutResult => DiagnosticCode::RETURN_WITHOUT_RESULT,
        ReturnFault::ErrorBeforeTry => DiagnosticCode::UNRESOLVED_RESULT_CONSTRUCTOR,
    }
}
