//! The registry packages among the dependency roots of a [`ModuleResolver`]
//! (ADR-0139 rule R4, REQ-PKG-0008): the local name of a registry package names
//! the package as a whole.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::resolver::{
    ModuleResolutionError, ModuleResolver, ResolvedModule, reject_facade_bypass,
};
use crate::session::source_file_exists;

impl ModuleResolver {
    /// Names the registry dependencies among the dependency roots: the local
    /// name of each names its package as a whole, so `<name>` is the library
    /// root `lib.act` and `<name>::<module>` a module of the package.
    ///
    /// REQ-PKG-0008
    pub fn with_registry_dependencies(mut self, names: &BTreeSet<String>) -> Self {
        self.registry_names = names.clone();
        self
    }

    /// The source root of the registry package named `local`, if it is one.
    pub(super) fn registry_root(&self, local: &str) -> Option<PathBuf> {
        self.registry_names.contains(local).then(|| self.dependency_roots.get(local).cloned())?
    }

    pub(super) fn resolve_in_root(
        &self,
        module_path: &str,
        root: &Path,
        module_segments: &[&str],
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let root = root.to_path_buf();
        reject_facade_bypass(self.session.as_ref(), &root, module_segments, module_path)?;
        let directory =
            module_segments.iter().fold(root.clone(), |path, segment| path.join(segment));
        let file = self.module_file_root(&root, module_segments).with_extension("act");
        if directory.is_dir() && source_file_exists(self.session.as_ref(), &file) {
            return Err(ModuleResolutionError::AmbiguousModule {
                module: module_path.to_owned(),
                directory,
                file,
            });
        }
        if directory.is_dir() {
            return self.resolve_directory(
                module_path,
                &directory,
                module_segments.last().expect("path"),
            );
        }
        if source_file_exists(self.session.as_ref(), &file) {
            return Ok(ResolvedModule {
                module_path: module_path.to_owned(),
                facade: file,
                siblings: Vec::new(),
                children: Vec::new(),
            });
        }
        Err(ModuleResolutionError::MissingFacade {
            module: module_path.to_owned(),
            expected: directory.join(format!("{}.act", module_segments.last().expect("path"))),
        })
    }
}
