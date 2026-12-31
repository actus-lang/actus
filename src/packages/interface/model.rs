use std::collections::BTreeMap;

use crate::ast::Effect;
use crate::packages::integrity::sha256_checksum;

/// A parameter of a verb or role method: the role it takes part in, its name
/// and its type by its canonical identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParamSignature {
    pub role: String,
    pub name: String,
    pub ty: String,
}

/// The signature of a verb: its generic parameters, parameters, return type
/// and effects.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VerbSignature {
    /// The generic parameters, such as `[T: Copy, const N: builtin::Int]`;
    /// empty for a verb that is not generic.
    pub generics: String,
    pub params: Vec<ParamSignature>,
    /// The return type by its canonical identity, with `abs ` in front of a
    /// borrowed one.
    pub returns: Option<String>,
    /// The declared effects, sorted.
    pub effects: Vec<String>,
    /// The verb is a bridge to native code.
    pub external: bool,
}

/// A field of a struct or pack.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldSignature {
    pub role: String,
    pub name: String,
    pub ty: String,
}

/// A variant of an enum, with its payload (`(builtin::Int, builtin::String)`,
/// `{ x: builtin::Int }`, or empty).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VariantSignature {
    pub name: String,
    pub payload: String,
}

/// A method of a role or of a `perform`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MethodSignature {
    pub name: String,
    pub signature: VerbSignature,
}

/// What a public declaration is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ItemShape {
    Constant { ty: String },
    Verb(VerbSignature),
    Struct { generics: String, fields: Vec<FieldSignature> },
    Enum { generics: String, variants: Vec<VariantSignature> },
    Role { methods: Vec<MethodSignature> },
    Perform { methods: Vec<MethodSignature> },
    Pack { fields: Vec<FieldSignature> },
    Serialize { source: String },
}

/// One public declaration of a package.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InterfaceItem {
    /// The module the declaration is exported from, such as `wire`.
    pub module: String,
    pub name: String,
    pub shape: ItemShape,
}

impl InterfaceItem {
    /// The word of the declaration in Actus source: `verb`, `struct`, ...
    pub fn kind(&self) -> &'static str {
        match &self.shape {
            ItemShape::Constant { .. } => "const",
            ItemShape::Verb(signature) if signature.external => "extern verb",
            ItemShape::Verb(_) => "verb",
            ItemShape::Struct { .. } => "struct",
            ItemShape::Enum { .. } => "enum",
            ItemShape::Role { .. } => "role",
            ItemShape::Perform { .. } => "perform",
            ItemShape::Pack { .. } => "pack",
            ItemShape::Serialize { .. } => "serialize",
        }
    }

    /// What identifies the declaration across versions: its kind and its
    /// qualified name.
    pub fn key(&self) -> String {
        format!("{} {}", self.kind(), self.qualified_name())
    }

    /// The module and the name, `wire::frame`. A `perform` is named by the
    /// identities of its role and its target alone (`app::wire::Show for
    /// app::wire::Log`): they already say where it belongs, and the module
    /// that exports it is not written again.
    ///
    /// REQ-PKG-0048
    pub fn qualified_name(&self) -> String {
        match self.shape {
            ItemShape::Perform { .. } => self.name.clone(),
            _ => format!("{}::{}", self.module, self.name),
        }
    }
}

/// The public interface of one version of a package.
///
/// REQ-PKG-0047, REQ-PKG-0048
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PackageInterface {
    items: BTreeMap<String, InterfaceItem>,
}

impl PackageInterface {
    pub fn from_items(items: impl IntoIterator<Item = InterfaceItem>) -> Self {
        Self { items: items.into_iter().map(|item| (item.key(), item)).collect() }
    }

    /// The declarations by key, in the order of the canonical text.
    pub fn items(&self) -> &BTreeMap<String, InterfaceItem> {
        &self.items
    }

    /// The canonical text: the format line `actus-interface 2` and one line
    /// for each declaration, sorted by key, so the order of the sources does
    /// not matter. Every type is written by its canonical identity.
    ///
    /// REQ-PKG-0048
    pub fn text(&self) -> String {
        let mut text = String::from("actus-interface 2\n");
        for item in self.items.values() {
            text.push_str(&super::render::item_line(item));
            text.push('\n');
        }
        text
    }

    /// The hash of the canonical text, `sha256:<64 hex digits>`.
    ///
    /// REQ-PKG-0048
    pub fn hash(&self) -> String {
        sha256_checksum(self.text().as_bytes())
    }

    /// The effect set of the package: the union of the effects of its public
    /// verbs and role methods, sorted by name.
    ///
    /// REQ-EFF-0001
    pub fn effect_set(&self) -> Vec<Effect> {
        let mut names = std::collections::BTreeSet::new();
        for item in self.items.values() {
            match &item.shape {
                ItemShape::Verb(signature) => names.extend(signature.effects.iter().cloned()),
                ItemShape::Role { methods } | ItemShape::Perform { methods } => {
                    for method in methods {
                        names.extend(method.signature.effects.iter().cloned());
                    }
                }
                _ => {}
            }
        }
        names.iter().filter_map(|name| Effect::parse(name)).collect()
    }
}
