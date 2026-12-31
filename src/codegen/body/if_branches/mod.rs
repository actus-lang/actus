//! Lowering of `if`: as a statement, as a value, and the state its arms hand
//! over to the block that joins them.

mod arm_state;
mod statement;
mod value;

pub(super) use value::hand_over_arm_blocks;
