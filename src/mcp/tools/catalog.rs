//! The list of tools the server offers.

use serde_json::Value;

use super::{binding_state, check, explain, packages, signature};

/// The descriptions of every tool, in the order `tools/list` returns them.
pub(in crate::mcp) fn tool_descriptors() -> Vec<Value> {
    vec![
        check::descriptor(),
        explain::descriptor(),
        binding_state::descriptor(),
        signature::descriptor(),
        packages::search::descriptor(),
        packages::info::descriptor(),
        packages::add::descriptor(),
    ]
}
