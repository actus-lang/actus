use crate::ast::{LimitlessScope, MetaAttribute, Program, TopLevelDecl, VerbContract};
use crate::lexer::SourceSpan;
use crate::target::TargetSpec;

/// A named top-level declaration with its target activity and contract.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeclarationFact {
    pub name: String,
    /// False when a `target` attribute excludes the declaration from the
    /// analyzed target.
    pub active: bool,
    /// The scope of a `limitless` waiver covering the declaration, if any.
    pub limitless: Option<LimitlessScope>,
    pub contract: Option<VerbContract>,
    pub span: SourceSpan,
}

struct DeclarationParts<'a> {
    name: &'a str,
    span: SourceSpan,
    metadata: &'a [MetaAttribute],
    contract: Option<&'a VerbContract>,
}

pub(super) fn declaration_facts(program: &Program, target: &TargetSpec) -> Vec<DeclarationFact> {
    program
        .declarations
        .iter()
        .filter_map(declaration_parts)
        .map(|parts| DeclarationFact {
            name: parts.name.to_owned(),
            active: is_active(parts.metadata, target),
            limitless: limitless_scope(program, parts.metadata),
            contract: parts.contract.cloned(),
            span: parts.span,
        })
        .collect()
}

fn declaration_parts(declaration: &TopLevelDecl) -> Option<DeclarationParts<'_>> {
    let plain = |name, span| DeclarationParts { name, span, metadata: &[], contract: None };
    Some(match declaration {
        TopLevelDecl::Constant(value) => plain(&value.name, value.span),
        TopLevelDecl::Struct(value) => plain(&value.name, value.span),
        TopLevelDecl::Enum(value) => plain(&value.name, value.span),
        TopLevelDecl::Pack(value) => plain(&value.name, value.span),
        TopLevelDecl::Serialize(value) => plain(&value.name, value.span),
        TopLevelDecl::Role(value) => plain(&value.name, value.span),
        TopLevelDecl::Verb(verb) => DeclarationParts {
            name: &verb.name,
            span: verb.span,
            metadata: &verb.metadata,
            contract: verb.contract.as_ref(),
        },
        TopLevelDecl::ExternalVerb(verb) => DeclarationParts {
            name: &verb.name,
            span: verb.span,
            metadata: &verb.metadata,
            contract: verb.contract.as_ref(),
        },
        TopLevelDecl::Import(_) | TopLevelDecl::Perform(_) | TopLevelDecl::OpenSibling(_) => {
            return None;
        }
    })
}

fn is_active(metadata: &[MetaAttribute], target: &TargetSpec) -> bool {
    metadata.iter().all(|attribute| match attribute {
        MetaAttribute::Target(selector) => target.matches_platform(selector),
        _ => true,
    })
}

fn limitless_scope(program: &Program, metadata: &[MetaAttribute]) -> Option<LimitlessScope> {
    if program.file_metadata.contains(&LimitlessScope::File) {
        Some(LimitlessScope::File)
    } else if metadata
        .iter()
        .any(|attribute| matches!(attribute, MetaAttribute::Limitless(LimitlessScope::Verb)))
    {
        Some(LimitlessScope::Verb)
    } else {
        None
    }
}
