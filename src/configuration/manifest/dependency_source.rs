//! Where a dependency of `Actus.toml` comes from (ADR-0139 rules R3, R4, R5).
//!
//! A dependency is a table. `package = "<owner>/<name>"` with a `version`
//! requirement names a registry package; `path` names a local package. The
//! key of the entry is the local name. A bare version string cannot name an
//! owner and is rejected.

use std::collections::BTreeMap;
use std::fmt::Formatter;

use serde::Deserialize;
use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};

use super::model::ActusManifest;
use super::registries::registry_base_url;
use crate::ast::Effect;
use crate::configuration::ConfigurationError;
use crate::packages::identity::VersionConstraint;
use crate::packages::identity::{PackageName, is_module_name};

/// What the manifest says about a bare version string.
pub(super) const BARE_DEPENDENCY_MESSAGE: &str = "a dependency is a table and a bare version string cannot name an owner; write `<name> = { package = \"<owner>/<name>\", version = \"<requirement>\" }` or `<name> = { path = \"<directory>\" }`";

/// A dependency as written in the manifest, before it is checked.
///
/// REQ-PKG-0009
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DependencySpec(pub(crate) DependencyTable);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DependencyTable {
    pub(crate) path: Option<String>,
    pub(crate) version: Option<String>,
    pub(crate) package: Option<String>,
    pub(crate) registry: Option<String>,
    pub(crate) effects: Option<Vec<String>>,
}

impl<'de> Deserialize<'de> for DependencySpec {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SpecVisitor;
        impl<'de> Visitor<'de> for SpecVisitor {
            type Value = DependencySpec;

            fn expecting(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a dependency table")
            }

            fn visit_str<E: serde::de::Error>(self, _text: &str) -> Result<Self::Value, E> {
                Err(E::custom(BARE_DEPENDENCY_MESSAGE))
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                DependencyTable::deserialize(MapAccessDeserializer::new(map)).map(DependencySpec)
            }
        }
        deserializer.deserialize_any(SpecVisitor)
    }
}

/// A dependency, checked: a registry package or a local package.
#[derive(Clone, Debug)]
pub(crate) enum DependencySource {
    Registry(RegistryDependency),
    Path { path: String, version: Option<String> },
}

/// A dependency on a package of a registry.
#[derive(Clone, Debug)]
pub(crate) struct RegistryDependency {
    pub(crate) package: PackageName,
    pub(crate) requirement: VersionConstraint,
    /// The requirement as written in the manifest.
    pub(crate) requirement_text: String,
    /// The `[registries]` name, or `None` for the default registry.
    #[allow(dead_code)] // the name is kept for messages; the URL below is what is read
    pub(crate) registry: Option<String>,
    pub(crate) registry_url: String,
    /// The effects the manifest allows the package to perform.
    pub(crate) effects: Vec<Effect>,
    /// The manifest has an `effects` list, even an empty one: only the listed
    /// effects are allowed (ADR-0139 rule R15).
    pub(crate) has_effect_list: bool,
}

/// Checks every dependency of the manifest and returns it by local name.
///
/// REQ-PKG-0008, REQ-PKG-0009, REQ-PKG-0010
pub(crate) fn dependency_sources(
    manifest: &ActusManifest,
) -> Result<BTreeMap<String, DependencySource>, ConfigurationError> {
    let mut sources = BTreeMap::new();
    for (local_name, DependencySpec(table)) in &manifest.dependencies {
        let source =
            check_dependency(local_name, table, &manifest.registries).map_err(|reason| {
                ConfigurationError::new(format!("dependency `{local_name}`: {reason}"))
            })?;
        sources.insert(local_name.clone(), source);
    }
    Ok(sources)
}

fn check_dependency(
    local_name: &str,
    table: &DependencyTable,
    registries: &BTreeMap<String, String>,
) -> Result<DependencySource, String> {
    match (&table.package, &table.path) {
        (Some(_), Some(_)) => Err("`package` and `path` are mutually exclusive".to_owned()),
        (Some(package), None) => check_registry_dependency(local_name, package, table, registries),
        (None, Some(path)) => check_path_dependency(local_name, path, table),
        (None, None) => Err("it needs `package` and `version`, or `path`".to_owned()),
    }
}

/// The key of a path dependency names the package as a whole, so it is a name
/// the program imports, as for a registry dependency.
///
/// REQ-PKG-0070
fn check_path_dependency(
    local_name: &str,
    path: &str,
    table: &DependencyTable,
) -> Result<DependencySource, String> {
    if !is_module_name(local_name) {
        return Err(format!(
            "`{local_name}` is the name the program imports and must be a valid module name"
        ));
    }
    if table.registry.is_some() || table.effects.is_some() {
        return Err("`registry` and `effects` belong to a `package` dependency".to_owned());
    }
    Ok(DependencySource::Path { path: path.to_owned(), version: table.version.clone() })
}

fn check_registry_dependency(
    local_name: &str,
    package: &str,
    table: &DependencyTable,
    registries: &BTreeMap<String, String>,
) -> Result<DependencySource, String> {
    if !is_module_name(local_name) {
        return Err(format!(
            "`{local_name}` is the name the program imports and must be a valid module name"
        ));
    }
    let package = PackageName::parse(package)?;
    let Some(text) = &table.version else {
        return Err(format!("`package = \"{package}\"` needs a `version` requirement"));
    };
    let requirement = VersionConstraint::parse(text)
        .map_err(|error| format!("invalid version requirement `{text}`: {error}"))?;
    let registry_url = registry_base_url(registries, table.registry.as_deref())?;
    let effects = check_effects(table.effects.as_deref().unwrap_or_default())?;
    Ok(DependencySource::Registry(RegistryDependency {
        package,
        requirement,
        requirement_text: text.clone(),
        registry: table.registry.clone(),
        registry_url,
        effects,
        has_effect_list: table.effects.is_some(),
    }))
}

/// Every name of `effects` must be in the closed effect vocabulary of ADR-0091.
///
/// REQ-PKG-0011
fn check_effects(names: &[String]) -> Result<Vec<Effect>, String> {
    names
        .iter()
        .map(|name| {
            Effect::parse(name).ok_or_else(|| {
                let known = Effect::ALL.map(Effect::name).join("`, `");
                format!("unknown effect `{name}`; the effects are `{known}`")
            })
        })
        .collect()
}
