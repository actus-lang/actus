use crate::ast::{BindingOrigin, Role, TypeIdentity, TypeName};
use crate::lexer::SourceSpan;

use super::history::OwnershipHistory;
use super::state::{AccessState, OwnershipState};

/// A binding of a verb. Its type is the one of [`SemanticModel::binding_type_names`].
/// REQ-CG-0050
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    pub origin: BindingOrigin,
    pub name: String,
    pub role: Role,
    pub span: SourceSpan,
    pub ownership: OwnershipState,
    pub access: AccessState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BorrowRecord {
    pub id: usize,
    pub owner: String,
    pub field: Option<String>,
    pub scope_depth: usize,
    pub origin_span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExclusiveLoan {
    pub id: usize,
    pub owner: String,
    pub callee: String,
    pub parameter: String,
    pub origin_span: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgumentRoleSource {
    Explicit,
    Inferred,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArgumentRoleFact {
    pub callee: String,
    pub parameter: String,
    pub role: Role,
    pub source: ArgumentRoleSource,
    pub call_span: SourceSpan,
    pub argument_span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiteralFact {
    pub span: SourceSpan,
    pub kind: &'static str,
    pub value: String,
    pub suffix: Option<String>,
    pub type_name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConditionalFact {
    pub span: SourceSpan,
    pub condition_span: SourceSpan,
    pub condition_type: String,
    pub then_type: Option<String>,
    pub else_type: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericInstance {
    pub name: String,
    pub arguments: Vec<TypeName>,
    pub identity: TypeIdentity,
    pub canonical_key: String,
    pub caller: Option<String>,
    pub call_span: SourceSpan,
    /// The generic verb this instance specializes (ADR-0108), when known.
    pub verb: Option<crate::ast::DeclarationId>,
    /// The generic verb whose body calls this instance, when known.
    pub caller_verb: Option<crate::ast::DeclarationId>,
}

/// The body of a verb or of a performed method. The instances of a generic verb have the spans of
/// the one body that the source writes, and each has a name of its own, so a fact about a place
/// in a body names the body too (REQ-TYPE-0041).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VerbBody {
    pub name: String,
    pub span: SourceSpan,
}

/// A `drop(name);` that the short form of a conditional means (ADR-0153, REQ-OWN-0111): the
/// arms of the conditional at `conditional` end the owner `name` on some paths only, and the
/// analysis wrote the statement into the arm `arm`, which still held the owner. One arm of an
/// `if` that is an `else if` chain holds one statement for each of its paths.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImpliedRelease {
    /// The body that holds the conditional.
    pub body: VerbBody,
    /// Whether the conditional is an `if` or a `case`.
    pub construct: super::errors::Conditional,
    /// The span of the conditional.
    pub conditional: SourceSpan,
    /// The arm that still held the owner: of an `if`, `0` is the block after the condition and
    /// `1` the `else` part, written or not; of a `case`, the position of the arm.
    pub arm: usize,
    /// The owner, as the program names it.
    pub name: String,
    /// Where the statement stands in the path that still held the owner.
    pub place: ReleasePlace,
    /// The part of the source that `place` speaks of: the block, the `if` that lacks an `else`,
    /// or the expression that the arm of a `case` is.
    pub at: SourceSpan,
}

/// Where a `drop` that the short form of a conditional means stands (REQ-OWN-0111).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleasePlace {
    /// The last statement of a block that the program wrote.
    EndOfBlock,
    /// In a block that the program wrote, directly before the value that the block ends in.
    BeforeValue,
    /// The only statement of the `else` block that an `if` lacked.
    NewElse,
    /// After the expression that an arm of a `case` statement is; the arm became a block.
    AfterArmExpression,
    /// Before the expression that is the value of an arm of a `case`; the arm became a block.
    BeforeArmValue,
}

impl ReleasePlace {
    /// Whether the statement stands before the value of its path, which is evaluated after it.
    pub fn is_before_value(self) -> bool {
        matches!(self, Self::BeforeValue | Self::BeforeArmValue)
    }
}

/// What a call `name(self: ROLE x, ...)` resolved to (REQ-TYPE-0012).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReceiverCallTarget {
    /// The method of a `perform` for this type of the receiver.
    Performed(TypeName),
    /// The method of the role that bounds a receiver of this generic type.
    Bound(TypeName),
    /// The method of the role of a `dynamic` receiver.
    Dynamic,
}

/// A call `name(self: ROLE x, ...)` that resolved to a role method rather than
/// to a plain verb (REQ-TYPE-0012). Code generation lowers it as the method
/// of its receiver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiverCallFact {
    /// The body that makes the call.
    pub body: VerbBody,
    pub span: SourceSpan,
    pub callee: String,
    pub target: ReceiverCallTarget,
    /// The role whose method it is, as the unit names the role.
    pub role: String,
}

/// A call `name(self: ROLE x, ...)` that resolved to the plain verb `name`,
/// whose `self` parameter takes the type of `x` (REQ-TYPE-0012), and not to a
/// role method of the same name. The module scope check reads it
/// (REQ-MOD-0004).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbReceiverCall {
    /// The body that makes the call.
    pub body: VerbBody,
    pub span: SourceSpan,
    pub callee: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExplicitDrop {
    pub binding_index: usize,
    pub span: SourceSpan,
    /// The field paths already moved out when the drop runs; empty when the
    /// whole owner is dropped.
    pub moved_fields: Vec<String>,
}

impl GenericInstance {
    pub fn identity(&self) -> TypeIdentity {
        self.identity.clone()
    }

    /// Whether it is the instance of a generic type, such as `Cell[u8]`, and not of a verb: a type
    /// is identified by its declaration. A verb may have the name of the type.
    /// REQ-MOD-0031
    pub(crate) fn is_of_a_type(&self) -> bool {
        self.identity.names_declaration()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackLayoutContract {
    pub name: String,
    pub identity: String,
    pub storage: String,
    pub storage_bytes: u64,
    pub storage_bits: u64,
    pub alignment_bytes: u64,
    pub endianness: String,
    pub fields: Vec<PackFieldContract>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackFieldContract {
    pub name: String,
    pub role: String,
    pub ty: String,
    pub offset: u16,
    pub width: u16,
    pub indexed_count: Option<u32>,
    pub has_default: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SerializationContract {
    pub name: String,
    pub source_type: String,
    pub encode_name: String,
    pub decode_name: String,
    pub validate_name: String,
    pub migrate_name: String,
    pub endianness: String,
    pub version_offset: u16,
    pub payload_offset: u16,
    pub payload_length: u16,
    pub checksum_start: u16,
    pub checksum_end: u16,
    pub checksum_offset: u16,
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ReachablePerformance {
    pub role_name: String,
    pub target_type: String,
    pub method_name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FatPointerLayout {
    pub data_ptr_word: u8,
    pub vtable_ptr_word: u8,
    pub word_count: u8,
    pub alignment_words: u8,
}

impl FatPointerLayout {
    pub const DYNAMIC_ROLE: Self =
        Self { data_ptr_word: 0, vtable_ptr_word: 1, word_count: 2, alignment_words: 1 };
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DynamicRoleType {
    pub role_name: String,
    pub layout: FatPointerLayout,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SemanticModel {
    pub bindings: Vec<Binding>,
    /// The events that changed the state of each binding (ADR-0128). It is
    /// recorded, never read by the analysis.
    pub history: OwnershipHistory,
    pub borrows: Vec<BorrowRecord>,
    pub exclusive_loans: Vec<ExclusiveLoan>,
    pub argument_roles: Vec<ArgumentRoleFact>,
    pub cleanup_plans: Vec<super::cleanup::ScopeCleanup>,
    pub explicit_drops: Vec<ExplicitDrop>,
    /// The `drop` statements that the analysis wrote for the short form of a conditional
    /// (ADR-0153). Each is also an entry of `explicit_drops`, like a `drop` of the source.
    pub implied_releases: Vec<ImpliedRelease>,
    /// Assignments to a live owner: the value the owner held is released
    /// before the new one is stored (ADR-0125). `span` is the assignment's.
    pub replacement_drops: Vec<ExplicitDrop>,
    /// The spans of the assignments to an owner whose value was moved or
    /// dropped before them (ADR-0046, REQ-CG-0024). The owner holds no value
    /// there, and the storage it had may hold the value it moved to another
    /// owner, so code generation builds the new value in storage of its own.
    pub reviving_assignments: Vec<crate::lexer::SourceSpan>,
    /// Assignments to a field or an array element that hold an owned value:
    /// the value is released before the new one is stored (ADR-0125).
    pub place_replacements: Vec<super::cleanup::PlaceReplacement>,
    /// Values that no binding receives, released after the expression that
    /// last reads them (ADR-0125).
    pub temporary_releases: Vec<super::cleanup::TemporaryRelease>,
    /// The calls of `box`, which build a value in a block (ADR-0147).
    pub box_calls: Vec<super::cleanup::BoxCall>,
    /// The arguments that observe or borrow the contents of a box, not the box (ADR-0147).
    pub lent_contents: Vec<crate::lexer::SourceSpan>,
    /// The places of boxes that a view observes as their contents (ADR-0147).
    pub viewed_contents: Vec<crate::lexer::SourceSpan>,
    /// The `abs` bindings that observe a place of another owner, by the span of
    /// their declarations (ADR-0146).
    pub observing_bindings: Vec<crate::lexer::SourceSpan>,
    /// The views in the arms of a conditional whose other arms make the value that the `abs`
    /// binding keeps: the binding keeps a copy of what such an arm observes.
    pub copied_views: Vec<crate::lexer::SourceSpan>,
    /// The `abs` bindings that hold a box and observe its contents (ADR-0146).
    pub held_boxes: Vec<super::cleanup::HeldBox>,
    /// Where the exit lists of each analysed verb body lie (ADR-0125).
    pub verb_cleanups: Vec<super::cleanup::VerbCleanup>,
    pub return_unwind_plans: Vec<super::cleanup::UnwindPlan>,
    pub loop_unwind_plans: Vec<super::cleanup::LoopUnwindPlan>,
    pub generic_instances: Vec<GenericInstance>,
    /// REQ-CG-0054, REQ-CG-0057: what each generic verb writes, for the instances of the verb:
    /// the payload slots of the variants it constructs and matches, and the nodes that hand
    /// over a value of a type parameter.
    pub written_verbs: Vec<super::WrittenVerb>,
    /// The type parameters that generic verbs zero, and what calls give for them (ADR-0147).
    pub zeroed_parameters: super::zeroed_elements::ZeroedParameters,
    pub pack_layouts: Vec<PackLayoutContract>,
    pub serialization_contracts: Vec<SerializationContract>,
    pub reachable_performances: Vec<ReachablePerformance>,
    pub dynamic_roles: Vec<DynamicRoleType>,
    pub drop_types: Vec<String>,
    pub binding_type_names: std::collections::BTreeMap<usize, TypeName>,
    pub arena_provenance: std::collections::BTreeMap<usize, usize>,
    pub literal_facts: Vec<LiteralFact>,
    pub conditional_facts: Vec<ConditionalFact>,
    /// The calls that resolved to a role method by the type of their `self`
    /// argument (REQ-TYPE-0012).
    pub receiver_calls: Vec<ReceiverCallFact>,
    /// The calls `name(self: ROLE x, ...)` that resolved to a plain verb by
    /// the type of their `self` argument (REQ-TYPE-0012).
    pub verb_receiver_calls: Vec<VerbReceiverCall>,
    /// What the checks of the whole program read about this unit (ADR-0149).
    pub unit_facts: super::program_facts::UnitFacts,
}
