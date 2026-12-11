use crate::ast::MetaAttribute;
use crate::lexer::SourceSpan;
use crate::parser::{ParseError, ParseErrorCode, ParseErrorKind, Parser};

/// An attribute by its name, and whether an attribute is that one.
type NamedAttribute = (&'static str, fn(&MetaAttribute) -> bool);

/// The attributes that a declaration has at most once.
const WRITTEN_ONCE: [NamedAttribute; 7] = [
    ("test", |attribute| matches!(attribute, MetaAttribute::Test)),
    ("must_use", |attribute| matches!(attribute, MetaAttribute::MustUse(_))),
    ("volatile", |attribute| matches!(attribute, MetaAttribute::Volatile)),
    ("zero_on_drop", |attribute| matches!(attribute, MetaAttribute::ZeroOnDrop)),
    ("copy", |attribute| matches!(attribute, MetaAttribute::Copy)),
    ("stack_limit", |attribute| matches!(attribute, MetaAttribute::StackLimit(_))),
    ("intrinsic", |attribute| matches!(attribute, MetaAttribute::Intrinsic(_))),
];

impl Parser {
    pub(in crate::parser) fn reject_duplicate_basic_metadata(
        &self,
        metadata: &[MetaAttribute],
    ) -> Result<(), ParseError> {
        let written_twice = |(name, is): &NamedAttribute| {
            metadata.iter().filter(|attribute| is(attribute)).nth(1).map(|_| *name)
        };
        let duplicate = WRITTEN_ONCE
            .iter()
            .find_map(written_twice)
            .or_else(|| duplicate_repr_metadata(metadata));
        let Some(name) = duplicate else { return Ok(()) };
        Err(ParseError {
            code: ParseErrorCode::DuplicateMetadata,
            kind: ParseErrorKind::DuplicateMetadata { name: name.to_owned() },
            span: self.peek().map(|token| token.span).unwrap_or(SourceSpan::new(0, 0)),
        })
    }
}

fn duplicate_repr_metadata(metadata: &[MetaAttribute]) -> Option<&'static str> {
    let mut repr = crate::ast::Repr::new(false, false);
    for attribute in metadata {
        let MetaAttribute::Repr(current) = attribute else { continue };
        if (current.is_c() && repr.is_c())
            || (current.is_packed() && repr.is_packed())
            || (current.is_transparent() && repr.is_transparent())
            || (current.alignment().is_some() && repr.alignment().is_some())
        {
            return Some("repr");
        }
        repr = repr.combine(*current);
    }
    None
}
