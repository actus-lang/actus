//! The rules that every body holds. A body that breaks one is a fault of the compiler and never
//! of the program.
//! REQ-CG-0102

mod faults;
mod graph;
mod participants;
mod storage;

pub use faults::{BodyFault, BodyFaultKind, Site};
