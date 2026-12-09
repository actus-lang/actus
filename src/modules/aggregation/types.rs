use std::fmt::{Display, Formatter};
use std::path::PathBuf;

use crate::lexer::{LexError, SourceSpan};
use crate::parser::ParseError;

use super::super::resolver::ModuleResolutionError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleLocation {
    pub path: PathBuf,
    pub span: SourceSpan,
}

#[derive(Debug)]
pub enum ModuleError {
    Resolution(ModuleResolutionError),
    UnknownSiblingModule {
        module: String,
        sibling: String,
        facade: PathBuf,
    },
    ConfigurationImport {
        module: String,
        /// The module the import names.
        imported: String,
        path: PathBuf,
        span: SourceSpan,
    },
    ConfigurationRuntimeDeclaration {
        module: String,
        path: PathBuf,
        kind: String,
        span: SourceSpan,
    },
    Read {
        path: PathBuf,
        message: String,
    },
    Lex {
        path: PathBuf,
        errors: Vec<LexError>,
    },
    Parse {
        path: PathBuf,
        error: Box<ParseError>,
    },
    DuplicateDeclaration(Box<DuplicateDeclaration>),
    /// A `meta test` verb in a production source file (ADR-0121).
    /// `tests_directory` is where the module's tests belong; the root unit has
    /// none.
    TestVerbInProduction {
        path: PathBuf,
        span: SourceSpan,
        verb: String,
        tests_directory: Option<PathBuf>,
    },
    SymbolCollision {
        symbol: String,
        first_module: String,
        second_module: String,
    },
    ImportBindingCollision {
        binding: String,
        first: SourceSpan,
        second: SourceSpan,
    },
    PrivateDeclarationAccess {
        module: String,
        symbol: String,
        facade: PathBuf,
        span: SourceSpan,
        cause: Box<PrivateCause>,
    },
    /// One facade opens a name both publicly and for its unit (ADR-0111).
    ConflictingOpening {
        module: String,
        name: String,
        facade: PathBuf,
        span: SourceSpan,
    },
    OutOfScopeReference(Box<OutOfScopeReference>),
    /// An import path segment or selected name that names nothing that can
    /// take part (ADR-0110, 2026-12-08).
    ImportTarget(Box<super::import_target::ImportTargetFailure>),
    Semantic(Box<crate::semantic::SemanticError>),
}

/// Why a declaration is not exported by the facade chain of its module
/// (ADR-0018, ADR-0111).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PrivateCause {
    /// The declaration is not marked `open`.
    NotOpen,
    /// The declaration is `open`, but `facade` opens `entry` with
    /// `open unit entry;`, so it reaches the unit only.
    UnitOnly { entry: String, facade: PathBuf },
    /// The declaration is `open`, but `facade` does not open `entry` at all.
    NotOpened { entry: String, facade: PathBuf },
}

/// A reference to a declaration outside its module's scope (ADR-0110).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutOfScopeReference {
    pub module: String,
    pub symbol: String,
    pub reason: ScopeViolation,
    pub path: PathBuf,
    pub span: SourceSpan,
}

/// Why a spelling does not name a declaration in its module's scope
/// (ADR-0110).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScopeViolation {
    /// Declared by a module that is neither the referencing module, one of
    /// its ancestors, nor one of its opened children.
    NotInScope { declared_in: String },
    /// Declared by a child module that does not export it.
    PrivateToChild { declared_in: String },
    /// Brought in by an import of another module; imports are not inherited.
    ImportNotInherited { imported_by: String, imported: String },
    /// Exported by a unit that this module imports without `open` or a
    /// selection; a plain import binds the namespace `binding` only.
    PlainImportOpensNothing { binding: String, module: String },
    /// Qualified by a binding of a module of the unit that does not declare it.
    NotDeclared { module: String },
    /// Reached through an import of another unit's child module that does
    /// not export it.
    NotExported { module: String },
    /// An unqualified spelling that more than one declaration can answer: the
    /// modules that offer them, the module itself included (ADR-0141).
    AmbiguousName { candidates: Vec<String> },
}

#[derive(Debug)]
pub struct DuplicateDeclaration {
    pub kind: String,
    pub name: String,
    pub first: ModuleLocation,
    pub second: ModuleLocation,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportedSymbol {
    pub kind: String,
    pub name: String,
    pub source: PathBuf,
    pub target: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleExports {
    pub symbols: Vec<ExportedSymbol>,
}

impl ModuleExports {
    pub fn contains(&self, kind: &str, name: &str) -> bool {
        self.symbols.iter().any(|symbol| symbol.kind == kind && symbol.name == name)
    }
}

impl Display for ModuleError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Resolution(error) => Display::fmt(error, formatter),
            Self::UnknownSiblingModule { module, sibling, facade } => write!(
                formatter,
                "module `{module}` facade `{}` references unknown sibling `{sibling}.act`",
                facade.display()
            ),
            Self::ConfigurationImport { module, imported, .. } => {
                write!(formatter, "configuration module `{module}` cannot import `{imported}`")
            }
            Self::ConfigurationRuntimeDeclaration { module, path, kind, .. } => write!(
                formatter,
                "configuration module `{module}` cannot contain runtime declaration `{kind}` in `{}`",
                path.display()
            ),
            Self::Read { path, message } => write_read_error(formatter, path, message),
            Self::Lex { path, errors } => write_lex_error(formatter, path, errors.len()),
            Self::Parse { path, .. } => write_parse_error(formatter, path),
            Self::DuplicateDeclaration(diagnostic) => write!(
                formatter,
                "duplicate {} declaration `{}` in `{}` and `{}`",
                diagnostic.kind,
                diagnostic.name,
                diagnostic.first.path.display(),
                diagnostic.second.path.display()
            ),
            Self::TestVerbInProduction { .. } => write_test_verb_in_production(formatter, self),
            Self::SymbolCollision { symbol, first_module, second_module } => write!(
                formatter,
                "{symbol} would collide between modules `{first_module}` and `{second_module}`"
            ),
            Self::ImportBindingCollision { binding, .. } => {
                write_import_binding_error(formatter, binding)
            }
            Self::PrivateDeclarationAccess { module, symbol, facade, .. } => {
                write_private_access(formatter, module, symbol, facade)
            }
            Self::ConflictingOpening { module, name, .. } => {
                write_conflict(formatter, module, name)
            }
            Self::OutOfScopeReference(violation) => Display::fmt(violation, formatter),
            Self::ImportTarget(failure) => Display::fmt(failure, formatter),
            Self::Semantic(error) => write!(
                formatter,
                "module semantic error at {}..{}",
                error.span.start, error.span.end
            ),
        }
    }
}

impl std::error::Error for ModuleError {}

impl Display for OutOfScopeReference {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write_scope_violation(formatter, &self.module, &self.symbol, &self.reason)
    }
}

impl ModuleError {
    pub(crate) fn frontend(path: &std::path::Path, error: crate::session::FrontendError) -> Self {
        match error {
            crate::session::FrontendError::Lex(errors) => {
                Self::Lex { path: path.to_owned(), errors }
            }
            crate::session::FrontendError::Parse(error) => {
                Self::Parse { path: path.to_owned(), error: Box::new(error) }
            }
        }
    }
}

fn write_test_verb_in_production(
    formatter: &mut Formatter<'_>,
    error: &ModuleError,
) -> std::fmt::Result {
    let ModuleError::TestVerbInProduction { path, verb, tests_directory, .. } = error else {
        unreachable!("test verb display received another module error")
    };
    write!(formatter, "`meta test` verb `{verb}` is in production source `{}`; ", path.display())?;
    match tests_directory {
        Some(directory) => write!(formatter, "move it to a file in `{}`", directory.display()),
        None => write!(
            formatter,
            "the root unit has no tests directory: move its logic into a module and test it \
             there, or test it from `tests/` through what it opens"
        ),
    }
}

#[allow(clippy::ptr_arg)]
fn write_read_error(
    formatter: &mut Formatter<'_>,
    path: &PathBuf,
    message: &str,
) -> std::fmt::Result {
    write!(formatter, "cannot read module source `{}`: {message}", path.display())
}

#[allow(clippy::ptr_arg)]
fn write_lex_error(
    formatter: &mut Formatter<'_>,
    path: &PathBuf,
    count: usize,
) -> std::fmt::Result {
    write!(formatter, "cannot lex module source `{}` ({count} errors)", path.display())
}

#[allow(clippy::ptr_arg)]
fn write_parse_error(formatter: &mut Formatter<'_>, path: &PathBuf) -> std::fmt::Result {
    write!(formatter, "cannot parse module source `{}`", path.display())
}

fn write_import_binding_error(formatter: &mut Formatter<'_>, binding: &str) -> std::fmt::Result {
    write!(formatter, "import binding `{binding}` is declared more than once")
}

fn write_private_access(
    formatter: &mut Formatter<'_>,
    module: &str,
    symbol: &str,
    facade: &std::path::Path,
) -> std::fmt::Result {
    write!(
        formatter,
        "private declaration `{symbol}` from module `{module}` is not exported by facade `{}`",
        facade.display()
    )
}

fn write_conflict(formatter: &mut Formatter<'_>, module: &str, name: &str) -> std::fmt::Result {
    write!(
        formatter,
        "facade of module `{module}` opens `{name}` both with `open {name};` and `open unit {name};`; keep one"
    )
}

fn write_scope_violation(
    formatter: &mut Formatter<'_>,
    module: &str,
    symbol: &str,
    reason: &ScopeViolation,
) -> std::fmt::Result {
    match reason {
        ScopeViolation::NotInScope { declared_in } => write!(
            formatter,
            "`{symbol}` is declared in module `{declared_in}`, which is not in scope of module `{module}`; add `import {{ open {declared_in} }}` to a file of `{module}`"
        ),
        ScopeViolation::PrivateToChild { declared_in } => write!(
            formatter,
            "`{symbol}` is private to child module `{declared_in}`; declare it `open` and open its file in the `{declared_in}` facade to use it from `{module}`"
        ),
        ScopeViolation::NotDeclared { module: declaring } => write!(
            formatter,
            "`{symbol}` names no declaration of module `{declaring}` or its children; qualify it with the module that declares it in `{module}`"
        ),
        ScopeViolation::NotExported { module: child } => write!(
            formatter,
            "`{symbol}` is not exported by module `{child}`, which `{module}` imports; only the declarations its facade opens are reachable"
        ),
        ScopeViolation::PlainImportOpensNothing { binding, module: imported } => write!(
            formatter,
            "`{symbol}` is exported by module `{imported}`, which module `{module}` imports without `open`; a plain import binds only the namespace `{binding}`, so write `{binding}::{symbol}` or import it with `import {{ open {imported} }}`"
        ),
        ScopeViolation::AmbiguousName { candidates } => {
            let offered = candidates
                .iter()
                .map(|candidate| match candidate.as_str() {
                    "<root>" => "the program".to_owned(),
                    other => format!("`{other}`"),
                })
                .collect::<Vec<_>>()
                .join(" and ");
            let place = match module {
                "<root>" => "the program".to_owned(),
                other => format!("module `{other}`"),
            };
            let qualified = candidates
                .iter()
                .filter(|candidate| candidate.as_str() != module)
                .map(|candidate| {
                    format!("`{}::{symbol}`", candidate.rsplit("::").next().unwrap_or(candidate))
                })
                .collect::<Vec<_>>()
                .join(" or ");
            write!(
                formatter,
                "`{symbol}` is ambiguous in {place}: it names the declarations of {offered}; write {qualified} for the one you mean, because an unqualified name must name one declaration"
            )
        }
        ScopeViolation::ImportNotInherited { imported_by, imported } => write!(
            formatter,
            "`{symbol}` is imported by module `{imported_by}`, not by `{module}`; imports are not inherited, so add the import to a file of `{module}`: `import {{ {imported} }}` and qualify the name with `{binding}::`, or `import {{ open {imported} }}`",
            binding = imported.rsplit("::").next().unwrap_or(imported)
        ),
    }
}
