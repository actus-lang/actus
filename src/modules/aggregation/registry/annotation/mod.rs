//! Annotation of a program with the identities of the registry: callables and
//! their bodies, and type declarations.

mod callables;
mod type_declarations;

pub(super) use callables::Scope;
