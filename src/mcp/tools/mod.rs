//! The tools of the server: their descriptions, the reading of their
//! arguments, the confinement of the paths they receive and one handler for
//! each.

mod arguments;
mod binding_json;
mod binding_state;
mod catalog;
mod check;
mod confinement;
mod dispatch;
mod explain;
mod outcome;
mod overlays;
mod package_add;
mod package_catalog;
mod package_info;
mod package_search;
mod project_input;
mod schema;
mod signature;
mod tool_context;

pub(super) use catalog::tool_descriptors;
pub(super) use confinement::Confinement;
pub(super) use dispatch::call_tool;
pub(super) use tool_context::ToolContext;
