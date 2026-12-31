//! Completion: the items offered at a position, the members after a dot, the
//! scope they are read from and the programs of imported modules.

mod imported_programs;
mod items;
mod members;
mod scope;

pub(super) use items::role_name;
pub(in crate::lsp) use items::{Context, items, resolve_item};
