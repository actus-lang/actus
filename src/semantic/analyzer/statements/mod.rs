mod analysis;
mod compound_assignment;
mod control;
mod discarded_results;
mod index_assignment;
mod inferred_types;

use super::state::Analyzer;
use super::{is_origin_return_expression, type_name_text_contains_float};
