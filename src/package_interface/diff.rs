//! The comparison of two interfaces (ADR-0139 rule R13): the changes between
//! an earlier and a later interface, and the version step each one needs.

use std::fmt::{Display, Formatter};

use super::PackageInterface;
use super::model::{
    FieldSignature, InterfaceItem, ItemShape, MethodSignature, ParamSignature, VerbSignature,
};
use super::step::VersionStep;

/// What changed in a public declaration.
///
/// REQ-PKG-0049
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    /// A parameter takes part in another role (`erg`, `abs`, `ins`, `dat`).
    ParameterRoleChanged,
    ParameterAdded,
    ParameterRemoved,
    ParameterRenamed,
    ParameterRetyped,
    ReturnChanged,
    GenericsChanged,
    ConstantRetyped,
    /// A field of a struct or pack, or a variant of an enum, was added,
    /// removed, renamed or changed.
    FieldOrVariantChanged,
    /// A method of a role or of a `perform` was added, removed or changed.
    MethodChanged,
    DeclarationRemoved,
    DeclarationAdded,
    EffectAdded,
    EffectRemoved,
}

impl ChangeKind {
    /// The version step the change needs.
    pub fn step(self) -> VersionStep {
        match self {
            Self::DeclarationAdded | Self::EffectRemoved => VersionStep::Minor,
            _ => VersionStep::Major,
        }
    }
}

/// One change to a public declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InterfaceChange {
    /// The key of the declaration, such as `verb wire::frame`.
    pub item: String,
    pub kind: ChangeKind,
    pub detail: String,
}

impl InterfaceChange {
    pub fn step(&self) -> VersionStep {
        self.kind.step()
    }
}

impl Display for InterfaceChange {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.item, self.detail)
    }
}

/// The changes from `earlier` to `later`, sorted by declaration. The step the
/// whole change needs is the highest step of its changes, and patch when there
/// is none (`required_step` applies the shift before 1.0.0).
///
/// REQ-PKG-0049
pub fn compare_interfaces(
    earlier: &PackageInterface,
    later: &PackageInterface,
) -> Vec<InterfaceChange> {
    let mut changes = Vec::new();
    for (key, old) in earlier.items() {
        match later.items().get(key) {
            None => changes.push(change(key, ChangeKind::DeclarationRemoved, "removed".to_owned())),
            Some(new) => compare_items(key, old, new, &mut changes),
        }
    }
    for key in later.items().keys().filter(|key| !earlier.items().contains_key(*key)) {
        changes.push(change(key, ChangeKind::DeclarationAdded, "added".to_owned()));
    }
    changes.sort_by(|left, right| left.item.cmp(&right.item));
    changes
}

/// The step the changes need together: the highest of their steps, patch when
/// there is none.
///
/// REQ-PKG-0049
pub fn change_step(changes: &[InterfaceChange]) -> VersionStep {
    changes.iter().map(InterfaceChange::step).max().unwrap_or(VersionStep::Patch)
}

fn change(item: &str, kind: ChangeKind, detail: String) -> InterfaceChange {
    InterfaceChange { item: item.to_owned(), kind, detail }
}

fn compare_items(
    key: &str,
    old: &InterfaceItem,
    new: &InterfaceItem,
    out: &mut Vec<InterfaceChange>,
) {
    match (&old.shape, &new.shape) {
        (ItemShape::Constant { ty: before }, ItemShape::Constant { ty: after })
            if before != after =>
        {
            out.push(change(key, ChangeKind::ConstantRetyped, format!("`{before}` -> `{after}`")));
        }
        (ItemShape::Verb(before), ItemShape::Verb(after)) => {
            compare_signatures(key, before, after, out);
        }
        (
            ItemShape::Struct { generics: before_generics, fields: before },
            ItemShape::Struct { generics: after_generics, fields: after },
        ) => {
            compare_generics(key, before_generics, after_generics, out);
            compare_fields(key, before, after, out);
        }
        (ItemShape::Pack { fields: before }, ItemShape::Pack { fields: after }) => {
            compare_fields(key, before, after, out);
        }
        (
            ItemShape::Enum { generics: before_generics, variants: before },
            ItemShape::Enum { generics: after_generics, variants: after },
        ) => {
            compare_generics(key, before_generics, after_generics, out);
            if before != after {
                out.push(change(
                    key,
                    ChangeKind::FieldOrVariantChanged,
                    "a variant changed".to_owned(),
                ));
            }
        }
        (ItemShape::Role { methods: before }, ItemShape::Role { methods: after })
        | (ItemShape::Perform { methods: before }, ItemShape::Perform { methods: after }) => {
            compare_methods(key, before, after, out);
        }
        (ItemShape::Serialize { source: before }, ItemShape::Serialize { source: after })
            if before != after =>
        {
            out.push(change(key, ChangeKind::ParameterRetyped, format!("`{before}` -> `{after}`")));
        }
        _ => {}
    }
}

fn compare_generics(key: &str, before: &str, after: &str, out: &mut Vec<InterfaceChange>) {
    if before != after {
        out.push(change(key, ChangeKind::GenericsChanged, format!("`{before}` -> `{after}`")));
    }
}

/// The parameters are compared by position first: a parameter at the same
/// place with another name is renamed, with another role or type changed.
/// Parameters that only one signature has are added or removed.
fn compare_signatures(
    key: &str,
    before: &VerbSignature,
    after: &VerbSignature,
    out: &mut Vec<InterfaceChange>,
) {
    compare_generics(key, &before.generics, &after.generics, out);
    compare_parameters(key, &before.params, &after.params, out);
    if before.returns != after.returns {
        let shown =
            |returns: &Option<String>| returns.clone().unwrap_or_else(|| "nothing".to_owned());
        out.push(change(
            key,
            ChangeKind::ReturnChanged,
            format!("returns `{}` -> `{}`", shown(&before.returns), shown(&after.returns)),
        ));
    }
    for effect in after.effects.iter().filter(|effect| !before.effects.contains(effect)) {
        out.push(change(key, ChangeKind::EffectAdded, format!("effect `{effect}` added")));
    }
    for effect in before.effects.iter().filter(|effect| !after.effects.contains(effect)) {
        out.push(change(key, ChangeKind::EffectRemoved, format!("effect `{effect}` removed")));
    }
}

fn compare_parameters(
    key: &str,
    before: &[ParamSignature],
    after: &[ParamSignature],
    out: &mut Vec<InterfaceChange>,
) {
    for (old, new) in before.iter().zip(after) {
        if old.name != new.name && old.role == new.role && old.ty == new.ty {
            out.push(change(
                key,
                ChangeKind::ParameterRenamed,
                format!("parameter `{}` is now `{}`", old.name, new.name),
            ));
            continue;
        }
        if old.name != new.name {
            out.push(change(
                key,
                ChangeKind::ParameterRemoved,
                format!("parameter `{}` removed", old.name),
            ));
            out.push(change(
                key,
                ChangeKind::ParameterAdded,
                format!("parameter `{}` added", new.name),
            ));
            continue;
        }
        if old.role != new.role {
            out.push(change(
                key,
                ChangeKind::ParameterRoleChanged,
                format!("parameter `{}` was `{}` and is `{}`", old.name, old.role, new.role),
            ));
        }
        if old.ty != new.ty {
            out.push(change(
                key,
                ChangeKind::ParameterRetyped,
                format!("parameter `{}` has type `{}` instead of `{}`", old.name, new.ty, old.ty),
            ));
        }
    }
    for removed in before.iter().skip(after.len()) {
        out.push(change(
            key,
            ChangeKind::ParameterRemoved,
            format!("parameter `{}` removed", removed.name),
        ));
    }
    for added in after.iter().skip(before.len()) {
        out.push(change(
            key,
            ChangeKind::ParameterAdded,
            format!("parameter `{}` added", added.name),
        ));
    }
}

fn compare_fields(
    key: &str,
    before: &[FieldSignature],
    after: &[FieldSignature],
    out: &mut Vec<InterfaceChange>,
) {
    if before != after {
        out.push(change(key, ChangeKind::FieldOrVariantChanged, "a field changed".to_owned()));
    }
}

fn compare_methods(
    key: &str,
    before: &[MethodSignature],
    after: &[MethodSignature],
    out: &mut Vec<InterfaceChange>,
) {
    for old in before {
        match after.iter().find(|new| new.name == old.name) {
            None => out.push(change(
                key,
                ChangeKind::MethodChanged,
                format!("method `{}` removed", old.name),
            )),
            Some(new) => {
                let mut inner = Vec::new();
                compare_signatures(key, &old.signature, &new.signature, &mut inner);
                for mut found in inner {
                    found.detail = format!("method `{}`: {}", old.name, found.detail);
                    out.push(found);
                }
            }
        }
    }
    for new in after.iter().filter(|new| !before.iter().any(|old| old.name == new.name)) {
        out.push(change(key, ChangeKind::MethodChanged, format!("method `{}` added", new.name)));
    }
}
