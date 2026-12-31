//! The participant that a `case` asks, after its judgement. The patterns of the arms are judged by
//! its type, and the actions of the `case` by the expression that names it.

use crate::ast::{EnumDef, Expr, TypeName};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::types::canonical_type_name;

/// The subject of a `case`: its expression, and the type that it hands over as the unit spells
/// it, `None` where it hands nothing over.
pub(super) struct Subject<'a> {
    pub(super) expression: &'a Expr,
    pub(super) type_name: Option<TypeName>,
}

impl Subject<'_> {
    /// How a message names the type of the subject, or `other` where nothing is handed over.
    pub(super) fn name_or(&self, other: &str) -> String {
        self.type_name.as_ref().map_or_else(|| other.to_owned(), canonical_type_name)
    }

    /// Whether the subject is a value that no participant has: a scalar, a `String` or `Void`.
    /// REQ-COPY-0017
    pub(super) fn is_value(&self) -> bool {
        self.type_name.as_ref().is_some_and(|ty| {
            let value = ty.names_scalar() || ty.name == "String" || ty.holds_nothing();
            value && ty.reference_role.is_none()
        })
    }
}

impl Analyzer {
    /// The subject `expression` of a `case`, which was judged.
    /// REQ-CG-0079, REQ-TYPE-0085
    pub(super) fn judged_subject<'a>(&self, expression: &'a Expr) -> Subject<'a> {
        let held = self.type_of(expression);
        let type_name = held.map(|held| self.spelled(held, expression.span()));
        Subject { expression, type_name }
    }

    /// The enum whose variants the patterns of `subject` name; `None` for a subject of any other
    /// type, a type parameter with the name of an enum included.
    /// REQ-TYPE-0081
    pub(super) fn subject_enum(&self, subject: &Subject<'_>) -> Option<&EnumDef> {
        self.named_enum(subject.type_name.as_ref()?)
    }
}
