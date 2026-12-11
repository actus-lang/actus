use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::ast::Program;

use super::super::resolver::{ModuleResolver, ResolvedModule};
use super::identity::ModuleNamespace;
use super::types::{ModuleError, ModuleExports};
use super::visibility::validate_exported_signatures;
use crate::session::read_source_file;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleIdentity {
    namespace: ModuleNamespace,
    package: String,
    module_path: String,
    /// How many leading segments of `module_path` are the key an importer gave
    /// the dependency that holds the module (REQ-PKG-0070).
    dependency_key_segments: usize,
    source_key: String,
}

impl ModuleIdentity {
    pub fn namespace(&self) -> &ModuleNamespace {
        &self.namespace
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn module_path(&self) -> &str {
        &self.module_path
    }

    pub fn dependency_key_segments(&self) -> usize {
        self.dependency_key_segments
    }

    pub fn source_key(&self) -> &str {
        &self.source_key
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModuleSourceKind {
    Facade,
    Sibling { name: String },
    ChildFacade { module_path: String },
    ChildSibling { module_path: String, name: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleSource {
    path: PathBuf,
    kind: ModuleSourceKind,
    program: Program,
    fingerprint: String,
}

impl ModuleSource {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kind(&self) -> &ModuleSourceKind {
        &self.kind
    }

    pub fn program(&self) -> &Program {
        &self.program
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleUnit {
    identity: ModuleIdentity,
    facade: PathBuf,
    sources: Vec<ModuleSource>,
    implementation: Program,
    exports: ModuleExports,
}

impl ModuleUnit {
    pub fn identity(&self) -> &ModuleIdentity {
        &self.identity
    }

    pub fn facade(&self) -> &Path {
        &self.facade
    }

    pub fn sources(&self) -> &[ModuleSource] {
        &self.sources
    }

    pub fn implementation(&self) -> &Program {
        &self.implementation
    }

    pub fn exports(&self) -> &ModuleExports {
        &self.exports
    }

    pub(crate) fn annotate_types(&mut self, registry: &super::registry::DeclarationRegistry) {
        registry.annotate_program_headers(self.identity.module_path(), &mut self.implementation);
        for source in &mut self.sources {
            registry.annotate_program_headers(self.identity.module_path(), &mut source.program);
        }
    }

    /// Replaces this unit's programs with the session's annotated revision.
    pub(crate) fn replace_with_annotated(&mut self, annotated: &crate::session::AnnotatedUnit) {
        assert_eq!(
            self.sources.len(),
            annotated.sources.len(),
            "internal compiler error: annotated unit `{}` has a different source count",
            self.identity.module_path()
        );
        self.implementation.clone_from(&annotated.implementation);
        for (source, program) in self.sources.iter_mut().zip(&annotated.sources) {
            source.program.clone_from(program);
        }
    }
}

pub fn load_module_unit(
    resolver: &ModuleResolver,
    module_path: &str,
) -> Result<ModuleUnit, ModuleError> {
    load_module_unit_with_overlays(resolver, module_path, &HashMap::new())
}

pub fn load_module_unit_with_overlays(
    resolver: &ModuleResolver,
    module_path: &str,
    overlays: &HashMap<PathBuf, String>,
) -> Result<ModuleUnit, ModuleError> {
    let resolved =
        resolver.resolve_for_aggregation(module_path).map_err(ModuleError::Resolution)?;
    let mut implementation =
        super::parsing::parse_module_with_overlays(resolver, module_path, overlays)?;
    let exports = super::exports::exports_module_with_overlays(resolver, module_path, overlays)?;
    let sources = load_sources(resolver, &resolved, overlays)?;
    let tree = super::scope::ModuleTree::from_sources(module_path, &sources);
    super::scope::bind_internal_imports(&tree, &mut implementation)?;
    let friends = std::collections::BTreeSet::new();
    let context = super::scope::ImportContext {
        importer: module_path,
        resolver,
        overlays,
        report_path: resolved.facade(),
        friends: &friends,
    };
    super::scope::bind_child_imports(
        &mut implementation,
        |path| super::declarations::qualify_import_path(module_path, path),
        &context,
    )?;
    let source_key = sources
        .iter()
        .map(|source| format!("{}@{}", normalize(source.path()), source.fingerprint))
        .collect::<Vec<_>>()
        .join("|");
    let namespace = resolver.module_namespace(module_path).map_err(ModuleError::Resolution)?;
    let unit = ModuleUnit {
        identity: ModuleIdentity {
            package: resolver.module_package_identity(module_path),
            namespace,
            module_path: module_path.to_owned(),
            dependency_key_segments: resolver.dependency_key_segments(module_path),
            source_key,
        },
        facade: resolved.facade().to_owned(),
        sources,
        implementation,
        exports,
    };
    validate_exported_signatures(&unit)?;
    Ok(unit)
}

fn load_sources(
    resolver: &ModuleResolver,
    resolved: &ResolvedModule,
    overlays: &HashMap<PathBuf, String>,
) -> Result<Vec<ModuleSource>, ModuleError> {
    let mut sources = Vec::new();
    load_module_sources(resolver, resolved, overlays, &mut sources, false)?;
    for child in resolved.children() {
        let child = resolver
            .resolve_child(
                resolved.module_path(),
                child.module_path().rsplit("::").next().unwrap_or_default(),
            )
            .map_err(ModuleError::Resolution)?;
        load_child_sources(resolver, &child, overlays, &mut sources)?;
    }
    Ok(sources)
}

fn load_module_sources(
    resolver: &ModuleResolver,
    resolved: &ResolvedModule,
    overlays: &HashMap<PathBuf, String>,
    sources: &mut Vec<ModuleSource>,
    child: bool,
) -> Result<(), ModuleError> {
    let facade_kind = if child {
        ModuleSourceKind::ChildFacade { module_path: resolved.module_path().to_owned() }
    } else {
        ModuleSourceKind::Facade
    };
    sources.push(load_source(resolver, resolved.facade(), facade_kind, overlays)?);
    for sibling in resolved.siblings() {
        let name = sibling.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let kind = if child {
            ModuleSourceKind::ChildSibling {
                module_path: resolved.module_path().to_owned(),
                name: name.to_owned(),
            }
        } else {
            ModuleSourceKind::Sibling { name: name.to_owned() }
        };
        sources.push(load_source(resolver, sibling, kind, overlays)?);
    }
    Ok(())
}

fn load_child_sources(
    resolver: &ModuleResolver,
    resolved: &ResolvedModule,
    overlays: &HashMap<PathBuf, String>,
    sources: &mut Vec<ModuleSource>,
) -> Result<(), ModuleError> {
    load_module_sources(resolver, resolved, overlays, sources, true)?;
    for child in resolved.children() {
        let child_path = child.module_path().rsplit("::").next().unwrap_or_default();
        let nested = resolver
            .resolve_child(resolved.module_path(), child_path)
            .map_err(ModuleError::Resolution)?;
        load_child_sources(resolver, &nested, overlays, sources)?;
    }
    Ok(())
}

fn load_source(
    resolver: &ModuleResolver,
    path: &Path,
    kind: ModuleSourceKind,
    overlays: &HashMap<PathBuf, String>,
) -> Result<ModuleSource, ModuleError> {
    let source = overlays.get(path).cloned().map(Ok).unwrap_or_else(|| {
        read_source_file(resolver.session(), path).map_err(|error| ModuleError::Read {
            path: path.to_owned(),
            message: error.to_string(),
        })
    })?;
    let program = crate::session::parse_source(resolver.session(), path, &source)
        .program()
        .map_err(|error| ModuleError::frontend(path, error))?;
    Ok(ModuleSource {
        path: path.to_owned(),
        kind,
        program,
        fingerprint: source_fingerprint(&source),
    })
}

fn source_fingerprint(source: &str) -> String {
    let mut first = 0xcbf29ce484222325u64;
    let mut second = 0x9e3779b185ebca87u64;
    for byte in source.as_bytes() {
        first = (first ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        second = (second ^ u64::from(*byte).rotate_left(13)).wrapping_mul(0x517cc1b727220a95);
    }
    format!("{first:016x}{second:016x}")
}

fn normalize(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}
