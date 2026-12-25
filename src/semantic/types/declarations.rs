//! How the analysis compares the type of a value with the type of the place that receives it.
//!
//! REQ-TYPE-0081: a type is compared by the declaration that it names and never by its spelling.

use std::collections::BTreeMap;

use crate::ast::{DeclarationId, DeclarationIdentity, Expr, HeldType, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::analyzer::{Analyzer, canonical_type_name};

impl HeldType {
    /// Whether both types name the same declaration and each slot of the one holds the type that
    /// the slot of the other holds, in the same way. How the two values themselves are held is
    /// not compared: the role of the place that receives one says that.
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn same_type(self, other: Self) -> bool {
        self.ty == other.ty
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
    pub(in crate::semantic) fn declare(
        &mut self,
        declaration: Option<DeclarationId>,
        spelling: &str,
    ) {
        if let Some(declaration) = declaration {
            self.spellings.insert(declaration, spelling.to_owned());
        }
    }

    /// Writes in `written`, at every depth, how the unit spells the type that it names. A type of
    /// the language, a type parameter and a capacity have one name everywhere.
    fn spell(&self, written: &mut TypeName) {
        let spelling = written.resolved.and_then(|named| self.spellings.get(&named));
        if let Some(spelling) = spelling {
            written.name.clone_from(spelling);
        }
        written.arguments.iter_mut().for_each(|argument| self.spell(argument));
    }
}

impl Analyzer {
    /// The type `held` of a record, written at `span` the way the unit spells it: so a message
    /// names it, and so it is looked up in the tables of the analysis.
    /// REQ-CG-0078
    pub(in crate::semantic) fn spelled(&self, held: HeldType, span: SourceSpan) -> TypeName {
        let mut written = held.type_name(span);
        self.declared_types.spell(&mut written);
        written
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

    /// `written` as it is compared: a capacity that a constant names is its number.
    pub(in crate::semantic) fn compared_type(&self, written: &TypeName) -> Option<HeldType> {
        let mut written = written.clone();
        self.normalize_array_capacities(&mut written).ok()?;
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
            None => {
                let found = self.expression_type_name(value);
                (canonical_type_name(expected), found.unwrap_or_else(|| "unknown".to_owned()))
            }
        }
    }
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
