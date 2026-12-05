use crate::configuration::LoadPolicy;

use super::confinement::Confinement;

/// What every tool call of one session runs with: the directory the tools may
/// read below, and how the projects they analyze are loaded (the lockfile
/// policy and the registry context of the command line that started the
/// server).
#[derive(Debug)]
pub(crate) struct ToolContext {
    pub(in crate::mcp) confinement: Confinement,
    pub(in crate::mcp) policy: LoadPolicy,
}

impl ToolContext {
    pub(crate) fn new(confinement: Confinement, policy: LoadPolicy) -> Self {
        Self { confinement, policy }
    }
}
