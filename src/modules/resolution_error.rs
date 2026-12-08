//! Why a module path does not resolve to source.

use std::fmt::{Display, Formatter};
use std::path::PathBuf;

#[derive(Debug)]
pub enum ModuleResolutionError {
    InvalidPath(String),
    /// A `std::` module was imported by a build without the standard library.
    StandardLibraryUnavailable(String),
    MissingFacade {
        module: String,
        expected: PathBuf,
    },
    /// A builtin module exists but is unavailable for the configured target.
    IncompatibleRuntime {
        module: String,
        expected: PathBuf,
    },
    AmbiguousModule {
        module: String,
        directory: PathBuf,
        file: PathBuf,
    },
    BypassesFacade {
        module: String,
        parent: String,
        facade: PathBuf,
    },
    /// An import names a child module directory that exists, but the facade
    /// of its parent does not open it, or opens it with `open unit` only
    /// (ADR-0110, ADR-0111, REQ-MOD-0017).
    UnopenedChild {
        module: String,
        parent: String,
        child: String,
        facade: PathBuf,
        unit_only: bool,
    },
    Io {
        path: PathBuf,
        message: String,
    },
    /// A test directory breaks the layout rules of ADR-0121; `path` is the
    /// directory or file that breaks them.
    TestLayout {
        path: PathBuf,
        message: String,
    },
}

impl Display for ModuleResolutionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath(path) => write!(formatter, "invalid module path `{path}`"),
            Self::StandardLibraryUnavailable(module) => write!(
                formatter,
                "module `{module}` is part of the standard library, which this build does not \
                 use; set `runtime = \"std\"` under `[build]` in Actus.toml"
            ),
            Self::MissingFacade { module, expected } => write!(
                formatter,
                "module `{module}` is missing its canonical facade `{}`",
                expected.display()
            ),
            Self::IncompatibleRuntime { module, expected } => write!(
                formatter,
                "builtin module `{module}` is incompatible with the configured target; facade `{}` is unavailable",
                expected.display()
            ),
            Self::AmbiguousModule { module, directory, file } => write!(
                formatter,
                "module `{module}` has both directory `{}` and file `{}` roots",
                directory.display(),
                file.display()
            ),
            Self::BypassesFacade { module, parent, facade } => write!(
                formatter,
                "module `{module}` bypasses parent facade `{}` for `{parent}`",
                facade.display()
            ),
            Self::UnopenedChild { module, parent, child, facade, unit_only } => {
                write!(
                    formatter,
                    "module `{module}` exists, but the facade `{}` of `{parent}` ",
                    facade.display()
                )?;
                if *unit_only {
                    write!(
                        formatter,
                        "opens it only for its own unit with `open unit {child};`; write \
                         `open {child};` in that facade to export it"
                    )
                } else {
                    write!(
                        formatter,
                        "does not open it, so `{parent}` does not export it; add `open {child};` \
                         to that facade"
                    )
                }
            }
            Self::TestLayout { path, message } => {
                write!(formatter, "invalid test layout at `{}`: {message}", path.display())
            }
            Self::Io { path, message } => {
                write!(formatter, "cannot inspect module path `{}`: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for ModuleResolutionError {}
