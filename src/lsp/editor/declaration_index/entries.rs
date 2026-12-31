//! The declarations a program holds under their own identity.

use crate::ast::{DeclarationIdentity, Program, TopLevelDecl};
use crate::lexer::SourceSpan;

use super::super::hover::{contract_documentation, declaration_signature};
use super::super::role_methods::methods_of;
use super::index::{DeclarationKind, NamedDeclaration};

/// A declaration of a program before its place is known: its identity and its name, what it
/// is, the span of the whole declaration and its documentation.
pub(super) struct RawEntry {
    pub(super) named: NamedDeclaration,
    pub(super) name: String,
    pub(super) kind: DeclarationKind,
    pub(super) span: SourceSpan,
    pub(super) documentation: Option<String>,
    pub(super) signature: Option<String>,
}

/// The struct, enum, pack, role and verb declarations of `program` that carry an
/// identity. An imported verb is an alias of the verb its module declares, and a
/// copy of a type of another module carries that module's identity and its spans,
/// so both stand for the one declaration (REQ-TYPE-0025). A method of a role and one that a
/// type performs are declarations too.
///
/// REQ-DIAG-0018, REQ-DIAG-0036
pub(super) fn collect_entries(program: &Program) -> Vec<RawEntry> {
    let declared =
        |declaration| entry_of(declaration).into_iter().chain(method_entries(declaration));
    program.declarations.iter().flat_map(declared).collect()
}

fn method_entries(declaration: &TopLevelDecl) -> impl Iterator<Item = RawEntry> {
    methods_of(declaration).into_iter().filter_map(|method| {
        let signature = Some(method.signature());
        Some(RawEntry {
            named: method.named?,
            name: method.name.to_owned(),
            kind: DeclarationKind::Method,
            span: method.span,
            documentation: method.documentation,
            signature,
        })
    })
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
    let DeclarationIdentity::Declaration(path) = id.identity() else { return None };
    let (named, name) = (NamedDeclaration::Declaration(id), path.name().to_owned());
    Some(RawEntry { named, name, kind, span, documentation, signature })
}
