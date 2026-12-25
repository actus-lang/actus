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

    /// Whether `value`, which the analysis has judged, has the type `expected`. A value that
    /// arrives has its type in its record (REQ-CG-0050). A value that control leaves has none, and
    /// the place judges the type that the form of the expression names (REQ-TYPE-0063).
    /// REQ-TYPE-0081
    pub(in crate::semantic) fn value_has_type(&self, expected: &TypeName, value: &Expr) -> bool {
        match self.recorded(value.id()) {
            Some(NodeYield::Value(found)) => {
                self.compared_type(expected).is_some_and(|expected| expected.same_type(found))
            }
            _ => self.expression_type_name(value).is_some_and(|found| {
                found == canonical_type_name(&TypeName { reference_role: None, ..expected.clone() })
            }),
        }
    }

    /// `written` as it is compared: a capacity that a constant names is its number.
    fn compared_type(&self, written: &TypeName) -> Option<HeldType> {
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
        let found = self.expression_type_name(value).unwrap_or_else(|| "unknown".to_owned());
        let spelled = canonical_type_name(expected);
        match self.recorded(value.id()) {
            Some(NodeYield::Value(other)) if found == spelled => (
                canonical_type_name(&with_parameter_owners(expected)),
                canonical_type_name(&with_parameter_owners(&self.spelled(other, expected.span))),
            ),
            _ => (spelled, found),
        }
    }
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
