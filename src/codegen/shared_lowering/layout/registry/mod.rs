use target_lexicon::PointerWidth;

use crate::ast::{
    EnumDef, EnumPayload, LanguageEnum, PackDecl, Program, Role, StructDef, StructFieldRole,
    TopLevelDecl, TypeName, primitive_type,
};

use super::super::super::BackendFieldLayout;
use super::super::{BackendLayout, BackendLayoutProvider};

mod options;
mod program_layouts;
mod provider;
mod type_layouts;

use super::super::super::abi::language_variants;

pub(crate) use program_layouts::ProgramLayouts;
