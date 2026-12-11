//! The declarations a program holds under their own identity.

use crate::ast::{DeclarationId, Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::hover::{contract_documentation, declaration_signature};
use super::index::DeclarationKind;

/// A declaration of a program before its place is known: its identity, what it
/// is, the span of the whole declaration and its documentation.
pub(super) struct RawEntry {
    pub(super) id: DeclarationId,
    pub(super) kind: DeclarationKind,
    pub(super) span: SourceSpan,
    pub(super) documentation: Option<String>,
    pub(super) signature: Option<String>,
}

/// The struct, enum, pack, role and verb declarations of `program` that carry an
/// identity. An imported verb is an alias of the verb its module declares, and a
/// copy of a type of another module carries that module's identity and its spans,
/// so both stand for the one declaration (REQ-TYPE-0025).
///
/// REQ-DIAG-0018
pub(super) fn collect_entries(program: &Program) -> Vec<RawEntry> {
    program.declarations.iter().filter_map(entry_of).collect()
}

fn entry_of(declaration: &TopLevelDecl) -> Option<RawEntry> {
    let (id, kind, span, documentation) = match declaration {
        TopLevelDecl::Struct(value) => {
            (value.identity?, DeclarationKind::Struct, value.span, value.doc.clone())
        }
        TopLevelDecl::Enum(value) => {
            (value.identity?, DeclarationKind::Enum, value.span, value.doc.clone())
        }
        TopLevelDecl::Pack(value) => {
            (value.identity?, DeclarationKind::Pack, value.span, value.doc.clone())
        }
        TopLevelDecl::Role(value) => {
            (value.identity?, DeclarationKind::Role, value.span, value.doc.clone())
        }
        TopLevelDecl::Verb(value) => (
            value.identity?,
            DeclarationKind::Verb,
            value.span,
            contract_documentation(value.doc.as_deref(), value.contract.as_ref()),
        ),
        // An imported verb is an alias; only its own module declares an intrinsic.
        TopLevelDecl::ExternalVerb(value)
            if value.intrinsic().is_some() && !value.module_import =>
        {
            (
                value.identity?,
                DeclarationKind::Intrinsic,
                value.span,
                contract_documentation(value.doc.as_deref(), value.contract.as_ref()),
            )
        }
        _ => return None,
    };
    let signature = declaration_signature(declaration);
    Some(RawEntry { id, kind, span, documentation, signature })
}
