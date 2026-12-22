//! Go to definition: the lookup in the document and its workspace, and the
//! definitions reached through imports.

mod imports;
mod lookup;

pub(super) use imports::is_import_binding;
pub(in crate::lsp) use lookup::{
    DefinitionLocation, PackageKnowledge, find_definition, find_definitions_in_workspace,
};
pub(super) use lookup::{identifier_span, top_level_span};
