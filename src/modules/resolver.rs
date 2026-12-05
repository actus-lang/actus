use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use super::package_sources::{PackageRole, PackageSourceIdentity};
pub use super::resolution_error::ModuleResolutionError;
use crate::session::{CompilationSession, list_source_directory, source_file_exists};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedModule {
    pub(super) module_path: String,
    pub(super) facade: PathBuf,
    pub(super) siblings: Vec<PathBuf>,
    pub(super) children: Vec<ResolvedChildModule>,
}

impl ResolvedModule {
    pub fn module_path(&self) -> &str {
        &self.module_path
    }

    pub fn facade(&self) -> &Path {
        &self.facade
    }

    pub fn siblings(&self) -> &[PathBuf] {
        &self.siblings
    }

    /// Returns child directory modules discovered beneath this module.
    pub fn children(&self) -> &[ResolvedChildModule] {
        &self.children
    }

    pub fn source_files(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(self.facade.as_path()).chain(self.siblings.iter().map(PathBuf::as_path))
    }
}

/// A child directory module and its canonical facade discovered by the resolver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedChildModule {
    module_path: String,
    directory: PathBuf,
    facade: PathBuf,
}

impl ResolvedChildModule {
    /// Returns the canonical `::`-separated module path.
    pub fn module_path(&self) -> &str {
        &self.module_path
    }

    /// Returns the child module directory.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Returns the child module's canonical facade.
    pub fn facade(&self) -> &Path {
        &self.facade
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleResolver {
    pub(crate) source_root: PathBuf,
    pub(crate) package_identity: PackageSourceIdentity,
    pub(crate) dependency_roots: BTreeMap<String, PathBuf>,
    /// The local names in `dependency_roots` that name a registry package as a
    /// whole (REQ-PKG-0008).
    pub(super) registry_names: BTreeSet<String>,
    /// The canonical package of each dependency alias: `<owner>/<name>` of a
    /// registry package, the manifest name of a path package. It names the
    /// package in native symbols (REQ-CG-0018).
    pub(super) canonical_packages: BTreeMap<String, String>,
    /// The manifest name of the root package, which names its modules in native
    /// symbols; without it the package identity stands in (REQ-CG-0018).
    pub(super) root_package_name: Option<String>,
    runtime_source_root: Option<PathBuf>,
    runtime_module_roots: BTreeMap<String, PathBuf>,
    pub(crate) session: Option<CompilationSession>,
    module_tests: BTreeMap<String, Vec<PathBuf>>,
}

impl ModuleResolver {
    pub fn new(source_root: impl Into<PathBuf>) -> Self {
        let source_root = source_root.into();
        Self {
            package_identity: PackageSourceIdentity::new(
                source_root
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("root")
                    .replace('-', "_"),
                &source_root,
                PackageRole::Root,
            ),
            source_root,
            dependency_roots: BTreeMap::new(),
            registry_names: BTreeSet::new(),
            canonical_packages: BTreeMap::new(),
            root_package_name: None,
            runtime_source_root: None,
            runtime_module_roots: BTreeMap::new(),
            session: None,
            module_tests: BTreeMap::new(),
        }
    }

    pub fn with_dependencies(
        source_root: impl Into<PathBuf>,
        dependency_roots: &BTreeMap<String, PathBuf>,
    ) -> Self {
        let source_root = source_root.into();
        Self {
            source_root: source_root.clone(),
            package_identity: PackageSourceIdentity::new("root", source_root, PackageRole::Root),
            dependency_roots: dependency_roots.clone(),
            registry_names: BTreeSet::new(),
            canonical_packages: BTreeMap::new(),
            root_package_name: None,
            runtime_source_root: None,
            runtime_module_roots: BTreeMap::new(),
            session: None,
            module_tests: BTreeMap::new(),
        }
    }

    pub fn with_dependencies_and_runtime(
        source_root: impl Into<PathBuf>,
        dependency_roots: &BTreeMap<String, PathBuf>,
        runtime_source_root: Option<&Path>,
        runtime_module_roots: &BTreeMap<String, PathBuf>,
    ) -> Self {
        let source_root = source_root.into();
        Self {
            source_root: source_root.clone(),
            package_identity: PackageSourceIdentity::new("root", source_root, PackageRole::Root),
            dependency_roots: dependency_roots.clone(),
            registry_names: BTreeSet::new(),
            canonical_packages: BTreeMap::new(),
            root_package_name: None,
            runtime_source_root: runtime_source_root.map(Path::to_owned),
            runtime_module_roots: runtime_module_roots.clone(),
            session: None,
            module_tests: BTreeMap::new(),
        }
    }

    /// Compiles `files` as part of the module `module_path`, as if they were
    /// additional sibling files of its directory. The test runner uses it for
    /// the files of a module's `tests` directory (ADR-0121).
    pub fn with_module_tests(mut self, module_path: &str, files: Vec<PathBuf>) -> Self {
        self.module_tests.insert(module_path.to_owned(), files);
        self
    }

    pub(super) fn resolve_directory(
        &self,
        module_path: &str,
        directory: &Path,
        module_name: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let mut resolved =
            resolve_directory(self.session.as_ref(), module_path, directory, module_name)?;
        if let Some(files) = self.module_tests.get(module_path) {
            resolved.siblings.extend(files.iter().cloned());
            resolved.siblings.sort_by_key(|path| normalized_path(path));
        }
        Ok(resolved)
    }

    pub fn resolve(&self, module_path: &str) -> Result<ResolvedModule, ModuleResolutionError> {
        let segments = parse_segments(module_path)?;
        if let Some(module_name) = segments.get(1)
            && segments.first() == Some(&"std")
        {
            return self.resolve_runtime_module(module_path, &segments, module_name);
        }
        if let Some(root) = self.registry_root(segments[0]) {
            return match &segments[1..] {
                [] => self.resolve_directory(module_path, &root, "lib"),
                module_segments => self.resolve_in_root(module_path, &root, module_segments),
            };
        }
        let (root, module_segments) = self.root_and_segments(&segments);
        if module_segments.is_empty() {
            return Err(ModuleResolutionError::InvalidPath(module_path.to_owned()));
        }
        self.resolve_in_root(module_path, &root, module_segments)
    }

    /// Resolves a module for compiler-internal aggregation after its parent
    /// facade has already admitted the child. Direct external resolution must
    /// continue to use [`Self::resolve`] so facade bypasses remain rejected.
    pub(crate) fn resolve_for_aggregation(
        &self,
        module_path: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let segments = parse_segments(module_path)?;
        if segments.len() <= 1 {
            return self.resolve(module_path);
        }
        if segments.first() == Some(&"std") {
            return self.resolve(module_path);
        }
        let parent_path = segments[..segments.len() - 1].join("::");
        match self.resolve_for_aggregation_parent(&parent_path) {
            Ok(parent) => self.resolve_child_from_parent(
                parent,
                &parent_path,
                segments.last().expect("non-empty path"),
            ),
            Err(ModuleResolutionError::MissingFacade { .. }) if segments.len() == 2 => {
                self.resolve(module_path)
            }
            Err(error) => Err(error),
        }
    }

    fn resolve_for_aggregation_parent(
        &self,
        module_path: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let segments = parse_segments(module_path)?;
        if segments.len() <= 1 {
            return self.resolve(module_path);
        }
        let parent_path = segments[..segments.len() - 1].join("::");
        let parent = self.resolve_for_aggregation_parent(&parent_path)?;
        self.resolve_child_from_parent(
            parent,
            &parent_path,
            segments.last().expect("non-empty path"),
        )
    }

    fn resolve_runtime_module(
        &self,
        module_path: &str,
        segments: &[&str],
        module_name: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let Some(root) = self.runtime_module_roots.get(module_name) else {
            let root = self.runtime_source_root.as_ref().ok_or_else(|| {
                ModuleResolutionError::StandardLibraryUnavailable(module_path.to_owned())
            })?;
            let expected = root.join(module_name).join(format!("{module_name}.act"));
            return if source_file_exists(self.session.as_ref(), &expected) {
                Err(ModuleResolutionError::IncompatibleRuntime {
                    module: module_path.to_owned(),
                    expected,
                })
            } else {
                Err(ModuleResolutionError::MissingFacade {
                    module: module_path.to_owned(),
                    expected,
                })
            };
        };
        if segments.len() != 2 {
            return Err(ModuleResolutionError::InvalidPath(module_path.to_owned()));
        }
        self.resolve_directory(module_path, root, module_name)
    }

    /// Resolves a child through an already-resolved parent facade.
    ///
    /// This is the internal aggregation path. External imports must continue
    /// to use [`Self::resolve`] so direct child-facade bypasses remain rejected.
    pub fn resolve_child(
        &self,
        parent_module_path: &str,
        child_name: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        if !valid_segment(child_name) {
            return Err(ModuleResolutionError::InvalidPath(format!(
                "{parent_module_path}::{child_name}"
            )));
        }
        let parent = self.resolve_for_aggregation(parent_module_path)?;
        self.resolve_child_from_parent(parent, parent_module_path, child_name)
    }

    fn resolve_child_from_parent(
        &self,
        parent: ResolvedModule,
        parent_module_path: &str,
        child_name: &str,
    ) -> Result<ResolvedModule, ModuleResolutionError> {
        let Some(child) = parent
            .children()
            .iter()
            .find(|child| child.module_path().rsplit("::").next() == Some(child_name))
        else {
            return Err(ModuleResolutionError::MissingFacade {
                module: format!("{parent_module_path}::{child_name}"),
                expected: parent
                    .facade()
                    .parent()
                    .unwrap_or_else(|| Path::new(""))
                    .join(child_name)
                    .join(format!("{child_name}.act")),
            });
        };
        self.resolve_directory(child.module_path(), child.directory(), child_name)
    }

    fn root_and_segments<'a>(&'a self, segments: &'a [&str]) -> (PathBuf, &'a [&'a str]) {
        if segments.first() == Some(&"std")
            && let Some(root) = &self.runtime_source_root
        {
            return (root.clone(), &segments[1..]);
        }
        let root = self
            .dependency_roots
            .get(segments[0])
            .cloned()
            .unwrap_or_else(|| self.source_root.clone());
        (root, segments)
    }

    pub(super) fn module_file_root(&self, root: &Path, segments: &[&str]) -> PathBuf {
        segments.iter().fold(root.to_owned(), |path, segment| path.join(segment))
    }
}

fn parse_segments(module_path: &str) -> Result<Vec<&str>, ModuleResolutionError> {
    let segments = module_path.split("::").collect::<Vec<_>>();
    if segments.is_empty() || segments.iter().any(|segment| !valid_segment(segment)) {
        return Err(ModuleResolutionError::InvalidPath(module_path.to_owned()));
    }
    Ok(segments)
}

fn valid_segment(segment: &str) -> bool {
    let mut characters = segment.chars();
    let Some(first) = characters.next() else { return false };
    (first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

pub(super) fn reject_facade_bypass(
    session: Option<&CompilationSession>,
    root: &Path,
    segments: &[&str],
    module_path: &str,
) -> Result<(), ModuleResolutionError> {
    if segments.len() < 2 {
        return Ok(());
    }
    for parent_length in 1..segments.len() {
        let parent = segments[..parent_length]
            .iter()
            .fold(root.to_owned(), |path, segment| path.join(segment));
        if !parent.is_dir() {
            continue;
        }
        let parent_name = segments[parent_length - 1];
        let facade = parent.join(format!("{parent_name}.act"));
        if source_file_exists(session, &facade) {
            return Err(ModuleResolutionError::BypassesFacade {
                module: module_path.to_owned(),
                parent: segments[..parent_length].join("::"),
                facade,
            });
        }
    }
    Ok(())
}

fn resolve_directory(
    session: Option<&CompilationSession>,
    module_path: &str,
    directory: &Path,
    module_name: &str,
) -> Result<ResolvedModule, ModuleResolutionError> {
    if module_name == TESTS_DIRECTORY {
        return Err(tests_directory_is_not_a_module(directory));
    }
    let facade = directory.join(format!("{module_name}.act"));
    if !source_file_exists(session, &facade) {
        return Err(ModuleResolutionError::MissingFacade {
            module: module_path.to_owned(),
            expected: facade,
        });
    }
    let mut siblings = discover_siblings(session, directory, &facade)?;
    siblings.sort_by_key(|path| normalized_path(path));
    let children = discover_children(session, module_path, directory, &siblings)?;
    Ok(ResolvedModule { module_path: module_path.to_owned(), facade, siblings, children })
}

fn discover_siblings(
    session: Option<&CompilationSession>,
    directory: &Path,
    facade: &Path,
) -> Result<Vec<PathBuf>, ModuleResolutionError> {
    let entries =
        list_source_directory(session, directory).map_err(|error| io_error(directory, error))?;
    let mut siblings = Vec::new();
    for path in entries {
        if is_act_file(session, &path) && path != facade {
            siblings.push(path);
        }
    }
    Ok(siblings)
}

fn discover_children(
    session: Option<&CompilationSession>,
    module_path: &str,
    directory: &Path,
    siblings: &[PathBuf],
) -> Result<Vec<ResolvedChildModule>, ModuleResolutionError> {
    let sibling_names = siblings
        .iter()
        .filter_map(|path| path.file_stem().and_then(|stem| stem.to_str()))
        .collect::<HashSet<_>>();
    let entries =
        list_source_directory(session, directory).map_err(|error| io_error(directory, error))?;
    let mut children = Vec::new();
    for child_directory in entries {
        if !child_directory.is_dir() {
            continue;
        }
        let Some(child_name) =
            child_directory.file_name().and_then(|name| name.to_str()).map(str::to_owned)
        else {
            continue;
        };
        if !valid_segment(&child_name) {
            continue;
        }
        let child_facade = child_directory.join(format!("{child_name}.act"));
        if child_name == TESTS_DIRECTORY {
            // A tests directory belongs to its module and is never a child
            // module (ADR-0121); only a facade inside it is an error.
            if source_file_exists(session, &child_facade) {
                return Err(tests_directory_is_not_a_module(&child_directory));
            }
            continue;
        }
        if sibling_names.contains(child_name.as_str()) {
            return Err(ModuleResolutionError::AmbiguousModule {
                module: format!("{module_path}::{child_name}"),
                directory: child_directory,
                file: directory.join(format!("{child_name}.act")),
            });
        }
        if !source_file_exists(session, &child_facade) {
            return Err(ModuleResolutionError::MissingFacade {
                module: format!("{module_path}::{child_name}"),
                expected: child_facade,
            });
        }
        children.push(ResolvedChildModule {
            module_path: format!("{module_path}::{child_name}"),
            directory: child_directory,
            facade: child_facade,
        });
    }
    children.sort_by(|left, right| left.module_path.cmp(&right.module_path));
    Ok(children)
}

/// The directory name that holds module tests; it never names a module.
pub(crate) const TESTS_DIRECTORY: &str = "tests";

fn tests_directory_is_not_a_module(directory: &Path) -> ModuleResolutionError {
    ModuleResolutionError::TestLayout {
        path: directory.to_owned(),
        message: "a `tests` directory holds the tests of its module and is never a module; \
                  remove its facade `tests.act`, or rename the directory if it holds a module"
            .to_owned(),
    }
}

fn is_act_file(session: Option<&CompilationSession>, path: &Path) -> bool {
    source_file_exists(session, path)
        && path.extension().and_then(|extension| extension.to_str()) == Some("act")
}

fn normalized_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn io_error(path: &Path, error: std::io::Error) -> ModuleResolutionError {
    ModuleResolutionError::Io { path: path.to_owned(), message: error.to_string() }
}
