//! The source spelling of the string a `meta` attribute is written with.
//!
//! The syntax tree keeps only the decoded value of `must_use("...")` and
//! `target("...")`, so the formatter takes the spelling from the tokens of the
//! source and matches it by attribute name and decoded value, in source order.

use crate::ast::MetaAttribute;
use crate::lexer::{TokenKind, scan};

use super::{Formatter, meta_name};

/// The `(attribute name, decoded value, source spelling)` of each such string.
#[derive(Default)]
pub(super) struct MetaSpellings(Vec<(String, String, String)>);

impl MetaSpellings {
    pub(super) fn from_source(source: &str) -> Self {
        let (tokens, _) = scan(source);
        let mut spellings = Vec::new();
        for window in tokens.windows(4) {
            if let [meta, name, open, string] = window
                && meta.kind == TokenKind::Meta
                && let TokenKind::Identifier(name) = &name.kind
                && open.kind == TokenKind::LeftParen
                && let TokenKind::StringLiteral(value) = &string.kind
                && let Some(spelling) = source.get(string.span.start..string.span.end)
            {
                spellings.push((name.clone(), value.clone(), spelling.to_owned()));
            }
        }
        Self(spellings)
    }

    fn take(&mut self, name: &str, value: &str) -> Option<String> {
        let index = self.0.iter().position(|(n, v, _)| n == name && v == value)?;
        Some(self.0.remove(index).2)
    }
}

impl Formatter<'_> {
    /// The text of a `meta` attribute after `meta `. A `must_use` or `target`
    /// string is written as it is written in the source (REQ-LEX-0007); every
    /// other attribute, and a string whose spelling is not known, is written in
    /// the canonical spelling.
    pub(super) fn meta_text(&mut self, attribute: &MetaAttribute) -> String {
        let (name, value) = match attribute {
            MetaAttribute::MustUse(reason) => ("must_use", reason),
            MetaAttribute::Target(selector) => ("target", selector),
            _ => return meta_name(attribute),
        };
        match self.meta_spellings.take(name, value) {
            Some(spelling) => format!("{name}({spelling})"),
            None => meta_name(attribute),
        }
    }
}
