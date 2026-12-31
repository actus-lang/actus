use std::collections::BTreeMap;

use crate::ast::Effect;

/// The effects each dependency of the manifests allows (`effects = [..]`,
/// ADR-0139 rule R15), by the path packages it is declared in and its local
/// name. A dependency without an entry allows every effect.
///
/// REQ-EFF-0002
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AllowedEffects {
    lists: BTreeMap<(Vec<String>, String), Vec<Effect>>,
}

impl AllowedEffects {
    /// No dependency has an allow-list.
    pub fn none() -> Self {
        Self::default()
    }

    /// The dependency `local_name` of the manifest reached through the path
    /// packages `via` allows exactly `effects`.
    pub fn allow(&mut self, via: Vec<String>, local_name: String, effects: Vec<Effect>) {
        self.lists.insert((via, local_name), effects);
    }

    /// The effects the dependency allows, or `None` when it has no list.
    pub fn list(&self, via: &[String], local_name: &str) -> Option<&[Effect]> {
        self.lists.get(&(via.to_vec(), local_name.to_owned())).map(Vec::as_slice)
    }
}
