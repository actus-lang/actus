use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;

use crate::configuration::{CompilerConfiguration, ConfigurationError, LoadPolicy};

/// What an editor has open: the unsaved text of each open file, by path, and
/// how the projects of those files are loaded (the lockfile policy and the
/// registry context of the command line that started the editor's server).
///
/// It reads as the map of texts, so a function that only needs the texts takes
/// it where it took the map.
#[derive(Clone, Debug, Default)]
pub(crate) struct OpenSources {
    texts: HashMap<PathBuf, String>,
    policy: LoadPolicy,
}

impl OpenSources {
    pub(crate) fn new(texts: HashMap<PathBuf, String>, policy: LoadPolicy) -> Self {
        Self { texts, policy }
    }

    /// The texts and the default policy: read-only, with no registry cache.
    pub(crate) fn of_texts(texts: HashMap<PathBuf, String>) -> Self {
        Self::new(texts, LoadPolicy::default())
    }

    pub(crate) fn policy(&self) -> &LoadPolicy {
        &self.policy
    }

    /// The configuration of the project that governs `path`, loaded under the
    /// policy of these sources.
    pub(crate) fn configuration_of(
        &self,
        path: &std::path::Path,
    ) -> Result<CompilerConfiguration, ConfigurationError> {
        CompilerConfiguration::from_input_path_with_lockfile_policy(path, &self.policy)
    }
}

impl Deref for OpenSources {
    type Target = HashMap<PathBuf, String>;

    fn deref(&self) -> &Self::Target {
        &self.texts
    }
}
