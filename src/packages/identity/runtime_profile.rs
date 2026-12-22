use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

/// The runtime a package is built for: what it may assume of the compiler's
/// standard library. A manifest declares it, a lockfile records it and a
/// registry index line says which one a published version needs.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeProfile {
    #[default]
    Core,
    Std,
    Freestanding,
}

impl Display for RuntimeProfile {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Self::Core => "core",
            Self::Std => "std",
            Self::Freestanding => "freestanding",
        };
        formatter.write_str(name)
    }
}
