//! An import that names nothing that can take part in an action
//! (ADR-0110, 2026-12-08).
//!
//! An import introduces participants by name: its path reaches a module, the
//! place where declarations live, and its selection picks the declarations
//! that take part. A path segment that is not a module, and a selected name
//! that the module does not export, name nothing; the failure says what the
//! source most likely meant.

use std::fmt::{Display, Formatter};
use std::path::PathBuf;

use crate::lexer::SourceSpan;

/// An import path or selection that names nothing that can take part.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportTargetFailure {
    /// The module in which `name` was looked up, as the import spells it.
    pub module: String,
    /// The path segment or the selected name.
    pub name: String,
    pub cause: ImportTargetCause,
    /// The file that holds the import; empty for the root program, whose
    /// path the caller knows.
    pub path: PathBuf,
    pub span: SourceSpan,
}

/// What the name of an [`ImportTargetFailure`] is, or why it names nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportTargetCause {
    /// A path segment names a declaration that `module` exports, such as a
    /// verb; `kind` is its kind in words (REQ-MOD-0015).
    Declaration { kind: &'static str },
    /// A path segment names a file of `module` (REQ-MOD-0015).
    FileOfModule,
    /// A path segment names no child module, file or exported declaration of
    /// `module` (REQ-MOD-0016).
    NoMember,
    /// A selection names a declaration that `module` does not export, with the
    /// one close exported name when there is one (REQ-MOD-0018).
    NotExported { suggestion: Option<String> },
    /// A selection names one declaration twice (REQ-MOD-0019).
    SelectedTwice,
}

impl Display for ImportTargetFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let (module, name) = (&self.module, &self.name);
        match &self.cause {
            ImportTargetCause::Declaration { kind } => {
                let use_word = if kind.ends_with("verb") { "call" } else { "write" };
                let article = if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
                write!(
                    formatter,
                    "`{name}` is {article} {kind} that `{module}` exports, not a module: an import path \
                     names only modules; select it with `import {{ {module} {{ {name} }} }};` or \
                     {use_word} `{module}::{name}`"
                )
            }
            ImportTargetCause::FileOfModule => write!(
                formatter,
                "`{name}` is a file of module `{module}`, not a module: its declarations belong \
                 to `{module}`; import `{module}`"
            ),
            ImportTargetCause::NoMember => {
                write!(formatter, "module `{module}` has no child module or declaration `{name}`")
            }
            ImportTargetCause::NotExported { suggestion } => {
                write!(formatter, "`{module}` exports no declaration `{name}`")?;
                match suggestion {
                    Some(close) => write!(formatter, "; did you mean `{close}`?"),
                    None => Ok(()),
                }
            }
            ImportTargetCause::SelectedTwice => {
                write!(formatter, "`{name}` is selected twice from `{module}`")
            }
        }
    }
}
