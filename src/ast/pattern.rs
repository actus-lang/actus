use crate::lexer::SourceSpan;

use super::decl::TypeName;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Pattern {
    Variant {
        enum_name: String,
        /// The enum type `enum_name` names, resolved by plan annotation
        /// (REQ-TYPE-0025).
        enum_type: Option<TypeName>,
        variant: String,
        payload: VariantPayload,
        span: SourceSpan,
    },
    Literal {
        value: LiteralPattern,
        span: SourceSpan,
    },
    Wildcard {
        span: SourceSpan,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VariantPayload {
    Unit,
    Positional(Vec<PatternBinding>),
    Named(Vec<NamedPattern>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PatternBinding {
    pub name: String,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedPattern {
    pub name: String,
    pub binding: PatternBinding,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiteralPattern {
    Integer(String),
    Bool(bool),
}

impl Pattern {
    /// The names that the pattern binds.
    pub fn binding_names(&self) -> impl Iterator<Item = &str> {
        let payload = match self {
            Self::Variant { payload, .. } => Some(payload),
            Self::Literal { .. } | Self::Wildcard { .. } => None,
        };
        let (positional, named) = match payload {
            Some(VariantPayload::Positional(bindings)) => (bindings.as_slice(), &[][..]),
            Some(VariantPayload::Named(fields)) => (&[][..], fields.as_slice()),
            Some(VariantPayload::Unit) | None => (&[][..], &[][..]),
        };
        let named = named.iter().map(|field| &field.binding);
        positional.iter().chain(named).map(|binding| binding.name.as_str())
    }
}
