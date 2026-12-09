use std::collections::BTreeMap;

use crate::ast::TypeIdentity;

use super::model::GenericInstance;

pub(in crate::semantic) struct GenericInstanceCache {
    toolchain_hash: String,
    entries: BTreeMap<(String, TypeIdentity, String, usize, usize), GenericInstance>,
}

impl Default for GenericInstanceCache {
    fn default() -> Self {
        Self::for_current_toolchain()
    }
}

impl GenericInstanceCache {
    pub(in crate::semantic) fn new(toolchain_hash: impl Into<String>) -> Self {
        Self { toolchain_hash: toolchain_hash.into(), entries: BTreeMap::new() }
    }

    pub(in crate::semantic) fn for_current_toolchain() -> Self {
        let identity = option_env!("ACTUS_TOOLCHAIN_HASH").unwrap_or(env!("CARGO_PKG_VERSION"));
        Self::new(stable_digest(identity))
    }

    pub(in crate::semantic) fn insert(&mut self, instance: GenericInstance) {
        let caller = instance.caller.clone().unwrap_or_default();
        let key = (
            self.toolchain_hash.clone(),
            instance.identity(),
            caller,
            instance.call_span.start,
            instance.call_span.end,
        );
        self.entries.entry(key).or_insert(instance);
    }

    /// The instances recorded so far, in key order.
    pub(in crate::semantic) fn instances(&self) -> impl Iterator<Item = &GenericInstance> {
        self.entries.values()
    }

    pub(in crate::semantic) fn into_instances(self) -> Vec<GenericInstance> {
        self.entries.into_values().collect()
    }

    #[cfg(test)]
    fn contains(&self, identity: &TypeIdentity) -> bool {
        self.entries.keys().any(|(_, key, _, _, _)| key == identity)
    }
}

fn stable_digest(input: &str) -> String {
    let mut digest = 0xcbf29ce484222325_u64;
    for byte in input.as_bytes() {
        digest ^= u64::from(*byte);
        digest = digest.wrapping_mul(0x100000001b3);
    }
    format!("{digest:016x}")
}

#[cfg(test)]
mod tests {
    use super::GenericInstanceCache;
    use crate::ast::{TypeIdentity, TypeName};
    use crate::lexer::SourceSpan;
    use crate::semantic::GenericInstance;

    fn instance(key: &str, argument_span: usize) -> GenericInstance {
        GenericInstance {
            name: "Box".to_owned(),
            arguments: vec![TypeName {
                name: "Int".to_owned(),
                arguments: Vec::new(),
                reference_role: None,
                span: SourceSpan::new(argument_span, argument_span + 3),
                resolved: None,
            }],
            identity: TypeIdentity::from_verb_application(
                "Box",
                &[TypeName::unresolved(
                    "Int",
                    Vec::new(),
                    None,
                    SourceSpan::new(argument_span, argument_span + 3),
                )],
            ),
            canonical_key: key.to_owned(),
            caller: None,
            call_span: SourceSpan::new(0, 3),
            verb: None,
            caller_verb: None,
        }
    }

    #[test]
    fn deduplicates_by_structural_identity_within_a_toolchain() {
        let mut cache = GenericInstanceCache::new("toolchain-a");
        cache.insert(instance("Box[Int]", 0));
        cache.insert(instance("Box[Int]", 20));
        let identity = TypeIdentity::from_type_name(&TypeName {
            name: "Box".to_owned(),
            arguments: vec![TypeName {
                name: "Int".to_owned(),
                arguments: Vec::new(),
                reference_role: None,
                span: SourceSpan::new(40, 43),
                resolved: None,
            }],
            reference_role: None,
            span: SourceSpan::new(40, 51),
            resolved: None,
        });
        assert!(cache.contains(&identity));
        assert_eq!(cache.into_instances().len(), 1);
    }

    #[test]
    fn different_toolchain_caches_are_independent() {
        let mut first = GenericInstanceCache::new("toolchain-a");
        let mut second = GenericInstanceCache::new("toolchain-b");
        first.insert(instance("Box[Int]", 0));
        second.insert(instance("Box[Int]", 0));
        assert_eq!(first.into_instances().len(), 1);
        assert_eq!(second.into_instances().len(), 1);
    }
}
