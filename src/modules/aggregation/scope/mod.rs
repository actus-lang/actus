mod ambiguity;
mod check;
mod external_imports;
mod import_targets;
mod internal_imports;
mod qualified;
mod references;
mod tree;

pub(crate) use ambiguity::validate_root_ambiguity;
pub(crate) use check::{
    RoleDispatchCandidate, check_plan_scopes, check_role_dispatches, validate_plan_scopes,
};
pub(super) use external_imports::{ImportContext, bind_child_imports, bind_root_child_imports};
pub(super) use internal_imports::bind_internal_imports;
pub(super) use tree::ModuleTree;
