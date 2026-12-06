use crate::modules::ModuleResolutionError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleNamespace {
    module_path: String,
    symbol_prefix: String,
}

impl ModuleNamespace {
    pub fn root() -> Self {
        Self { module_path: "<root>".to_owned(), symbol_prefix: "actus_root".to_owned() }
    }

    pub fn from_module_path(module_path: &str) -> Result<Self, ModuleResolutionError> {
        let segments = module_path.split("::").collect::<Vec<_>>();
        if segments.is_empty() || segments.iter().any(|segment| !valid_segment(segment)) {
            return Err(ModuleResolutionError::InvalidPath(module_path.to_owned()));
        }
        let canonical_path = segments.join("::");
        let symbol_prefix = segments
            .iter()
            .map(|segment| format!("{}_{}", segment.len(), segment))
            .collect::<Vec<_>>()
            .join("_");
        Ok(Self {
            module_path: canonical_path,
            symbol_prefix: format!("actus_mod_{symbol_prefix}"),
        })
    }

    /// The namespace of module `module_path` whose package has the canonical
    /// identity `package` (`<owner>/<name>` of a registry package, the manifest
    /// name of the root package or a path package, `std` for the standard
    /// library) and whose path inside the package is `relative`. Every part is
    /// length delimited, and the package is written with one injective encoding:
    /// `_` is `_5f`, `-` is `_2d` and `/` is `_2f`, so two different package
    /// identities never share a prefix. The local alias a consumer gave a
    /// dependency is not part of it.
    ///
    /// REQ-CG-0018
    pub fn for_package(
        module_path: &str,
        package: &str,
        relative: &[&str],
    ) -> Result<Self, ModuleResolutionError> {
        let invalid = || ModuleResolutionError::InvalidPath(module_path.to_owned());
        let escaped = encode_package(package);
        if !valid_segment(&escaped) || relative.iter().any(|segment| !valid_segment(segment)) {
            return Err(invalid());
        }
        let mut parts = vec![format!("{}_{escaped}", escaped.len())];
        parts.extend(relative.iter().map(|segment| format!("{}_{segment}", segment.len())));
        Ok(Self {
            module_path: module_path.to_owned(),
            symbol_prefix: format!("actus_mod_{}", parts.join("_")),
        })
    }

    pub fn module_path(&self) -> &str {
        &self.module_path
    }

    pub fn symbol_prefix(&self) -> &str {
        &self.symbol_prefix
    }
}

/// The injective encoding of a package identity in a symbol prefix (REQ-CG-0018).
fn encode_package(package: &str) -> String {
    package.replace('_', "_5f").replace('-', "_2d").replace('/', "_2f")
}

fn valid_segment(segment: &str) -> bool {
    let mut characters = segment.chars();
    let Some(first) = characters.next() else { return false };
    (first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::ModuleNamespace;

    #[test]
    fn creates_stable_length_delimited_symbol_prefixes() {
        let namespace = ModuleNamespace::from_module_path("graphics::math").unwrap();
        assert_eq!(namespace.module_path(), "graphics::math");
        assert_eq!(namespace.symbol_prefix(), "actus_mod_8_graphics_4_math");
    }

    #[test]
    fn distinguishes_segment_boundaries_without_separator_ambiguity() {
        let first = ModuleNamespace::from_module_path("ab::c").unwrap();
        let second = ModuleNamespace::from_module_path("a::bc").unwrap();
        assert_ne!(first.symbol_prefix(), second.symbol_prefix());
    }

    /// REQ-CG-0018
    #[test]
    fn a_package_prefix_is_length_delimited_and_escapes_the_owner_and_the_slash() {
        let registry =
            ModuleNamespace::for_package("alias::frames", "acme-labs/wire", &["frames"]).unwrap();
        assert_eq!(registry.symbol_prefix(), "actus_mod_18_acme_2dlabs_2fwire_6_frames");
        assert_eq!(registry.module_path(), "alias::frames");

        let root = ModuleNamespace::for_package("math", "app", &["math"]).unwrap();
        assert_eq!(root.symbol_prefix(), "actus_mod_3_app_4_math");
        let underscored = ModuleNamespace::for_package("math", "app_main", &["math"]).unwrap();
        assert_eq!(underscored.symbol_prefix(), "actus_mod_10_app_5fmain_4_math");
        let library_root = ModuleNamespace::for_package("alias", "work/wire", &[]).unwrap();
        assert_eq!(library_root.symbol_prefix(), "actus_mod_11_work_2fwire");
    }

    /// REQ-CG-0018
    #[test]
    fn the_package_encoding_is_injective_on_tricky_identities() {
        let identities = [
            "work/wire",
            "work_2fwire",
            "work_5f2fwire",
            "a-b",
            "a_b",
            "a_2db",
            "a_5fb",
            "a_5f5fb",
            "app-main",
            "app_main",
        ];
        let mut prefixes = std::collections::BTreeSet::new();
        for identity in identities {
            let namespace = ModuleNamespace::for_package("m", identity, &[]).unwrap();
            assert!(
                prefixes.insert(namespace.symbol_prefix().to_owned()),
                "`{identity}` shares the prefix {}",
                namespace.symbol_prefix()
            );
        }
        assert_eq!(
            ModuleNamespace::for_package("m", "work_2fwire", &[]).unwrap().symbol_prefix(),
            "actus_mod_13_work_5f2fwire"
        );
    }

    /// REQ-CG-0018
    #[test]
    fn a_registry_package_never_shares_a_prefix_with_a_module_of_another_package() {
        let registry = ModuleNamespace::for_package("a", "work/wire", &[]).unwrap();
        let root_module = ModuleNamespace::for_package("wire", "work", &["wire"]).unwrap();
        let other_owner = ModuleNamespace::for_package("b", "home/wire", &[]).unwrap();
        assert_ne!(registry.symbol_prefix(), root_module.symbol_prefix());
        assert_ne!(registry.symbol_prefix(), other_owner.symbol_prefix());
        assert!(ModuleNamespace::for_package("e", "", &[]).is_err());
        assert!(ModuleNamespace::for_package("f", "9bad", &[]).is_err());
    }

    #[test]
    fn rejects_invalid_and_empty_module_paths() {
        for path in ["", "graphics:", "graphics::::math", "graphics/math", "9graphics"] {
            assert!(ModuleNamespace::from_module_path(path).is_err(), "accepted `{path}`");
        }
    }
}
