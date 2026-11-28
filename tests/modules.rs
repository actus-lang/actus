#[path = "modules/aggregation.rs"]
mod aggregation;
#[path = "modules/baseline.rs"]
mod baseline;
#[path = "modules/compilation_unit.rs"]
mod compilation_unit;
#[path = "modules/facade.rs"]
mod facade;
#[path = "modules/identity.rs"]
mod identity;
#[cfg(feature = "cranelift")]
#[path = "modules/imports.rs"]
mod imports;
#[path = "modules/message_wording.rs"]
mod message_wording;
#[path = "modules/plan.rs"]
mod plan;
#[path = "modules/reproducibility.rs"]
mod reproducibility;
#[path = "modules/resolver.rs"]
mod resolver;
