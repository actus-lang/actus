mod compilation;
mod file_access;
mod overlays;
mod parsed;
mod queries;
mod source_map;

pub(crate) use compilation::{AnnotatedUnit, CompilationSession, parse_source};
pub(crate) use file_access::{list_source_directory, read_source_file, source_file_exists};
pub(crate) use overlays::{SourceOverlays, overlay_key};
pub(crate) use parsed::FrontendError;
pub(crate) use source_map::{SharedSourceMap, SourceMap, canonical_path};

#[cfg(test)]
mod tests;
