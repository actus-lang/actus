use crate::configuration::LoadPolicy;

use super::confinement::Confinement;

/// What every tool call of one session runs with: the directory the tools may
/// read below, and how the projects they analyze are loaded (the lockfile
/// policy and the registry context of the command line that started the
/// server), and the base URL of the registry whose catalog the package tools
/// read.
#[derive(Debug)]
pub(crate) struct ToolContext {
    pub(in crate::mcp) confinement: Confinement,
    pub(in crate::mcp) policy: LoadPolicy,
    pub(in crate::mcp) catalog_registry: String,
}

impl ToolContext {
    pub(crate) fn new(
        confinement: Confinement,
        policy: LoadPolicy,
        catalog_registry: &str,
    ) -> Self {
        Self { confinement, policy, catalog_registry: catalog_registry.to_owned() }
    }
}
