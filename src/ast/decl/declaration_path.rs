use crate::modules::aggregation::registry::RegistryToken;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct DeclarationPath {
    package: String,
    module_path: String,
    name: String,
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
        Self { package, module_path, name: name.into() }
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
        Self { package, module_path, name: name.into() }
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
    /// that package and the name. A registry package (`<owner>/<name>`) is
    /// named as a whole by its importer's alias, so the first segment of the
    /// module path is that alias and is left out; the alias a consumer gave a
    /// dependency is never part of it.
    ///
    /// REQ-CG-0020
    pub fn symbol_name(&self) -> String {
        let segments = self.module_path.split("::");
        let relative = segments.skip(usize::from(self.package.contains('/')));
        std::iter::once(self.package.as_str())
            .chain(relative)
            .chain(std::iter::once(self.name.as_str()))
            .collect::<Vec<_>>()
            .join("::")
    }
}

#[cfg(test)]
mod tests {
    use super::DeclarationPath;

    fn symbol_name(package: &str, module_path: &str) -> String {
        DeclarationPath::decoded(package, module_path, "Animal").symbol_name()
    }

    /// REQ-CG-0020
    #[test]
    fn a_registry_package_is_named_without_the_alias_of_its_importer() {
        assert_eq!(symbol_name("home/wire", "alias_a"), "home/wire::Animal");
        assert_eq!(symbol_name("home/wire", "alias_a::frames"), "home/wire::frames::Animal");
        assert_eq!(symbol_name("home/wire", "renamed"), "home/wire::Animal");
    }

    /// REQ-CG-0020
    #[test]
    fn a_path_package_and_the_root_package_keep_the_whole_module_path() {
        assert_eq!(symbol_name("real-pkg", "wire"), "real-pkg::wire::Animal");
        assert_eq!(symbol_name("app", "wire_home::body"), "app::wire_home::body::Animal");
    }
}
