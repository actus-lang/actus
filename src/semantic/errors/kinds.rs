use super::{
    ArenaHolderError, ConsoleFormRewrite, ConstantError, DottedCallRewrite, DuplicatePerformance,
    PackLayoutError, RealtimeError, RoleMethodError, ScalarViewTypeError, UnhandledValue,
};
use crate::ast::Role;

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
    ArrayCopy(Box<super::ArrayCopyError>), // An array that is used as if it were copied.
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
    /// A struct, enum, pack, array or resource read by value through an `abs` view or an `ins` loan,
    /// which is no owner (ADR-0016): the read would share the value silently (ADR-0124). `loan` is
    /// true for an `ins` view, `copyable` when `copy(value: abs path)` is the fix.
    MoveOutOfView {
        path: String,
        loan: bool,
        copyable: bool,
    },
    MoveOutOfElement(String, bool), // an aggregate read out of an element (`true`: copy type)
    MoveOutOfValueField(super::ValueFieldMove), // REQ-OWN-0084 (`E1010`)
    MisplacedTry(String),           // a `?` that cannot return early from this place (bug #130)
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
        parameters: Vec<String>, // The names of the parameters of the callee.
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
        declared: Option<Role>, // The role that the callee declares.
    },
    InvalidAbsReturnOrigin {
        reason: String,
    },
    ExclusiveLoanAlias {
        name: String,
    },
    ObservedAndHandedOver(String, String), // REQ-VIEW-0097: the participant, the handing-over role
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
    EscapingFieldView(Box<super::EscapingFieldView>), // REQ-DIAG-0001: a view in a field escapes
    EscapingLoan {
        name: String,
    },
    /// REQ-CLEAN-0052 (`E1157`): the type whose drop contract starts itself again, and where.
    ReenteredDropContract(String, String),
    FreshOwnerInViewField(super::FreshViewOwner), // REQ-VIEW-0098 (`E1160`)
    MustUseIgnored {
        callee: String,
        reason: String,
    },
    UnhandledValueIgnored(UnhandledValue), // A `Result` or `Option` discarded (REQ-TYPE-0018).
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
    StackLimitRecursion,
    /// A diagnostic of a call-graph check (E1130, E1858, E1861, E1862) reached
    /// through a call `name(self: ROLE x, ...)` whose name is both a verb that
    /// takes `self` and a role method (BUG-0162). It keeps the code of `cause`.
    CollidingReceiverCall {
        cause: Box<SemanticErrorKind>,
        verb: String,
        role_methods: Vec<String>,
    },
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
    ReservedName(super::ReservedName),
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
    DuplicatePerformance(Box<DuplicatePerformance>),
    DuplicateRoleMethod {
        role: String,
        method: String,
    },
    MissingRoleMethod {
        role: String,
        method: String,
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
    DuplicateStructName {
        name: String,
    },
    TypesOfOneName(String, [&'static str; 2]), // REQ-TYPE-0080: what the two are, in their order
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
    /// A call whose receiver more than one verb or role method takes (REQ-TYPE-0012).
    AmbiguousReceiverCall {
        callee: String,
        candidates: Vec<String>,
    },
    /// A call written `receiver.verb(...)`, which does not call a verb (REQ-OWN-0079,
    /// REQ-DIAG-0013). `rewrite` is the one form of a call that resolves; the fix uses it.
    DottedCallForm {
        method: String,
        rewrite: Option<DottedCallRewrite>,
    },
    /// A console call written without the label that names the kind of its value:
    /// `print(x)`, `eprint(x)`, `println(x)` or `eprintln(x)` (REQ-STD-0017). `rewrite` is the labelled call.
    UnlabelledConsoleValue {
        callee: String,
        rewrite: ConsoleFormRewrite,
    },
    /// A local binding declared with a role that is not a local role (REQ-VIEW-0090).
    InvalidBindingRole {
        name: String,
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
    /// REQ-VIEW-0122: a change through an element that observes its value, of this written array.
    ObservedElement(String),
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
    /// `print(int:)` or `eprint(int:)` got an integer wider than the 64 bits the runtime can print.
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
    /// The operands of an arithmetic or bitwise operator are of two integer types (ADR-0119).
    MixedIntegerOperands {
        operator: String,
        left: String,
        right: String,
    },
    /// A call to a verb that returns nothing is used where a value is needed (E1141).
    VoidValue {
        callee: String,
    },
    /// Something written for, or read from, a place of the type `Void` (E1141).
    VoidPlace(super::VoidPlaceFault),
    InvalidArenaCapacity {
        capacity: String,
    },
    InvalidArrayCapacity {
        capacity: String,
    },
    HandedCapacity(Box<super::HandedCapacity>), // A const parameter that is no capacity (`E1083`).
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
    EnumVariantWithoutParentheses(String, String), // REQ-TYPE-0071: the enum type, the variant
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
    OversizedValue(Box<super::OversizedValue>), // A value with too many bytes (`E1170`).
    EndlessInstances(Box<super::EndlessInstances>), // REQ-TYPE-0037 (`E1171`)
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
    /// REQ-OWN-0011 (`E1062`): a guard that does more than observe a participant held outside it.
    Guard(super::GuardFault),
    GuardNeverAnswers(super::SilentGuard),
    GuardTypeMismatch {
        found: String,
    },
    BranchStateMismatch {
        name: String,
        construct: super::BranchConstruct,
        expected: String,
        found: String,
    },
    HeldBranchMismatch(super::HeldBranchMismatch), // An `abs` binding that owns on one path only.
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
    ViewOfReplaced(String), // A place assigned a value that may observe its old one (`E1011`).
    Return(super::ReturnFault), // A verb that ends or returns against its signature.
    BranchRelease(super::BranchReleaseFault), // An owner that a conditional ends on some paths only.
    PackLayout(PackLayoutError), // A pack whose storage, fields or bit layout is invalid.
    Boxed(super::BoxedFormError), // A form of `Boxed[T]` or `box` (`E1164`, `E1165`, `E1169`).
    ZeroedElements(super::ZeroedElementsError), // An array that has no zeroed elements (`E1166`).
    Intrinsic(super::IntrinsicDeclarationError), // A `meta intrinsic` (`E1167`, `E1168`).
    ScalarViewType(ScalarViewTypeError), // An `abs` role on a scalar type argument or payload.
    ArenaHolder(ArenaHolderError),
    Realtime(RealtimeError), // A verb that violates a `realtime` guarantee.
    RoleMethod(RoleMethodError), // A role method whose contract differs from its declaration.
    Constant(ConstantError), // A rejected constant declaration or constant expression.
    InvalidSerializationContract {
        contract: String,
        reason: String,
    },
}
