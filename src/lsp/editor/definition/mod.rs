//! Go to definition: the lookup in the document and its workspace, and the
//! definitions reached through imports.

mod file_declarations;
mod imports;
mod lookup;
mod method_sites;
mod written_names;

pub(super) use file_declarations::top_level_span;
pub(super) use imports::is_import_binding;
pub(in crate::lsp) use lookup::{
    DefinitionLocation, NamedPlace, PackageKnowledge, find_definition, find_definitions,
    find_definitions_in_workspace, find_named,
};
pub(super) use method_sites::{
    MethodSite, ParsedText, calls_performer, method_declared_at, possible_methods, recorded_method,
};
pub(super) use written_names::{identifier_span, written_name, written_variant};
