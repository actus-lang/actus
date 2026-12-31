use crate::ast::abi::ForeignAbi;
use crate::ast::language::IntrinsicVerb;
use crate::ast::stmt::Block;
use crate::lexer::SourceSpan;

use super::types::{GenericParam, ReturnType, Role, TypeName};

/// A verb declared without a body: a C function, a verb of another module, or an action that the
/// language performs (`meta intrinsic`, ADR-0134).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExternalVerbDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub contract: Option<VerbContract>,
    pub unsafe_boundary: bool,
    pub module_import: bool,
    /// The calling convention of a native function; `None` for an intrinsic, which has none.
    pub abi: Option<ForeignAbi>,
    pub metadata: Vec<MetaAttribute>,
    pub name: String,
    /// Native ABI symbol used when generic specialization changes the Actus name.
    pub native_symbol: Option<String>,
    /// Symbol prefix of the module unit that defines this imported verb, so a
    /// call names the provider and never a source name that another unit may
    /// share (ADR-0141). `None` for a declaration written as `extern "C"`,
    /// whose native name is the C name, and for a verb of the program itself.
    pub provider_namespace: Option<String>,
    pub generic_parameters: Vec<GenericParam>,
    pub params: Vec<Param>,
    pub return_type: Option<ReturnType>,
    pub span: SourceSpan,
    /// Canonical identity of the verb this declaration names (ADR-0108);
    /// an imported alias carries the identity of its source verb.
    pub identity: Option<super::DeclarationId>,
    /// REQ-CG-0089: what an instance of a generic verb of another module is made from; `None`
    /// for a verb as a program writes it, like [`VerbDecl::instance`].
    pub instance: Option<VerbInstance>,
}

impl ExternalVerbDecl {
    /// REQ-TYPE-0043: the action of the language that this verb declares; `None` for a verb
    /// that a body or a native function performs.
    pub fn intrinsic(&self) -> Option<IntrinsicVerb> {
        self.metadata.iter().find_map(|attribute| match attribute {
            MetaAttribute::Intrinsic(intrinsic) => Some(*intrinsic),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbDecl {
    pub is_open: bool,
    pub doc: Option<String>,
    pub contract: Option<VerbContract>,
    pub metadata: Vec<MetaAttribute>,
    pub name: String,
    pub generic_parameters: Vec<GenericParam>,
    /// REQ-CG-0057: what the instance of a generic verb keeps of the verb it is made from;
    /// `None` for a verb as a program writes it. The specialization makes an instance, and no
    /// program can write one.
    pub instance: Option<VerbInstance>,
    pub params: Vec<Param>,
    pub return_type: Option<ReturnType>,
    pub body: Block,
    /// REQ-CG-0048: the identities given to the nodes of the body.
    pub node_ids: crate::ast::NodeIds,
    pub span: SourceSpan,
    /// Canonical identity of the verb (ADR-0108), set by plan annotation.
    pub identity: Option<super::DeclarationId>,
}

/// What the instance of a generic verb keeps of the verb it is made from (REQ-CG-0057).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbInstance {
    /// The types that the instance gives the type parameters of its verb, in the order of
    /// those parameters.
    pub type_arguments: Vec<TypeName>,
    /// REQ-CG-0054: the nodes at which the verb, as it is written, hands over a value of a
    /// type parameter that the instance gives `Void`, by their identity (REQ-CG-0048). In the
    /// instance such a node hands over nothing.
    pub void_values: std::collections::BTreeSet<crate::ast::NodeId>,
}

impl VerbDecl {
    /// REQ-CG-0057: whether the verb is the instance of a generic verb that gives `Void` to a
    /// type parameter. Such an instance keeps what its verb writes for a participant of that
    /// type parameter, and the participant holds nothing in it.
    pub fn gives_void(&self) -> bool {
        let given = self.instance.iter().flat_map(|instance| &instance.type_arguments);
        given.into_iter().any(TypeName::holds_nothing)
    }

    /// REQ-CG-0054: whether the verb is an instance in which `node` hands over nothing where
    /// its generic verb, as it is written, hands over a value of a type parameter.
    pub fn hands_over_void_at(&self, node: crate::ast::NodeId) -> bool {
        self.instance.as_ref().is_some_and(|instance| instance.void_values.contains(&node))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbContract {
    pub sections: Vec<VerbContractSection>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerbContractSection {
    pub kind: VerbContractSectionKind,
    pub text: String,
    pub span: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerbContractSectionKind {
    Purpose,
    Inputs,
    Outputs,
    Ownership,
    Invariants,
    Errors,
    SideEffects,
    Abi,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MetaAttribute {
    Test,
    Target(String),
    Fault(TestFault),
    Limitless(LimitlessScope),
    MustUse(String),
    Effect(Effect),
    Deterministic,
    Realtime,
    Bounded(BoundedContract),
    StackLimit(StackLimitContract),
    Capability(Capability),
    Repr(Repr),
    Volatile,
    ZeroOnDrop,
    Copy,
    /// REQ-TYPE-0043: the verb is an action that the language performs.
    Intrinsic(IntrinsicVerb),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Repr {
    c: bool,
    packed: bool,
    transparent: bool,
    alignment: Option<u32>,
}

impl Repr {
    pub const C: Self = Self { c: true, packed: false, transparent: false, alignment: None };
    pub const PACKED: Self = Self { c: false, packed: true, transparent: false, alignment: None };
    pub const TRANSPARENT: Self =
        Self { c: false, packed: false, transparent: true, alignment: None };

    pub const fn new(c: bool, packed: bool) -> Self {
        Self::from_flags(c, packed, false)
    }

    pub const fn from_flags(c: bool, packed: bool, transparent: bool) -> Self {
        Self { c, packed, transparent, alignment: None }
    }

    pub const fn with_alignment(self, alignment: u32) -> Self {
        Self { alignment: Some(alignment), ..self }
    }

    pub const fn with_optional_alignment(self, alignment: Option<u32>) -> Self {
        Self { alignment, ..self }
    }

    pub const fn transparent() -> Self {
        Self::TRANSPARENT
    }

    pub const fn is_c(self) -> bool {
        self.c
    }

    pub const fn is_packed(self) -> bool {
        self.packed
    }

    pub const fn is_transparent(self) -> bool {
        self.transparent
    }

    pub const fn alignment(self) -> Option<u32> {
        self.alignment
    }

    pub fn name(self) -> String {
        let mut names = Vec::new();
        if self.c {
            names.push("C");
        }
        if self.packed {
            names.push("packed");
        }
        if self.transparent {
            names.push("transparent");
        }
        let mut result = names.join(", ");
        if let Some(alignment) = self.alignment {
            if !result.is_empty() {
                result.push_str(", ");
            }
            result.push_str(&format!("align({alignment}u32)"));
        }
        result
    }

    pub const fn combine(self, other: Self) -> Self {
        Self {
            c: self.c || other.c,
            packed: self.packed || other.packed,
            transparent: self.transparent || other.transparent,
            alignment: match self.alignment {
                Some(alignment) => Some(alignment),
                None => other.alignment,
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedContract {
    pub max_iterations: Option<u32>,
    pub max_call_depth: Option<u32>,
    pub max_calls: Option<u32>,
    pub max_allocations: Option<u32>,
    pub max_allocation_bytes: Option<u64>,
    pub max_stack_bytes: Option<u64>,
    pub max_io_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct StackLimitContract {
    pub bytes: u32,
}

impl BoundedContract {
    pub fn is_empty(&self) -> bool {
        self.max_iterations.is_none()
            && self.max_call_depth.is_none()
            && self.max_calls.is_none()
            && self.max_allocations.is_none()
            && self.max_allocation_bytes.is_none()
            && self.max_stack_bytes.is_none()
            && self.max_io_bytes.is_none()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Effect {
    Blocking,
    Clock,
    Filesystem,
    Network,
    Allocation,
    Entropy,
    Volatile,
}

impl Effect {
    pub const ALL: [Self; 7] = [
        Self::Blocking,
        Self::Clock,
        Self::Filesystem,
        Self::Network,
        Self::Allocation,
        Self::Entropy,
        Self::Volatile,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "blocking" => Self::Blocking,
            "clock" => Self::Clock,
            "filesystem" => Self::Filesystem,
            "network" => Self::Network,
            "allocation" => Self::Allocation,
            "entropy" => Self::Entropy,
            "volatile" => Self::Volatile,
            _ => return None,
        })
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Blocking => "blocking",
            Self::Clock => "clock",
            Self::Filesystem => "filesystem",
            Self::Network => "network",
            Self::Allocation => "allocation",
            Self::Entropy => "entropy",
            Self::Volatile => "volatile",
        }
    }

    pub const fn is_nondeterministic(self) -> bool {
        matches!(
            self,
            Self::Clock | Self::Filesystem | Self::Network | Self::Entropy | Self::Volatile
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Capability {
    FilesystemCreateExclusive,
    PosixCloexec,
    PosixCreateExclusive,
    UnixRenameAtomic,
    WindowsFileIdentity,
    WindowsCreateNew,
    WindowsReplaceFile,
    VolatileWrite,
}

impl Capability {
    pub const ALL: [Self; 8] = [
        Self::FilesystemCreateExclusive,
        Self::PosixCloexec,
        Self::PosixCreateExclusive,
        Self::UnixRenameAtomic,
        Self::WindowsFileIdentity,
        Self::WindowsCreateNew,
        Self::WindowsReplaceFile,
        Self::VolatileWrite,
    ];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "filesystem.create_exclusive" => Self::FilesystemCreateExclusive,
            "posix.cloexec" => Self::PosixCloexec,
            "posix.create_exclusive" => Self::PosixCreateExclusive,
            "unix.rename_atomic" => Self::UnixRenameAtomic,
            "windows.file_identity" => Self::WindowsFileIdentity,
            "windows.create_new" => Self::WindowsCreateNew,
            "windows.replace_file" => Self::WindowsReplaceFile,
            "volatile.write" => Self::VolatileWrite,
            _ => return None,
        })
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::FilesystemCreateExclusive => "filesystem.create_exclusive",
            Self::PosixCloexec => "posix.cloexec",
            Self::PosixCreateExclusive => "posix.create_exclusive",
            Self::UnixRenameAtomic => "unix.rename_atomic",
            Self::WindowsFileIdentity => "windows.file_identity",
            Self::WindowsCreateNew => "windows.create_new",
            Self::WindowsReplaceFile => "windows.replace_file",
            Self::VolatileWrite => "volatile.write",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TestFault {
    StagingOpenFailure,
    WriteFailure,
    ShortWrite,
    FlushFailure,
    CloseFailure,
    CleanupFailure,
    RenameFailure,
    InterruptedBeforeRename,
    ParentOpenFailure,
    ParentSyncFailure,
    InterruptedPublication,
    AllocationFailure,
}

impl TestFault {
    pub const ALL: [Self; 12] = [
        Self::StagingOpenFailure,
        Self::WriteFailure,
        Self::ShortWrite,
        Self::FlushFailure,
        Self::CloseFailure,
        Self::CleanupFailure,
        Self::RenameFailure,
        Self::InterruptedBeforeRename,
        Self::ParentOpenFailure,
        Self::ParentSyncFailure,
        Self::InterruptedPublication,
        Self::AllocationFailure,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::StagingOpenFailure => "staging_open_failure",
            Self::WriteFailure => "write_failure",
            Self::ShortWrite => "short_write",
            Self::FlushFailure => "flush_failure",
            Self::CloseFailure => "close_failure",
            Self::CleanupFailure => "cleanup_failure",
            Self::RenameFailure => "rename_failure",
            Self::InterruptedBeforeRename => "interrupted_before_rename",
            Self::ParentOpenFailure => "parent_open_failure",
            Self::ParentSyncFailure => "parent_sync_failure",
            Self::InterruptedPublication => "interrupted_publication",
            Self::AllocationFailure => "allocation_failure",
        }
    }

    pub const fn code(self) -> i32 {
        match self {
            Self::StagingOpenFailure => 1,
            Self::WriteFailure => 2,
            Self::ShortWrite => 3,
            Self::FlushFailure => 4,
            Self::CloseFailure => 5,
            Self::CleanupFailure => 6,
            Self::RenameFailure => 7,
            Self::InterruptedBeforeRename => 8,
            Self::ParentOpenFailure => 9,
            Self::ParentSyncFailure => 10,
            Self::InterruptedPublication => 11,
            Self::AllocationFailure => 12,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "staging_open_failure" => Some(Self::StagingOpenFailure),
            "write_failure" => Some(Self::WriteFailure),
            "short_write" => Some(Self::ShortWrite),
            "flush_failure" => Some(Self::FlushFailure),
            "close_failure" => Some(Self::CloseFailure),
            "cleanup_failure" => Some(Self::CleanupFailure),
            "rename_failure" => Some(Self::RenameFailure),
            "interrupted_before_rename" => Some(Self::InterruptedBeforeRename),
            "parent_open_failure" => Some(Self::ParentOpenFailure),
            "parent_sync_failure" => Some(Self::ParentSyncFailure),
            "interrupted_publication" => Some(Self::InterruptedPublication),
            "allocation_failure" => Some(Self::AllocationFailure),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitlessScope {
    Verb,
    File,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Param {
    pub role: Role,
    pub name: String,
    pub dispatch: DispatchMode,
    pub ty: TypeName,
    pub span: SourceSpan,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DispatchMode {
    Static,
    Dynamic,
}
