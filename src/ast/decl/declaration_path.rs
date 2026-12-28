use crate::modules::aggregation::registry::RegistryToken;

use super::DeclarationIdentity;

/// The identity of a declaration: the package, the module path and the name.
///
/// `dependency_key_segments` says how many leading segments of `module_path` are
/// the key an importer gave the dependency that holds the module (one under a
/// dependency, none in the root package and in the standard library). The key
/// names the package as a whole, so it is no part of the path of the module
/// inside the package. It describes how the module path is written, not which
/// declaration it is: two paths that differ only in it are one identity.
#[derive(Clone, Debug)]
pub struct DeclarationPath {
    package: String,
    module_path: String,
    name: String,
    dependency_key_segments: usize,
}

impl PartialEq for DeclarationPath {
    fn eq(&self, other: &Self) -> bool {
        self.identity_parts() == other.identity_parts()
    }
}

impl Eq for DeclarationPath {}

impl std::hash::Hash for DeclarationPath {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.identity_parts().hash(state);
    }
}

impl PartialOrd for DeclarationPath {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for DeclarationPath {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.identity_parts().cmp(&other.identity_parts())
    }
}

impl DeclarationPath {
    pub(crate) fn new(
        _token: RegistryToken,
        package: impl Into<String>,
        module_path: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        let package = package.into();
        let module_path = module_path.into();
        assert!(!package.is_empty(), "declaration identity requires a package");
        assert!(!module_path.is_empty(), "declaration identity requires a module path");
        Self { package, module_path, name: name.into(), dependency_key_segments: 0 }
    }

    pub(in crate::ast) fn decoded(
        package: impl Into<String>,
        module_path: impl Into<String>,
        name: impl Into<String>,
    ) -> Self {
        let package = package.into();
        let module_path = module_path.into();
        assert!(!package.is_empty(), "decoded declaration identity requires a package");
        assert!(!module_path.is_empty(), "decoded declaration identity requires a module path");
        Self { package, module_path, name: name.into(), dependency_key_segments: 0 }
    }

    /// The same identity for a module that a dependency holds: the first
    /// `segments` segments of its module path are the key of the dependency.
    ///
    /// REQ-PKG-0070
    pub(crate) fn under_dependency_key(mut self, segments: usize) -> Self {
        self.dependency_key_segments = segments;
        self
    }

    /// The path of the declaration `name` of the same module.
    pub(super) fn beside(&self, name: &str) -> Self {
        Self { name: name.to_owned(), ..self.clone() }
    }

    pub(crate) fn dependency_key_segments(&self) -> usize {
        self.dependency_key_segments
    }

    fn identity_parts(&self) -> (&str, &str, &str) {
        (&self.package, &self.module_path, &self.name)
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn module_path(&self) -> &str {
        &self.module_path
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name of the declaration in a native symbol when two modules declare
    /// a type of its name: the canonical package, the path of the module inside
    /// that package and the name. The key of a dependency names the package as a
    /// whole, so the leading segments of the module path that are that key are
    /// left out; the key a consumer gave a dependency is never part of it.
    ///
    /// REQ-CG-0020, REQ-PKG-0070
    pub fn symbol_name(&self) -> String {
        let relative = self.module_path.split("::").skip(self.dependency_key_segments);
        std::iter::once(self.package.as_str())
            .chain(relative)
            .chain(std::iter::once(self.name.as_str()))
            .collect::<Vec<_>>()
            .join("::")
    }
}

impl DeclarationIdentity {
    /// The package and the module of the declaration; `None` for a name that no declaration has.
    pub fn declared_module(&self) -> Option<(&str, &str)> {
        match self {
            Self::Declaration(path) => Some((path.package(), path.module_path())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DeclarationPath;

    fn symbol_name(package: &str, module_path: &str, key_segments: usize) -> String {
        DeclarationPath::decoded(package, module_path, "Animal")
            .under_dependency_key(key_segments)
            .symbol_name()
    }

    /// REQ-CG-0020, REQ-PKG-0070
    #[test]
    fn a_dependency_is_named_without_the_key_of_its_importer() {
        assert_eq!(symbol_name("home/wire", "alias_a", 1), "home/wire::Animal");
        assert_eq!(symbol_name("home/wire", "alias_a::frames", 1), "home/wire::frames::Animal");
        assert_eq!(symbol_name("home/wire", "renamed", 1), "home/wire::Animal");
        assert_eq!(symbol_name("real-pkg", "wire_alias", 1), "real-pkg::Animal");
        assert_eq!(symbol_name("real-pkg", "key::frames", 1), "real-pkg::frames::Animal");
    }

    /// REQ-CG-0020
    #[test]
    fn the_root_package_keeps_the_whole_module_path() {
        assert_eq!(symbol_name("app", "wire_home::body", 0), "app::wire_home::body::Animal");
        assert_eq!(symbol_name("real-pkg", "wire", 0), "real-pkg::wire::Animal");
    }

    /// REQ-PKG-0070
    #[test]
    fn the_key_segments_describe_the_path_and_are_not_part_of_the_identity() {
        let under = DeclarationPath::decoded("p", "k::m", "T").under_dependency_key(1);
        assert_eq!(under, DeclarationPath::decoded("p", "k::m", "T"));
    }
}
