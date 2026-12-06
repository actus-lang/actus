use std::fs;
use std::path::{Path, PathBuf};

use super::resolver::ModuleResolver;
use crate::session::CompilationSession;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PackageRole {
    Root,
    Dependency,
    RuntimeStd,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageSourceIdentity {
    identity: String,
    source_root: PathBuf,
    role: PackageRole,
}

impl PackageSourceIdentity {
    pub fn new(
        identity: impl Into<String>,
        source_root: impl Into<PathBuf>,
        role: PackageRole,
    ) -> Self {
        let source_root = source_root.into();
        let source_root = fs::canonicalize(&source_root).unwrap_or(source_root);
        Self { identity: identity.into(), source_root, role }
    }

    pub fn identity(&self) -> &str {
        &self.identity
    }

    pub fn source_root(&self) -> &Path {
        &self.source_root
    }

    pub const fn role(&self) -> &PackageRole {
        &self.role
    }
}

impl ModuleResolver {
    pub(crate) fn with_session(mut self, session: CompilationSession) -> Self {
        self.session = Some(session);
        self
    }

    pub(crate) fn session(&self) -> Option<&CompilationSession> {
        self.session.as_ref()
    }

    pub(crate) fn with_package_identity(
        mut self,
        identity: impl Into<String>,
        source_root: impl Into<PathBuf>,
    ) -> Self {
        self.package_identity =
            PackageSourceIdentity::new(identity, source_root, PackageRole::Root);
        self
    }

    pub(crate) fn package_identity(&self) -> &PackageSourceIdentity {
        &self.package_identity
    }

    /// Names the canonical package of each dependency alias for the symbols of
    /// its modules (REQ-CG-0018).
    pub fn with_canonical_packages(
        mut self,
        packages: &std::collections::BTreeMap<String, String>,
        root_package_name: &str,
    ) -> Self {
        self.canonical_packages = packages.clone();
        self.root_package_name = Some(root_package_name.to_owned());
        self
    }

    /// The namespace, and so the native symbol prefix, of module `module_path`:
    /// its package is the canonical identity of the package that holds it
    /// (`std`, `<owner>/<name>` of a registry package, the manifest name of a
    /// path package or of the root package), never the alias of the importer.
    ///
    /// REQ-CG-0018
    pub(crate) fn module_namespace(
        &self,
        module_path: &str,
    ) -> Result<crate::modules::ModuleNamespace, super::ModuleResolutionError> {
        use crate::modules::ModuleNamespace;
        let segments = module_path.split("::").collect::<Vec<_>>();
        let first = segments.first().copied().unwrap_or_default();
        if first == "std" {
            return ModuleNamespace::from_module_path(module_path);
        }
        if self.dependency_roots.contains_key(first) {
            let canonical = self.canonical_packages.get(first).map_or(first, String::as_str);
            // The key of a dependency names the package as a whole, so the path
            // inside the package leaves it out.
            return ModuleNamespace::for_package(module_path, canonical, &segments[1..]);
        }
        let identity =
            self.root_package_name.as_deref().unwrap_or(self.package_identity.identity());
        ModuleNamespace::for_package(module_path, identity, &segments)
            .or_else(|_| ModuleNamespace::from_module_path(module_path))
    }

    /// How many leading segments of `module_path` are the key an importer gave a
    /// dependency (one for a module of a dependency, none for a module of the root
    /// package and of the standard library). The key names the package as a whole, so
    /// it is not part of the path of the module inside the package.
    ///
    /// REQ-PKG-0070
    pub(crate) fn dependency_key_segments(&self, module_path: &str) -> usize {
        let first = module_path.split("::").next().unwrap_or_default();
        usize::from(first != "std" && self.dependency_roots.contains_key(first))
    }

    /// The package that holds module `module_path`, as the declaration identity of
    /// its types names it: the canonical package of a dependency, never the alias
    /// an importer gave it.
    ///
    /// REQ-CG-0020
    pub(crate) fn module_package_identity(&self, module_path: &str) -> String {
        if module_path == "std" || module_path.starts_with("std::") {
            return "std".to_owned();
        }
        let root = module_path.split("::").next().unwrap_or_default();
        if self.dependency_roots.contains_key(root) {
            return self
                .canonical_packages
                .get(root)
                .cloned()
                .unwrap_or_else(|| root.replace('-', "_"));
        }
        self.package_identity.identity.clone()
    }
}
