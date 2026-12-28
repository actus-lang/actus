mod argument_roles;
pub(in crate::semantic) mod arguments;
mod callee;
mod dispatch;
mod effects;
mod fresh_values;
mod ownership;
mod participants;
mod paths;
pub(in crate::semantic) mod shapes;
mod signatures;
mod validation;
mod void_values;

pub(crate) use crate::ast::parse_type_name_key;
use crate::semantic::{analyzer, errors, model, state};
pub(in crate::semantic) use argument_roles::{InferredLoans, write_inferred_loans};
pub(in crate::semantic) use callee::{NamedByForm, written_receiver};
pub(super) use signatures::VerbSignature;
