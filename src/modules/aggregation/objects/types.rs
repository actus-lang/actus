use crate::ast::{DeclarationId, DeclarationIdentity, TopLevelDecl};

use super::super::validation::export_identity;

/// REQ-CG-0019: the key under which an object plan holds a declaration: the identity of a struct,
/// enum, pack or role, so two types are two keys and one type is one key whatever its spelling;
/// the kind and the name of any other declaration.
pub(super) fn declaration_key(declaration: &TopLevelDecl) -> Option<(String, String)> {
    let (kind, name) = declared_name(declaration)?;
    match type_identity(declaration) {
        Some(identity) => Some((kind.to_owned(), identity.key())),
        None => Some((kind.to_owned(), name)),
    }
}

/// REQ-CG-0019: the kind and the name a declaration was written with, which the exports of its
/// module list. A type that plan annotation spelled with its module (`left::Header`) is still
/// exported as `Header`.
pub(super) fn declared_name(declaration: &TopLevelDecl) -> Option<(&'static str, String)> {
    let (kind, name) = export_identity(declaration)?;
    let written = type_identity(declaration).and_then(|identity| match identity.identity() {
        DeclarationIdentity::Declaration(path) => Some(path.name().to_owned()),
        _ => None,
    });
    Some((kind, written.unwrap_or(name)))
}

fn type_identity(declaration: &TopLevelDecl) -> Option<DeclarationId> {
    match declaration {
        TopLevelDecl::Struct(definition) => definition.identity,
        TopLevelDecl::Enum(definition) => definition.identity,
        TopLevelDecl::Pack(definition) => definition.identity,
        TopLevelDecl::Role(definition) => definition.identity,
        _ => None,
    }
}

/// The identity of the struct, enum, pack or role that `declaration` declares.
pub(super) fn type_key(declaration: &TopLevelDecl) -> Option<(String, String)> {
    type_identity(declaration).and_then(|_| declaration_key(declaration))
}
