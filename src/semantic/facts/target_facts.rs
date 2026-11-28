use crate::target::{EntryContract, TargetSpec};

/// The operating-system family the target belongs to, as far as `target`
/// attributes distinguish it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetPlatform {
    Windows,
    Unix,
}

/// A capability of the compiler for the analyzed target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetCapability {
    SemanticAnalysis,
    OwnershipRecords,
    PackLayouts,
    CheckedIndexing,
    HostedRuntime,
    FreestandingEntry,
}

impl TargetCapability {
    /// The stable kebab-case name of the capability.
    pub fn label(self) -> &'static str {
        match self {
            Self::SemanticAnalysis => "semantic-analysis",
            Self::OwnershipRecords => "ownership-records",
            Self::PackLayouts => "pack-layouts",
            Self::CheckedIndexing => "checked-indexing",
            Self::HostedRuntime => "hosted-runtime",
            Self::FreestandingEntry => "freestanding-entry",
        }
    }
}

/// The analyzed target and the capabilities the compiler offers for it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetFacts {
    pub triple: String,
    pub architecture: String,
    pub pointer_width: String,
    pub endianness: String,
    pub object_format: String,
    pub entry_contract: EntryContract,
    pub platform: TargetPlatform,
    pub capabilities: Vec<TargetCapability>,
}

impl TargetFacts {
    pub(super) fn from_target(target: &TargetSpec) -> Self {
        let entry_contract = target.entry_contract();
        let runtime = match entry_contract {
            EntryContract::Hosted => TargetCapability::HostedRuntime,
            EntryContract::Freestanding => TargetCapability::FreestandingEntry,
        };
        Self {
            triple: target.triple().to_string(),
            architecture: format!("{:?}", target.architecture),
            pointer_width: format!("{:?}", target.pointer_width),
            endianness: format!("{:?}", target.endianness),
            object_format: format!("{:?}", target.object_format),
            entry_contract,
            platform: if target.matches_platform("windows") {
                TargetPlatform::Windows
            } else {
                TargetPlatform::Unix
            },
            capabilities: vec![
                TargetCapability::SemanticAnalysis,
                TargetCapability::OwnershipRecords,
                TargetCapability::PackLayouts,
                TargetCapability::CheckedIndexing,
                runtime,
            ],
        }
    }
}
