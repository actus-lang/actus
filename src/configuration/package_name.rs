//! The full name of a registry package and the local name of a dependency
//! (ADR-0139 rules R3 and R4).
//!
//! A registry package is `<owner>/<name>`. The key of a dependency in
//! `Actus.toml` is its local name, the name the program imports; the owner
//! never appears in Actus source.

use std::fmt::{Display, Formatter};

/// The longest `<name>`.
const MAXIMUM_NAME_LENGTH: usize = 64;
/// The longest `<owner>`, as long as a GitHub user or organisation name.
const MAXIMUM_OWNER_LENGTH: usize = 39;
/// The owner no manifest may name.
const RESERVED_OWNER: &str = "actus";
/// The package names no manifest may name.
const RESERVED_NAMES: [&str; 2] = ["std", "core"];

/// The full name `<owner>/<name>` of a registry package.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PackageName {
    owner: String,
    name: String,
}

impl PackageName {
    /// Reads `<owner>/<name>`. The owner follows the rule of a GitHub user
    /// name: lower case ASCII letters, digits and `-`, not starting or ending
    /// with `-`, no two `-` in a row, at most 39 characters. The name is
    /// lower case ASCII letters, digits and `_`, starts with a letter and has
    /// at most 64 characters. The owner `actus` and the names `std` and
    /// `core` are reserved.
    ///
    /// REQ-PKG-0006, REQ-PKG-0007
    pub fn parse(text: &str) -> Result<Self, String> {
        let Some((owner, name)) = text.split_once('/') else {
            return Err(format!("`{text}` is not a package name of the form `<owner>/<name>`"));
        };
        check_owner(owner, text)?;
        check_name(name, text)?;
        if owner == RESERVED_OWNER {
            return Err(format!("the owner `{RESERVED_OWNER}` of `{text}` is reserved"));
        }
        if RESERVED_NAMES.contains(&name) {
            return Err(format!("the package name `{name}` of `{text}` is reserved"));
        }
        Ok(Self { owner: owner.to_owned(), name: name.to_owned() })
    }
}

impl PackageName {
    /// The GitHub user or organisation that owns the package.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The name of the package under its owner.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Display for PackageName {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.owner, self.name)
    }
}

/// The `<owner>` of a package name.
///
/// REQ-PKG-0006
fn check_owner(owner: &str, text: &str) -> Result<(), String> {
    let characters_are_valid =
        owner.chars().all(|next| next.is_ascii_lowercase() || next.is_ascii_digit() || next == '-');
    if !owner.is_empty()
        && characters_are_valid
        && !owner.starts_with('-')
        && !owner.ends_with('-')
        && !owner.contains("--")
        && owner.len() <= MAXIMUM_OWNER_LENGTH
    {
        return Ok(());
    }
    Err(format!(
        "the owner `{owner}` of `{text}` must be lower case ASCII letters, digits and `-`, must not start or end with `-` or hold two `-` in a row, and have at most {MAXIMUM_OWNER_LENGTH} characters"
    ))
}

/// The `<name>` of a package name.
///
/// REQ-PKG-0006
fn check_name(name: &str, text: &str) -> Result<(), String> {
    let mut characters = name.chars();
    let starts_with_letter = characters.next().is_some_and(|first| first.is_ascii_lowercase());
    let rest_is_valid =
        characters.all(|next| next.is_ascii_lowercase() || next.is_ascii_digit() || next == '_');
    if starts_with_letter && rest_is_valid && name.len() <= MAXIMUM_NAME_LENGTH {
        return Ok(());
    }
    Err(format!(
        "the name `{name}` of `{text}` must be lower case ASCII letters, digits and `_`, start with a letter and have at most {MAXIMUM_NAME_LENGTH} characters"
    ))
}

/// Whether `key` can be the local name of a registry dependency: one
/// identifier that is not a keyword, the name a program imports.
///
/// REQ-PKG-0008
pub(crate) fn is_module_name(key: &str) -> bool {
    use crate::lexer::{TokenKind, scan};
    let (tokens, errors) = scan(key);
    errors.is_empty()
        && matches!(
            tokens.as_slice(),
            [name, end]
                if matches!(&name.kind, TokenKind::Identifier(text) if text == key)
                    && matches!(end.kind, TokenKind::Eof)
        )
}
