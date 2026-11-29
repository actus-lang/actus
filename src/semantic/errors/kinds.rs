use super::{ArenaHolderError, PackLayoutError, ScalarViewTypeError};
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SemanticErrorKind {
    DuplicateBinding {
        name: String,
    },
    ShadowedBinding {
        name: String,
    },
    UndeclaredIdentifier {
        name: String,
    },
    InvalidBorrowTarget {
        name: String,
    },
    UseAfterMove {
        name: String,
    },
    MovedInPreviousIteration {
        name: String,
    },
    UseAfterDrop {
        name: String,
    },
    DoubleDrop {
        name: String,
    },
    DropBorrow {
        name: String,
    },
    DropFrozen {
        name: String,
        borrow_ids: Vec<usize>,
    },
    InvalidDatArgument {
        name: String,
    },
    /// A struct, enum, pack, array or resource read by value through an `abs`
    /// view or an `ins` loan. A view is not an owner (ADR-0016), so the read
    /// would share the value silently (ADR-0124). `loan` is true for an
    /// `ins` root, `copyable` when the field type is a copy type and
    /// `copy(value: abs path)` is the fix.
    MoveOutOfView {
        path: String,
        loan: bool,
        copyable: bool,
    },
    /// An aggregate read by value out of this array element (`true`: copy type).
    MoveOutOfElement(String, bool),
    MisplacedTry(String), // a `?` that cannot return early from this place (bug #130)
    ZeroOnDropFieldMove {
        owner: String,
        field: String,
    },
    MoveFrozen {
        name: String,
        borrow_ids: Vec<usize>,
    },
    UnknownParameter {
        callee: String,
        name: String,
    },
    UnknownVerb {
        name: String,
    },
    DuplicateArgument {
        name: String,
    },
    MixedArgumentModes {
        callee: String,
    },
    WrongArgumentCount {
        callee: String,
    },
    InvalidArgumentRole {
        callee: String,
        parameter: String,
    },
    InvalidAbsReturnOrigin {
        reason: String,
    },
    ExclusiveLoanAlias {
        name: String,
    },
    InvalidIntrinsicArgument {
        callee: String,
        parameter: String,
    },
    AmbiguousPositionalCall {
        callee: String,
    },
    BorrowedReturn {
        name: String,
    },
    EscapingLoan {
        name: String,
    },
    MustUseIgnored {
        callee: String,
        reason: String,
    },
    UndeclaredEffect {
        callee: String,
        effect: crate::ast::Effect,
    },
    UndeclaredCapability {
        callee: String,
        capability: crate::ast::Capability,
    },
    UnsupportedCapability {
        capability: String,
        target: String,
    },
    NondeterministicCall {
        callee: String,
        effect: crate::ast::Effect,
    },
    DeterministicFloatingPoint,
    RealtimeEffect {
        callee: String,
        effect: crate::ast::Effect,
    },
    RealtimeUnboundedLoop,
    RealtimeFloatingPoint,
    RealtimeUnboundedRecursion,
    StackLimitRecursion,
    MissingStackLimitClaim {
        callee: String,
    },
    MissingImportedStackLimitClaim {
        callee: String,
    },
    UnsupportedStackLimitTarget {
        backend: String,
        target: String,
    },
    OpenStackLimitDispatch {
        method: String,
    },
    BoundedBudgetExceeded {
        dimension: String,
        limit: u64,
        required: String,
    },
    InvalidOwnerInitializer {
        name: String,
    },
    LoopControlOutsideLoop {
        keyword: String,
    },
    ReservedIntrinsicName {
        name: String,
    },
    ReservedDropName {
        cleanup_type: Option<String>,
    },
    UnknownType {
        name: String,
    },
    UnknownTypeParameter {
        name: String,
    },
    /// A type parameter no argument fixes; `call` names every parameter.
    UninferredTypeParameter {
        verb: String,
        parameter: String,
        call: String,
    },
    GenericArityMismatch {
        name: String,
        expected: usize,
        found: usize,
    },
    GenericConstraintMismatch {
        parameter: String,
        constraint: String,
        argument: String,
    },
    DuplicateRoleName {
        name: String,
    },
    UnknownRole {
        name: String,
    },
    DuplicateRoleMethod {
        role: String,
        method: String,
    },
    MissingRoleMethod {
        role: String,
        method: String,
    },
    RoleMethodMismatch {
        role: String,
        method: String,
    },
    RoleMethodEffectMismatch {
        role: String,
        method: String,
        expected: Vec<crate::ast::Effect>,
        found: Vec<crate::ast::Effect>,
    },
    RoleMethodCapabilityMismatch {
        role: String,
        method: String,
        expected: Vec<crate::ast::Capability>,
        found: Vec<crate::ast::Capability>,
    },
    RoleMethodRealtimeMismatch {
        role: String,
        method: String,
    },
    RoleMethodDeterministicMismatch {
        role: String,
        method: String,
    },
    RoleMethodMustUseMismatch {
        role: String,
        method: String,
        expected: Option<String>,
        found: Option<String>,
    },
    InvalidRoleReceiver {
        role: String,
        method: String,
    },
    DynamicRequiresAbs {
        parameter: String,
    },
    UnknownDynamicRole {
        name: String,
    },
    DynamicRoleMismatch {
        role: String,
        found: String,
    },
    DuplicateVerbName {
        name: String,
    },
    DuplicateConstantName {
        name: String,
    },
    ConstantCycle {
        name: String,
    },
    ConstantRuntimeDependency {
        name: String,
    },
    DuplicateStructName {
        name: String,
    },
    DuplicatePackName {
        name: String,
    },
    EmptyEnum {
        name: String,
    },
    DuplicateStructField {
        struct_name: String,
        field: String,
    },
    UnknownStructField {
        struct_name: String,
        field: String,
    },
    MissingStructField {
        struct_name: String,
        field: String,
    },
    StructFieldTypeMismatch {
        struct_name: String,
        field: String,
        expected: String,
        found: String,
    },
    InvalidStructFieldRole {
        struct_name: String,
        field: String,
        role: String,
    },
    ScalarViewField {
        struct_name: String,
        field: String,
        type_name: String,
    },
    InvalidReprC {
        declaration: String,
        reason: String,
        /// The volatile address type whose target is `declaration`.
        address_type: Option<String>,
    },
    InvalidCopyType {
        declaration: String,
        reason: String,
    },
    FrozenStructField {
        struct_name: String,
        field: String,
    },
    SelfAssignment {
        name: String,
    },
    TypeMismatch {
        callee: String,
        parameter: String,
        expected: String,
        found: String,
    },
    UnresolvedResultConstructor {
        constructor: String,
    },
    ReturnTypeMismatch {
        expected: String,
        found: String,
    },
    BindingTypeMismatch {
        binding: String,
        expected: String,
        found: String,
    },
    NumericLiteralOutOfRange {
        ty: String,
        literal: String,
    },
    /// `print(int:)` or `eprint(int:)` got an integer wider than the 64 bits the
    /// runtime can print.
    PrintIntegerTooWide {
        callee: String,
        type_name: String,
    },
    InvalidPrimitiveCast {
        source: String,
        target: String,
    },
    PrimitiveCastOutOfRange {
        target: String,
        literal: String,
    },
    ConstantRemainderByZero,
    /// A trapping arithmetic operation on integer literals overflows its type
    /// (ADR-0115).
    ConstantArithmeticOverflow {
        operator: String,
        ty: String,
    },
    ConstantShiftCountOutOfRange {
        count: String,
        width: u16,
    },
    /// The two operands of an arithmetic or bitwise operator have different
    /// integer types and neither is an unsuffixed literal (ADR-0119).
    MixedIntegerOperands {
        operator: String,
        left: String,
        right: String,
    },
    /// A call to a verb that returns nothing is used where a value is needed
    /// (E1141).
    VoidValue {
        callee: String,
    },
    InvalidArenaCapacity {
        capacity: String,
    },
    InvalidArrayCapacity {
        capacity: String,
    },
    InvalidRegionElementType {
        element: String,
    },
    InvalidIndexType {
        found: String,
    },
    IndexOutOfBounds {
        index: String,
        capacity: String,
    },
    NonIndexableTarget {
        found: String,
    },
    IndexedElementTypeMismatch {
        expected: String,
        found: String,
    },
    ArenaReferenceEscape {
        name: String,
    },
    CrossArenaReference {
        name: String,
    },
    ArenaReferenceLive {
        arena: String,
        reference: String,
    },
    ArenaReferenceReleased {
        arena: String,
        reference: String,
    },
    InvalidFieldAssignmentTarget {
        field: String,
    },
    FieldBorrowConflict {
        owner: String,
        field: String,
        borrow_ids: Vec<usize>,
    },
    UnknownMethod {
        method: String,
    },
    InvalidReceiver {
        method: String,
    },
    ReceiverTypeMismatch {
        method: String,
        expected: String,
        found: String,
    },
    UnknownEnumVariant {
        enum_name: String,
        variant: String,
    },
    EnumVariantArgumentCount {
        enum_name: String,
        variant: String,
        expected: usize,
        found: usize,
    },
    EnumVariantArgumentName {
        enum_name: String,
        variant: String,
        name: String,
    },
    /// A positional argument was given to a variant that declares named fields.
    EnumVariantArgumentUnnamed {
        enum_name: String,
        variant: String,
    },
    EnumVariantArgumentTypeMismatch {
        variant: String,
        parameter: String,
        expected: String,
        found: String,
    },
    RecursiveType {
        name: String,
    },
    NonExhaustiveMatch {
        subject: String,
        missing: Vec<String>,
    },
    UnreachablePattern {
        pattern: String,
    },
    DuplicatePattern {
        pattern: String,
    },
    PatternTypeMismatch {
        expected: String,
        found: String,
    },
    InvalidCaseRole {
        mode: String,
        subject: String,
    },
    InvalidGuardAccess {
        name: String,
    },
    GuardTypeMismatch {
        found: String,
    },
    BranchStateMismatch {
        name: String,
        construct: super::BranchConstruct,
        expected: String,
        found: String,
    },
    InvalidMutation {
        name: String,
    },
    AssignToConstant {
        name: String,
    },
    ConditionTypeMismatch {
        found: String,
    },
    MutateFrozen {
        name: String,
        borrow_ids: Vec<usize>,
    },
    MissingReturnValue,
    /// A pack declaration whose storage, field types or bit layout is invalid.
    PackLayout(PackLayoutError),
    /// An `abs` role written on a scalar type argument or enum payload.
    ScalarViewType(ScalarViewTypeError),
    ArenaHolder(ArenaHolderError),
    InvalidSerializationContract {
        contract: String,
        reason: String,
    },
}
