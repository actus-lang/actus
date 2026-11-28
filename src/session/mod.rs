mod compilation;
mod overlays;
mod parsed;
mod queries;
mod source_files;

pub(crate) use compilation::{AnnotatedUnit, CompilationSession, parse_source};
pub(crate) use overlays::{SourceOverlays, overlay_key};
pub(crate) use parsed::FrontendError;
pub(crate) use source_files::{list_source_directory, read_source_file, source_file_exists};

#[cfg(test)]
mod tests;
