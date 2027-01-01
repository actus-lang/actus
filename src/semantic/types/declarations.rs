//! How the analysis compares the type of a value with the type of the place that receives it.
//!
//! REQ-TYPE-0081: a type is compared by the declaration that it names and never by its spelling.

use std::collections::BTreeMap;

use crate::ast::{DeclarationId, DeclarationIdentity, Expr, HeldType, Holding, TypeId, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::{Analyzer, is_integer_type_name, is_unsigned_integer_type_name};
use crate::semantic::{NodeYield, UnhandledCarrier};

impl HeldType {
    /// Whether both types name the same declaration and each slot of the one holds the type that
    /// the slot of the other holds, in the same way. How the two values themselves are held is
    /// not compared: the role of the place that receives one says that.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn same_type(self, other: Self) -> bool {
        self.ty == other.ty
    }

    /// The name of the type when the language declares it; `None` for a type that a program
    /// declares and for a type parameter, whatever they are called.
    /// REQ-TYPE-0081
    pub(crate) fn language_name(self) -> Option<&'static str> {
        match self.ty.declaration().identity() {
            DeclarationIdentity::Builtin { name } => Some(name),
            _ => None,
        }
    }

    /// Whether the type is the type `name` of the language.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn is_language_type(self, name: &str) -> bool {
        self.language_name() == Some(name)
    }

    /// Whether the type is the `Bool` of the language.
    /// REQ-TYPE-0081
    pub(crate) fn is_bool(self) -> bool {
        self.is_language_type("Bool")
    }

    /// An owned `Bool` of the language: the value that a comparison and a `!` make.
    /// REQ-CG-0052, REQ-TYPE-0081
    pub(crate) fn owned_bool() -> Self {
        Self::of_language("Bool")
    }

    /// The value without bytes: what the instance of a generic verb that gives `Void` to a type
    /// parameter has of the type of that parameter.
    /// REQ-CG-0057
    pub(crate) fn owned_void() -> Self {
        Self::of_language("Void")
    }

    /// Whether the type is the `Void` of the language.
    /// REQ-CG-0056
    pub(crate) fn holds_nothing(self) -> bool {
        self.is_language_type("Void")
    }

    /// An owned value of the type `name` of the language, which has no type arguments.
    /// REQ-CG-0052
    pub(crate) fn of_language(name: &str) -> Self {
        let declaration = DeclarationIdentity::Builtin { name: name.to_owned() };
        let ty = TypeId::intern(DeclarationId::intern(declaration), &[]);
        Self { ty, holding: Holding::Owned }
    }

    /// The carrier of an outcome that the type is, a `Result` or an `Option` of the language.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn carrier(self) -> Option<UnhandledCarrier> {
        match self.language_name()? {
            "Result" => Some(UnhandledCarrier::Result),
            "Option" => Some(UnhandledCarrier::Option),
            _ => None,
        }
    }

    /// Whether the type is a floating type of the language.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn is_float(self) -> bool {
        matches!(self.language_name(), Some("f32" | "f64"))
    }

    /// Whether the type is an integer type of the language without a sign.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn is_unsigned_integer(self) -> bool {
        self.language_name().is_some_and(is_unsigned_integer_type_name)
    }

    /// Whether the type is an integer type of the language.
    /// REQ-TYPE-0081
    pub(crate) fn is_integer(self) -> bool {
        self.language_name().is_some_and(is_integer_type_name)
    }
}

/// How the unit that is judged spells the types that it and its modules declare. Two modules may
/// each declare a `Page`; one of them is spelled `shapes::Page` in the unit (REQ-TYPE-0027), and
/// under that name the tables of the analysis hold its declaration. The role that a `dynamic`
/// participant names is spelled the same way.
#[derive(Default)]
pub(crate) struct DeclaredTypes {
    spellings: BTreeMap<DeclarationId, String>,
}

impl DeclaredTypes {
    /// Keeps that the unit spells the type `declaration` as `spelling`.
    pub(crate) fn declare(&mut self, declaration: Option<DeclarationId>, spelling: &str) {
        if let Some(declaration) = declaration {
            self.spellings.insert(declaration, spelling.to_owned());
        }
    }

    /// Writes in `written`, at every depth, how the unit spells the type that it names. A type of
    /// the language, a type parameter and a capacity have one name everywhere.
    pub(crate) fn spell(&self, written: &mut TypeName) {
        let spelling = written.resolved.and_then(|named| self.spellings.get(&named));
        if let Some(spelling) = spelling {
            written.name.clone_from(spelling);
        }
        written.arguments.iter_mut().for_each(|argument| self.spell(argument));
    }
}

impl Analyzer {
    /// Whether `expression`, which the analysis has judged, is a `Buffer` of the language, owned or
    /// observed.
    /// REQ-CG-0079, REQ-TYPE-0081
    pub(in crate::semantic) fn is_buffer(&self, expression: &Expr) -> bool {
        self.type_of(expression).is_some_and(|held| held.is_language_type("Buffer"))
    }

    /// The type `held` of a record, written at `span` the way the unit spells it: so a message
    /// names it, and so it is looked up in the tables of the analysis.
    /// REQ-CG-0078
    pub(in crate::semantic) fn spelled(&self, held: HeldType, span: SourceSpan) -> TypeName {
        let mut written = held.type_name(span);
        self.declared_types.spell(&mut written);
        written
    }

    /// The type of what `expression`, which the analysis has judged, hands over, as the unit spells
    /// it; `None` when nothing is handed over.
    /// REQ-CG-0078, REQ-CG-0079
    pub(in crate::semantic) fn spelled_type(&self, expression: &Expr) -> Option<TypeName> {
        self.type_of(expression).map(|held| self.spelled(held, expression.span()))
    }

    /// How a message names the type of `expression`, which the analysis has judged: as the unit
    /// spells it, or `unknown` where nothing is handed over.
    /// REQ-CG-0078
    pub(in crate::semantic) fn found_name(&self, expression: &Expr) -> String {
        self.held_name(self.type_of(expression), expression.span())
    }

    /// [`Analyzer::found_name`] of a participant at `span` that `held` is the type of.
    /// REQ-CG-0078
    pub(in crate::semantic) fn held_name(
        &self,
        held: Option<HeldType>,
        span: SourceSpan,
    ) -> String {
        match held {
            Some(held) => canonical_type_name(&self.spelled(held, span)),
            None => "unknown".to_owned(),
        }
    }

    /// Whether `value`, which the analysis has judged, has the type `expected`. Where control
    /// leaves the value, the place judges the type that the form of the expression names
    /// (REQ-TYPE-0063). A participant without bytes is what a place of the type `Void` takes in the
    /// instance of a generic verb (REQ-CG-0057).
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn value_has_type(&self, expected: &TypeName, value: &Expr) -> bool {
        match self.type_of(value) {
            Some(found) => {
                self.compared_type(expected).is_some_and(|expected| expected.same_type(found))
            }
            None => {
                expected.holds_nothing() && self.recorded(value.id()) == Some(NodeYield::Nothing)
            }
        }
    }

    /// Whether a slot of the type `slot` takes `value`, which the analysis has judged: it has the
    /// type of the slot, and a slot that owns takes no participant that is only observed.
    /// REQ-TYPE-0087
    pub(in crate::semantic) fn slot_takes(&self, slot: &TypeName, value: &Expr) -> bool {
        let observes = slot.reference_role.is_some();
        self.value_has_type(slot, value) && (observes || !self.is_observed(value))
    }

    /// Whether `value`, which the analysis has judged, is a participant that is only observed, as
    /// the payload of an `Option[abs T]` is.
    /// REQ-VIEW-0112, REQ-CG-0079
    pub(in crate::semantic) fn is_observed(&self, value: &Expr) -> bool {
        self.type_of(value).is_some_and(|held| held.holding != Holding::Owned)
    }

    /// `written` as it is compared: a capacity that a constant names is its number.
    pub(in crate::semantic) fn compared_type(&self, written: &TypeName) -> Option<HeldType> {
        let mut written = written.clone();
        self.write_capacity_values(&mut written);
        HeldType::of(&written).ok()
    }

    /// How a message names the type `expected` of a place and the type of `value`, which is
    /// another one. Two types that the program spells alike differ in a type parameter with the
    /// name of a declared type, so there the message names the verb or the type that declares the
    /// parameter.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn mismatched_type_names(
        &self,
        expected: &TypeName,
        value: &Expr,
    ) -> (String, String) {
        match self.type_of(value) {
            Some(found) => differing_names(expected, &self.spelled(found, expected.span)),
            None => (canonical_type_name(expected), self.found_name(value)),
        }
    }
}

/// The type as the unit names it, with its role and the roles of its type arguments: the key of
/// the tables of the analysis and the text of a message, never what a comparison of types asks.
/// REQ-TYPE-0081
pub(in crate::semantic) fn canonical_type_name(type_name: &TypeName) -> String {
    let role = type_name
        .reference_role
        .as_ref()
        .map(|role| match role {
            crate::ast::Role::Abs => "abs ",
            crate::ast::Role::Ins => "ins ",
            crate::ast::Role::Erg => "erg ",
            crate::ast::Role::Dat => "dat ",
        })
        .unwrap_or("");
    if type_name.arguments.is_empty() {
        return format!("{role}{}", type_name.name);
    }
    format!(
        "{role}{}[{}]",
        type_name.name,
        type_name.arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",")
    )
}

/// How a message names the types `first` and `other`, which differ: as the program spells them,
/// or with the declarations of their type parameters where the program spells them alike.
/// REQ-TYPE-0081
pub(in crate::semantic) fn differing_names(first: &TypeName, other: &TypeName) -> (String, String) {
    let names = (canonical_type_name(first), canonical_type_name(other));
    if names.0 != names.1 {
        return names;
    }
    (
        canonical_type_name(&with_parameter_owners(first)),
        canonical_type_name(&with_parameter_owners(other)),
    )
}

/// `written` with every type parameter in it named with the declaration that has it: the
/// parameter `Page` of the verb `store` is `store::Page`.
fn with_parameter_owners(written: &TypeName) -> TypeName {
    let mut named = written.clone();
    if let Some(owner) = written.resolved_identity().and_then(DeclarationIdentity::parameter_owner)
    {
        named.name = format!("{owner}::{}", written.name);
    }
    named.arguments = written.arguments.iter().map(with_parameter_owners).collect();
    named
}
