use std::collections::BTreeMap;

use target_lexicon::PointerWidth;

use crate::ast::{
    BuiltinType, EnumDef, EnumPayload, LanguageEnum, PackDecl, Program, Role, StructDef,
    StructFieldRole, TopLevelDecl, TypeName, primitive_type,
};

use super::super::super::BackendFieldLayout;
use super::super::super::symbols::{SymbolIdentity, SymbolKind};
use super::super::{
    BackendCleanupArgument, BackendCleanupBridge, BackendCleanupBridgeDescriptor,
    BackendCleanupField, BackendCleanupProvider, BackendCleanupResolvedDescriptor,
    BackendCleanupResult, BackendContractError, BackendLayout, BackendLayoutProvider,
};

mod cleanup;
mod options;
mod program_layouts;
mod program_symbols;
mod provider;
mod release;
mod type_layouts;

use super::super::super::abi::language_variants;
use options::is_niche_pointer_option;
use program_symbols::{collect_drop_symbols, collect_imported_namespaces};

pub(crate) use program_layouts::ProgramLayouts;
