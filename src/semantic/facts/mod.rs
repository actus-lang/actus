//! Protocol-neutral semantic facts of one source file (ADR-0127 step 8).
//!
//! The facts are a typed view of what the analyzer knows: bindings with their
//! ownership and access state, borrows, loans, cleanup plans, literals,
//! conditionals, pack and serialization layouts, declarations and the target
//! capabilities. Positions are byte spans; rendering them for a protocol
//! (LSP ranges, JSON) belongs to the front end that consumes the facts.

mod bindings;
mod collect;
mod declarations;
mod layouts;
mod localize;
mod target_facts;
mod type_label;

pub use bindings::{BindingFact, IndexedTypeFact};
pub use collect::{FactsUnavailable, SemanticFacts};
pub use declarations::DeclarationFact;
pub use layouts::{
    PackFact, PackFieldFact, SerializationFact, SerializationSectionFact, layout_endianness_label,
};
pub use target_facts::{TargetCapability, TargetFacts, TargetPlatform};

#[cfg(test)]
mod tests;
