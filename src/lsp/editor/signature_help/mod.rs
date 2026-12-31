//! Signature help: the signature of the called verb, in the document or
//! reached through imports.

mod imports;
mod lookup;
mod methods;

pub(in crate::lsp) use lookup::dispatch;
