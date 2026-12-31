//! Interned types (ADR-0148, step M1).
//!
//! REQ-CG-0049: a type is the declaration it names and the types its slots
//! hold. It holds no role: a role belongs to the place where a value takes
//! part, and inside a type that place is a slot, as the `abs` of
//! `Option[abs Page]` belongs to the payload of the `Option` and the `abs` of a
//! view field belongs to the field. One type has one [`TypeId`], whatever path,
//! spelling or source span names it.

use std::collections::BTreeMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{OnceLock, RwLock};

use crate::lexer::SourceSpan;

use super::model::{DeclarationIdentity, Role, TypeName};
use crate::ast::decl::interning::DeclarationId;

/// How a slot or a participant holds a value of a type.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Holding {
    /// It owns the value: no role is written.
    Owned,
    /// It observes a value that another owner keeps: `abs`.
    Observed,
    /// It is lent a value that goes back to its owner: `ins`.
    Lent,
}

impl Holding {
    /// The role written before the type; `None` for a value that is owned.
    pub const fn role(self) -> Option<Role> {
        match self {
            Self::Owned => None,
            Self::Observed => Some(Role::Abs),
            Self::Lent => Some(Role::Ins),
        }
    }
}

/// A type together with how the slot or the participant that has it holds it.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HeldType {
    pub ty: TypeId,
    pub holding: Holding,
}

/// Why a written type has no [`TypeId`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UninternedType {
    /// The name, of the type or of one of its arguments, was not resolved to a
    /// declaration.
    Unresolved { name: String, span: SourceSpan },
    /// The name, of the type or of one of its arguments, names no declaration:
    /// it was looked for and no declaration in scope has it, or it was made
    /// builtin and the language declares no type of that name.
    NamesNoDeclaration { name: String, span: SourceSpan },
    /// `erg` or `dat` is written before the type or one of its arguments: a
    /// slot owns, observes or is lent a value and never acts or hands over.
    RoleOfAnAction { role: Role, span: SourceSpan },
}

/// Interned type (REQ-CG-0049).
///
/// A handle is a reference to one immutable interned entry, like
/// [`DeclarationId`]: equality compares the handles, hashing reads the
/// canonical key and ordering compares the declaration and the arguments, so
/// nothing depends on the order in which types were interned or on addresses.
#[derive(Clone, Copy)]
pub struct TypeId(&'static InternedType);

struct InternedType {
    declaration: DeclarationId,
    arguments: Box<[HeldType]>,
    key: Box<str>,
    stable_hash: u64,
}

type Interner = RwLock<BTreeMap<(DeclarationId, Vec<HeldType>), &'static InternedType>>;

fn interner() -> &'static Interner {
    static INTERNER: OnceLock<Interner> = OnceLock::new();
    INTERNER.get_or_init(|| RwLock::new(BTreeMap::new()))
}

impl TypeId {
    /// REQ-CG-0049: the type that applies `declaration` to `arguments`; the
    /// same handle every time it is asked for.
    pub fn intern(declaration: DeclarationId, arguments: &[HeldType]) -> Self {
        let shape = (declaration, arguments.to_vec());
        if let Some(entry) = interner().read().expect("type interner poisoned").get(&shape) {
            return Self(entry);
        }
        let mut entries = interner().write().expect("type interner poisoned");
        if let Some(entry) = entries.get(&shape).copied() {
            return Self(entry);
        }
        let key = canonical_key(declaration, arguments).into_boxed_str();
        let stable_hash = stable_hash(&key);
        let entry: &'static InternedType = Box::leak(Box::new(InternedType {
            declaration,
            arguments: arguments.into(),
            key,
            stable_hash,
        }));
        entries.insert(shape, entry);
        Self(entry)
    }

    /// The declaration the type names: a declared type, a builtin, a type
    /// parameter or the value of a capacity.
    pub fn declaration(self) -> DeclarationId {
        self.0.declaration
    }

    /// What each slot of the type holds, in the order of the type arguments.
    pub fn arguments(self) -> &'static [HeldType] {
        &self.0.arguments
    }

    /// The canonical text of the type: the keys of its declaration and of its
    /// arguments, with the role of each slot.
    pub fn canonical_key(self) -> &'static str {
        &self.0.key
    }
}

impl HeldType {
    /// REQ-CG-0049: the type that `written` names and how it is held. Every
    /// name in it must be resolved to a declaration, at any depth: a name that
    /// was never looked for, a name that no declaration has and a builtin of
    /// a name that the language declares no type for are all refused. The
    /// path, the spelling and the spans of `written` do not take part.
    pub fn of(written: &TypeName) -> Result<Self, UninternedType> {
        let holding = match &written.reference_role {
            None => Holding::Owned,
            Some(Role::Abs) => Holding::Observed,
            Some(Role::Ins) => Holding::Lent,
            Some(role @ (Role::Erg | Role::Dat)) => {
                return Err(UninternedType::RoleOfAnAction {
                    role: role.clone(),
                    span: written.span,
                });
            }
        };
        let Some(declaration) = written.resolved else {
            return Err(UninternedType::Unresolved {
                name: written.name.clone(),
                span: written.span,
            });
        };
        if !declaration.identity().names_a_declaration() {
            return Err(UninternedType::NamesNoDeclaration {
                name: declared_name(declaration).to_owned(),
                span: written.span,
            });
        }
        let arguments = written.arguments.iter().map(Self::of).collect::<Result<Vec<_>, _>>()?;
        Ok(Self { ty: TypeId::intern(declaration, &arguments), holding })
    }

    /// The same type, held by an owner.
    pub(crate) fn owned(self) -> Self {
        Self { holding: Holding::Owned, ..self }
    }

    /// The type as a written type at `span`, named the way its declaration
    /// names it. REQ-CG-0049: it equals every written type that
    /// [`HeldType::of`] gives this value for.
    pub fn type_name(self, span: SourceSpan) -> TypeName {
        let declaration = self.ty.declaration();
        let arguments =
            self.ty.arguments().iter().map(|argument| argument.type_name(span)).collect();
        TypeName::resolved_id(
            declaration,
            declared_name(declaration),
            arguments,
            self.holding.role(),
            span,
        )
    }
}

/// The name a declaration gives itself, without the path to it.
fn declared_name(declaration: DeclarationId) -> &'static str {
    match declaration.identity() {
        DeclarationIdentity::Declaration(path) => path.name(),
        DeclarationIdentity::Builtin { name }
        | DeclarationIdentity::GenericParameter { name, .. } => name,
        DeclarationIdentity::Const { value } => value,
        DeclarationIdentity::Unknown { spelling } => spelling,
    }
}

fn canonical_key(declaration: DeclarationId, arguments: &[HeldType]) -> String {
    if arguments.is_empty() {
        return declaration.canonical_key().to_owned();
    }
    let arguments = arguments
        .iter()
        .map(|argument| {
            let role = match argument.holding {
                Holding::Owned => "",
                Holding::Observed => "abs ",
                Holding::Lent => "ins ",
            };
            format!("{role}{}", argument.ty.canonical_key())
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("{}[{arguments}]", declaration.canonical_key())
}

/// FNV-1a over the canonical key: the same in every run and on every thread.
fn stable_hash(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

impl PartialEq for TypeId {
    fn eq(&self, other: &Self) -> bool {
        // One type has exactly one interned entry.
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for TypeId {}

impl Hash for TypeId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.0.stable_hash);
    }
}

impl Ord for TypeId {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        if std::ptr::eq(self.0, other.0) {
            return std::cmp::Ordering::Equal;
        }
        // By what the type is and never by its text, so two types are equal
        // in order exactly when they are one type.
        (self.0.declaration, &self.0.arguments).cmp(&(other.0.declaration, &other.0.arguments))
    }
}

impl PartialOrd for TypeId {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Debug for TypeId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("TypeId").field(&self.canonical_key()).finish()
    }
}
