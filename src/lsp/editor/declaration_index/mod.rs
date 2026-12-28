//! The declarations of a package by identity, for the editor features that name
//! a declaration (REQ-DIAG-0018). It is built from the annotated programs of an
//! analysis, so two declarations of one spelling are two entries and a use of
//! either is told apart by the identity the compiler already computed.

mod entries;
mod index;
mod use_sites;
mod uses_statements;

#[cfg(test)]
mod tests;

pub(in crate::lsp) use index::{
    DeclarationEntry, DeclarationIndex, DeclarationKind, NamedDeclaration,
};
