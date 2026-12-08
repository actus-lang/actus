mod call_edges;
mod call_names;
mod drop_reentry;
mod graph;
mod recursion;

pub(crate) use graph::called_names;

use super::state::Analyzer;
