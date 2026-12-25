use std::fmt;

use crate::lexer::SourceSpan;

use crate::ast::decl::declaration_path::DeclarationPath;
use crate::ast::decl::interning::DeclarationId;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Role {
    Erg,
    Abs,
    Dat,
    Ins,
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum DeclarationIdentity {
    Declaration(DeclarationPath),
    Builtin { name: String },
    GenericParameter { owner: String, name: String },
    Const { value: String },
    Unknown { spelling: String },
}

impl DeclarationIdentity {
    pub fn constant(value: impl Into<String>) -> Self {
        Self::Const { value: normalize_const_value(&value.into()) }
    }

    /// The package of the declaration; `None` for a name that no declaration has.
    pub fn declared_package(&self) -> Option<&str> {
        match self {
            Self::Declaration(path) => Some(path.package()),
            _ => None,
        }
    }

    /// Whether the name is the type parameter of a declaration.
    pub fn is_type_parameter(&self) -> bool {
        matches!(self, Self::GenericParameter { .. })
    }

    /// The name of the declaration that has this type parameter; `None` for any other name.
    pub fn parameter_owner(&self) -> Option<&str> {
        match self {
            Self::GenericParameter { owner, .. } => owner.rsplit("::").next(),
            _ => None,
        }
    }

    pub fn key(&self) -> String {
        match self {
            Self::Declaration(path) => {
                format!("{}::{}::{}", path.package(), path.module_path(), path.name())
            }
            Self::Builtin { name } => format!("builtin::{name}"),
            Self::GenericParameter { owner, name } => format!("{owner}::{name}"),
            Self::Const { value } => format!("const::{value}"),
            Self::Unknown { spelling } => format!("unknown::{spelling}"),
        }
    }
}

#[derive(Clone)]
pub struct TypeName {
    pub name: String,
    pub arguments: Vec<TypeName>,
    pub reference_role: Option<Role>,
    pub span: SourceSpan,
    pub resolved: Option<DeclarationId>,
}

impl fmt::Debug for TypeName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TypeName")
            .field("name", &self.name)
            .field("arguments", &self.arguments)
            .field("reference_role", &self.reference_role)
            .field("span", &self.span)
            .finish()
    }
}

/// The type as written in source: `Result[Int, IoError]`.
impl fmt::Display for TypeName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.name)?;
        if let Some((first, rest)) = self.arguments.split_first() {
            write!(formatter, "[{first}")?;
            for argument in rest {
                write!(formatter, ", {argument}")?;
            }
            formatter.write_str("]")?;
        }
        Ok(())
    }
}

impl TypeName {
    /// The type as a program writes it, with the roles of its type arguments:
    /// `Option[abs Page]`.
    /// REQ-TYPE-0034
    pub fn spelling(&self) -> String {
        let role = match &self.reference_role {
            None => "",
            Some(Role::Abs) => "abs ",
            Some(Role::Ins) => "ins ",
            Some(Role::Erg) => "erg ",
            Some(Role::Dat) => "dat ",
        };
        if self.arguments.is_empty() {
            return format!("{role}{}", self.name);
        }
        let arguments = self.arguments.iter().map(Self::spelling).collect::<Vec<_>>().join(", ");
        format!("{role}{}[{arguments}]", self.name)
    }

    pub fn unresolved(
        name: impl Into<String>,
        arguments: Vec<TypeName>,
        reference_role: Option<Role>,
        span: SourceSpan,
    ) -> Self {
        Self { name: name.into(), arguments, reference_role, span, resolved: None }
    }

    pub fn resolved(
        identity: DeclarationIdentity,
        spelling: impl Into<String>,
        arguments: Vec<TypeName>,
        reference_role: Option<Role>,
        span: SourceSpan,
    ) -> Self {
        Self::resolved_id(
            DeclarationId::intern(identity),
            spelling,
            arguments,
            reference_role,
            span,
        )
    }

    pub fn resolved_id(
        identity: DeclarationId,
        spelling: impl Into<String>,
        arguments: Vec<TypeName>,
        reference_role: Option<Role>,
        span: SourceSpan,
    ) -> Self {
        Self { name: spelling.into(), arguments, reference_role, span, resolved: Some(identity) }
    }

    /// The type `name` of the language, applied to `arguments`.
    /// REQ-CG-0049: only a name that [`names_builtin_type`] has names a builtin
    /// type. In a build with debug assertions, making a builtin type of any
    /// other name stops the compiler: the caller holds a declared type, a type
    /// parameter or a name that no declaration has, and says so with
    /// [`TypeName::resolved`] or [`TypeName::unresolved`].
    ///
    /// [`names_builtin_type`]: crate::ast::names_builtin_type
    pub fn builtin(
        name: impl Into<String>,
        arguments: Vec<TypeName>,
        reference_role: Option<Role>,
        span: SourceSpan,
    ) -> Self {
        let name = name.into();
        debug_assert!(
            crate::ast::names_builtin_type(&name),
            "REQ-CG-0049 does not hold: a builtin type is made of `{name}`, and the language \
             declares no type of that name"
        );
        Self::resolved(
            DeclarationIdentity::Builtin { name: name.clone() },
            name,
            arguments,
            reference_role,
            span,
        )
    }

    pub fn constant(
        value: impl Into<String>,
        spelling: impl Into<String>,
        span: SourceSpan,
    ) -> Self {
        Self::resolved(DeclarationIdentity::constant(value), spelling, Vec::new(), None, span)
    }
}

impl DeclarationIdentity {
    pub fn generic_parameter(owner: impl Into<String>, name: impl Into<String>) -> Self {
        Self::GenericParameter { owner: owner.into(), name: name.into() }
    }
}

fn normalize_const_value(value: &str) -> String {
    let compact = value.replace('_', "");
    let split = compact.find(|character: char| character.is_ascii_alphabetic());
    let (digits, suffix) = split.map_or((compact.as_str(), ""), |index| compact.split_at(index));
    let normalized_digits = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
        .and_then(|hex| u128::from_str_radix(hex, 16).ok())
        .map(|number| number.to_string())
        .or_else(|| digits.parse::<u128>().ok().map(|number| number.to_string()))
        .unwrap_or_else(|| digits.to_owned());
    format!("{normalized_digits}{suffix}")
}

/// Structural identity for a nominal type application.
///
/// Source spans, ownership roles, facade paths, and call-site metadata are
/// intentionally excluded from this value.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TypeIdentity {
    identity: Option<DeclarationId>,
    name: String,
    arguments: Vec<TypeIdentity>,
}

impl TypeIdentity {
    pub fn from_type_name(type_name: &TypeName) -> Self {
        Self {
            identity: type_name.resolved,
            name: type_name.name.clone(),
            arguments: type_name.arguments.iter().map(Self::from_type_name).collect(),
        }
    }

    pub fn from_verb_application(name: &str, arguments: &[TypeName]) -> Self {
        Self {
            identity: None,
            name: name.to_owned(),
            arguments: arguments.iter().map(Self::from_type_name).collect(),
        }
    }

    pub fn key(&self) -> String {
        let mut key = String::new();
        self.write_key(&mut key);
        key
    }

    fn write_key(&self, output: &mut String) {
        write_canonical_key(self.identity, &self.name, &self.arguments, output, Self::write_key);
    }

    /// Whether it is a type that names its declaration; the application of a verb names none.
    pub(crate) fn names_declaration(&self) -> bool {
        self.identity.is_some()
    }

    pub fn verb_key(&self) -> String {
        if self.arguments.is_empty() {
            return self.identity.map_or_else(|| self.name.clone(), DeclarationId::key);
        }
        let name = self.identity.map_or_else(|| self.name.clone(), DeclarationId::key);
        format!(
            "{}[{}]",
            name,
            self.arguments.iter().map(Self::verb_key).collect::<Vec<_>>().join(",")
        )
    }
}

/// Writes `identity[argument,...]` without intermediate allocations.
fn write_canonical_key<T>(
    identity: Option<DeclarationId>,
    name: &str,
    arguments: &[T],
    output: &mut String,
    write_argument: fn(&T, &mut String),
) {
    let identity = identity.unwrap_or_else(|| {
        panic!("internal compiler error: unresolved type identity `{name}` reached type key")
    });
    output.push_str(identity.canonical_key());
    if arguments.is_empty() {
        return;
    }
    output.push('[');
    for (index, argument) in arguments.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write_argument(argument, output);
    }
    output.push(']');
}

impl TypeName {
    pub fn canonical_key(&self) -> String {
        let mut key = String::new();
        self.write_canonical_key(&mut key);
        key
    }

    fn write_canonical_key(&self, output: &mut String) {
        write_canonical_key(
            self.resolved,
            &self.name,
            &self.arguments,
            output,
            Self::write_canonical_key,
        );
    }

    pub fn spelling_key(&self) -> String {
        if self.arguments.is_empty() {
            return self.name.clone();
        }
        format!(
            "{}[{}]",
            self.name,
            self.arguments.iter().map(Self::spelling_key).collect::<Vec<_>>().join(",")
        )
    }

    /// Canonical key for compiler-internal lookup tables and caches.
    pub fn canonical_lookup_key(&self) -> String {
        assert!(
            self.resolved.is_some(),
            "unresolved TypeName `{}` reached canonical lookup",
            self.name
        );
        self.canonical_key()
    }

    /// The name of a type that two modules declare in a native symbol, built
    /// from its identity; `None` for every other type, which a symbol names by
    /// its bare declaration name. The spelling of a shared type carries the
    /// module path its importer knows (`left::Header`), so a symbol is built
    /// from the canonical package and module instead.
    ///
    /// REQ-CG-0020
    pub fn shared_symbol_name(&self) -> Option<String> {
        let DeclarationIdentity::Declaration(path) = self.resolved?.identity() else {
            return None;
        };
        let spelled = self.name.len() == path.module_path().len() + 2 + path.name().len()
            && self.name.starts_with(path.module_path())
            && self.name.ends_with(path.name())
            && self.name[path.module_path().len()..].starts_with("::");
        spelled.then(|| path.symbol_name())
    }

    /// Stable declaration-based name for ABI and runtime symbol contracts.
    /// REQ-CG-0012, REQ-CG-0020: a type that two modules declare is named by its
    /// identity, never by the alias an importer gave its package.
    pub fn stable_symbol_name(&self) -> String {
        let identity = self.resolved.unwrap_or_else(|| {
            panic!("unresolved type `{}` reached stable symbol naming", self.name)
        });
        let shared = self.shared_symbol_name();
        let name = match (&shared, identity.identity()) {
            (Some(shared), _) => shared.as_str(),
            (None, DeclarationIdentity::Declaration(path)) => path.name(),
            (None, DeclarationIdentity::Builtin { name })
            | (None, DeclarationIdentity::GenericParameter { name, .. }) => name,
            (None, DeclarationIdentity::Const { value }) => value,
            (None, DeclarationIdentity::Unknown { spelling }) => spelling,
        };
        if self.arguments.is_empty() {
            return name.to_owned();
        }
        format!(
            "{}[{}]",
            name,
            self.arguments.iter().map(Self::stable_symbol_name).collect::<Vec<_>>().join(",")
        )
    }

    pub fn identity(&self) -> TypeIdentity {
        TypeIdentity::from_type_name(self)
    }

    pub fn resolved_identity(&self) -> Option<&'static DeclarationIdentity> {
        self.resolved.map(DeclarationId::identity)
    }

    /// Whether the type is a type parameter or applies one, as in the body of a generic verb
    /// before it is specialized.
    pub fn names_type_parameter(&self) -> bool {
        self.resolved_identity().is_some_and(DeclarationIdentity::is_type_parameter)
            || self.arguments.iter().any(Self::names_type_parameter)
    }
}

#[cfg(test)]
mod tests {
    use super::{DeclarationIdentity, Role, TypeIdentity, TypeName};
    use crate::lexer::SourceSpan;

    fn type_name(name: &str, arguments: Vec<TypeName>, span: usize) -> TypeName {
        let identity = DeclarationIdentity::Builtin { name: name.to_owned() };
        let span = SourceSpan::new(span, span + name.len());
        TypeName::resolved(identity, name, arguments, None, span)
    }

    #[test]
    fn canonical_key_excludes_source_span_and_reference_role() {
        let mut first = type_name("Result", vec![type_name("Int", Vec::new(), 0)], 10);
        let mut second = type_name("Result", vec![type_name("Int", Vec::new(), 200)], 500);
        first.reference_role = Some(Role::Dat);
        second.reference_role = Some(Role::Abs);

        assert_eq!(first.canonical_key(), "builtin::Result[builtin::Int]");
        assert_eq!(first.canonical_key(), second.canonical_key());
    }

    #[test]
    fn canonical_key_preserves_ordered_generic_arguments() {
        let first = type_name(
            "Pair",
            vec![type_name("Int", Vec::new(), 0), type_name("Bool", Vec::new(), 10)],
            20,
        );
        let second = type_name(
            "Pair",
            vec![type_name("Bool", Vec::new(), 30), type_name("Int", Vec::new(), 40)],
            50,
        );

        assert_eq!(first.canonical_key(), "builtin::Pair[builtin::Int,builtin::Bool]");
        assert_eq!(second.canonical_key(), "builtin::Pair[builtin::Bool,builtin::Int]");
        assert_ne!(first.canonical_key(), second.canonical_key());
    }

    #[test]
    fn identity_is_a_structural_value_object() {
        let type_name = type_name("Result", vec![type_name("Int", Vec::new(), 0)], 10);
        let identity = TypeIdentity::from_type_name(&type_name);

        assert_eq!(identity.verb_key(), "builtin::Result[builtin::Int]");
        assert_eq!(identity, type_name.identity());
    }

    #[test]
    fn canonical_key_for_large_extent_is_bounded() {
        let large_type = type_name(
            "Array",
            vec![
                type_name("u8", Vec::new(), 0),
                TypeName::constant("1048576", "1048576", SourceSpan::new(3, 10)),
            ],
            0,
        );

        assert_eq!(large_type.canonical_key(), "builtin::Array[builtin::u8,const::1048576]");
        let small = type_name(
            "Array",
            vec![
                type_name("u8", Vec::new(), 0),
                TypeName::constant("4", "4", SourceSpan::new(3, 4)),
            ],
            0,
        );
        assert_eq!(large_type.canonical_key().len() - small.canonical_key().len(), 6);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReturnAccess {
    Owned,
    Abs,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReturnType {
    pub access: ReturnAccess,
    pub ty: TypeName,
    pub span: SourceSpan,
}

/// REQ-OWN-0106: whether an action whose signature declares the result type `result` returns a
/// value. A signature that declares no result, or `Void`, returns nothing; with any other type
/// the action hands a value of that type to its caller. The parser, the analysis and the
/// lowering of a body all ask here, so the answer is the same for every type.
pub(crate) fn returns_value(result: Option<&TypeName>) -> bool {
    result.is_some_and(|result| !result.holds_nothing())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GenericParam {
    pub name: String,
    pub kind: GenericParamKind,
    pub bound: Option<TypeName>,
    pub bounds: Vec<TypeName>,
    pub span: SourceSpan,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GenericParamKind {
    Type,
    Const { domain: TypeName },
}
