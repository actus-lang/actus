use std::path::{Path, PathBuf};

use super::fetch::cache_root_from_environment;

/// Where registry packages are cached and whether they may be downloaded: the
/// context a command hands to the code that loads a project. The command line
/// creates it once, where it reads `ACTUS_HOME`, `HOME` and `LOCALAPPDATA`;
/// nothing below reads the environment.
///
/// A context without a cache root, which is what [`RegistryContext::default`]
/// gives, never downloads and finds no cached package.
///
/// REQ-PKG-0031, REQ-PKG-0035
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegistryContext {
    cache_root: Option<PathBuf>,
    offline: bool,
}

impl RegistryContext {
    pub fn new(cache_root: Option<PathBuf>, offline: bool) -> Self {
        Self { cache_root, offline }
    }

    /// The context of a command line: the cache root of the environment
    /// (REQ-PKG-0031). This is the one place that reads the environment.
    pub fn from_environment(offline: bool) -> Self {
        Self::new(cache_root_from_environment(), offline)
    }

    pub fn cache_root(&self) -> Option<&Path> {
        self.cache_root.as_deref()
    }

    /// True when no command may download an archive.
    pub fn offline(&self) -> bool {
        self.offline
    }
}
