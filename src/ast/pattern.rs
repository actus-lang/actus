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
