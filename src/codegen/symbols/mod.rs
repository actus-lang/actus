mod bindings;
mod model;
mod vtable;

pub use bindings::BackendSymbolBindings;
pub use model::{SymbolError, SymbolIdentity, SymbolKind, SymbolRegistry};
pub use vtable::{canonical_slot_order, vtable_symbol};

#[cfg(test)]
mod tests;
