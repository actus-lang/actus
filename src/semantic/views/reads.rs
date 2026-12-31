use crate::ast::{Expr, Holding, Role, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use super::values::branch_arms;
use crate::semantic::NodeYield;
use crate::semantic::analyzer::{Analyzer, expression_span};
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::types::canonical_type_name;

impl Analyzer {
    /// Rejects reading a struct, enum, pack, array or resource BY VALUE through
    /// a path whose root is an `abs` view or an `ins` loan (bug #108,
    /// ADR-0124). A view is not an owner, so the read cannot move the value
    /// out, and nothing writes a copy, so the value would be shared silently.
    /// The check covers every place that stores or hands over a value: a
    /// return, an `erg` initializer, an assignment, a struct literal field, an
    /// enum payload and an `erg` or `dat` argument. It fires before the
    /// field is recorded as moved, so the view itself never ends up marked
    /// as moved (bug #113).
    ///
    /// Only a field or element path is judged: a plain view binding has its
    /// own diagnostics (`E1018`, `E1019`, `E1010`, `E1082`), a scalar read is
    /// a value (ADR-0124, bug #93), and a read by view (`abs`, `ref`, `case`
    /// on an `abs` subject, a method with `abs self`) never reaches this check.
    /// The error says whether `copy(value: abs path)` is the fix, which holds
    /// when the type of the path is a copy type.
    /// REQ-VIEW-0037: a struct, enum, pack, array or resource read by value through an `abs` view
    /// (`E1010`) or an `ins` loan (`E1082`) is rejected. REQ-DIAG-0003: the message names the path
    /// and the fix. REQ-VIEW-0038: a scalar is not judged. REQ-OWN-0083, BUG-0238: a field of a
    /// type parameter's type is judged like an aggregate. REQ-OWN-0086, BUG-0255: so is an
    /// element of a type parameter's type. REQ-VIEW-0100: a view is also what a call returns, and
    /// what a field on the way holds.
    pub(in crate::semantic) fn reject_move_out_of_view(
        &self,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if view_read_path(expression).is_none() {
            return Ok(());
        }
        let path = self.written_path(expression);
        let loan = match self.view_read_through(expression) {
            Some(Role::Ins) => true,
            Some(_) => false,
            None => return self.reject_move_out_of_element(expression, path, span),
        };
        // A field or an element whose type is a type parameter of the generic verb moves
        // like an aggregate, so its read by value through the view is judged too.
        if !self.moves_as_owned_value(expression) {
            return Ok(());
        }
        let copyable =
            self.spelled_type(expression).is_some_and(|type_name| self.type_is_copy(&type_name));
        Err(SemanticError { kind: SemanticErrorKind::MoveOutOfView { path, loan, copyable }, span })
    }

    /// The path `place` as the program wrote it: what the analysis bound to a step of the statement
    /// is named by the value that stands there.
    /// REQ-DIAG-0030
    pub(in crate::semantic) fn written_path(&self, place: &Expr) -> String {
        let path = path_prefix(place);
        let Some(root) = self.root_binding_index(place) else { return path };
        match path.strip_prefix(&self.model.bindings[root].name) {
            Some(part) if self.binding_is_generated(root) => self.written_name(root) + part,
            _ => path,
        }
    }

    /// The role, `abs` or `ins`, of the view that the path `expression` reads through: the
    /// binding or the result of a call that it starts from, or a field on the way. `None` when
    /// every part of the path belongs to an owner.
    /// REQ-VIEW-0037, REQ-VIEW-0100
    fn view_read_through(&self, expression: &Expr) -> Option<Role> {
        let object = match expression {
            Expr::FieldAccess { object, .. } => object,
            Expr::Index { target, .. } => target,
            Expr::Identifier { name, span, .. } => {
                let role = &self.model.bindings[self.named_binding(name, *span)?].role;
                return matches!(role, Role::Abs | Role::Ins).then(|| role.clone());
            }
            value => return self.abs_view_result(value).map(|_| Role::Abs),
        };
        let held = match object.as_ref() {
            Expr::FieldAccess { object, field, .. } => self.view_field_role(object, field),
            _ => None,
        };
        held.or_else(|| self.view_read_through(object))
    }

    /// The role of the field `field` of `object` when the field holds a view.
    pub(in crate::semantic) fn view_field_role(&self, object: &Expr, field: &str) -> Option<Role> {
        self.slot_role(&self.place_struct_type(object)?, field)
    }

    /// The role in which the field `field` of a value of the type `holder` observes what it is
    /// given: the one that its declaration writes, or the one of the type argument that it takes as
    /// it is given. `None` for a field that owns or is a value.
    /// REQ-OWN-0129, REQ-VIEW-0124
    pub(in crate::semantic) fn slot_role(&self, holder: &TypeName, field: &str) -> Option<Role> {
        match self.struct_field(&holder.name, field)?.role {
            StructFieldRole::Abs => Some(Role::Abs),
            StructFieldRole::Ins => Some(Role::Ins),
            StructFieldRole::Erg | StructFieldRole::Value => {
                self.specialized_field_type(holder, field)?.reference_role
            }
        }
    }

    /// Rejects reading a struct, enum, pack, array or resource BY VALUE out of
    /// an array element of an owner, directly (`xs[i]`) or through a field of
    /// the element (`xs[i].inner`), in every position that stores or hands
    /// over a value (bug #123, ADR-0124). The language does not track moves
    /// of single elements, so a move would leave the array releasing the
    /// element again at its own cleanup (bug #126), and a silent copy would
    /// share whatever the value owns. The element can be borrowed with `abs`,
    /// replaced in place by an assignment (ADR-0125), or, when its type is a
    /// copy type, duplicated with `copy(value: abs xs[i])`; the error says
    /// whether that copy is the fix. A scalar element is a value and is
    /// never judged.
    /// REQ-OWN-0031, REQ-OWN-0032: a by-value read of an array element is rejected in every
    /// position that stores or hands over a value (`E1010`). REQ-DIAG-0004: the message names the
    /// path and the fix. REQ-VIEW-0039: a scalar element is never judged. REQ-OWN-0056: the array
    /// stays the owner of its elements, so none moves out of it. REQ-CLEAN-0090: the array of
    /// a value that nothing holds is no exception. REQ-OWN-0087, BUG-0257: an element of a type
    /// parameter's type is judged like an aggregate.
    fn reject_move_out_of_element(
        &self,
        expression: &Expr,
        path: String,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !passes_through_element(expression) || !self.moves_as_owned_value(expression) {
            return Ok(());
        }
        let copyable =
            self.spelled_type(expression).is_some_and(|type_name| self.type_is_copy(&type_name));
        Err(SemanticError { kind: SemanticErrorKind::MoveOutOfElement(path, copyable), span })
    }

    /// Whether `expression` is a field or an element whose slot only observes a participant, which
    /// another owner keeps. A number and a `String` are values that no owner releases, so who holds
    /// one is not asked.
    /// REQ-OWN-0135
    pub(in crate::semantic) fn is_observed_part(&self, expression: &Expr) -> bool {
        matches!(expression, Expr::FieldAccess { .. } | Expr::Index { .. })
            && self.is_observed(expression)
            && !self.type_of(expression).is_some_and(|held| self.is_released_by_nobody(held))
    }

    /// How a message names the type of a place that owns what it holds and the type of `value`,
    /// when `value` is an element or a field that only observes: its slot is written with `abs`,
    /// as in `Array[abs Page, 2]`, or it is one of the arms of a conditional that is. The value
    /// stays with the participant that owns it, so no owner is made of it. `None` for every other
    /// value.
    /// REQ-OWN-0127
    pub(in crate::semantic) fn observed_part_types(
        &self,
        value: &Expr,
    ) -> Option<(String, String)> {
        let mut arms = Vec::new();
        branch_arms(value, None, &mut arms);
        let parts = arms.into_iter().map(|(arm, _)| arm);
        let mut parts =
            parts.filter(|arm| matches!(arm, Expr::FieldAccess { .. } | Expr::Index { .. }));
        let found = parts.find_map(|part| match self.recorded(part.id()) {
            Some(NodeYield::Value(held)) if held.holding == Holding::Observed => {
                Some(self.spelled(held, expression_span(part)))
            }
            _ => None,
        })?;
        let owned = TypeName { reference_role: None, ..found.clone() };
        Some((canonical_type_name(&owned), canonical_type_name(&found)))
    }
}

/// Whether a field or element path reads from an array element anywhere
/// along it; an index into a `Buffer` yields a byte, which is never judged.
fn passes_through_element(expression: &Expr) -> bool {
    match expression {
        Expr::Index { .. } => true,
        Expr::FieldAccess { object, .. } => passes_through_element(object),
        _ => false,
    }
}

/// The source spelling of a field or element path, such as `p.header`,
/// `o.items[0].inner` or `page().header`; `None` for an expression that reads
/// no field and no element. A non-literal index is written `[..]`.
/// REQ-CG-0062: the literal of an inlined constant can name `Int` or `Usize`, which are no
/// suffixes of a source and are not written.
fn view_read_path(expression: &Expr) -> Option<String> {
    match expression {
        Expr::FieldAccess { object, field, .. } => Some(format!("{}.{field}", path_prefix(object))),
        Expr::Index { target, index, .. } => {
            let element = match index.as_ref() {
                Expr::Integer { value, suffix, .. } => {
                    let written =
                        suffix.as_deref().filter(|name| !matches!(*name, "Int" | "Usize"));
                    format!("{value}{}", written.unwrap_or(""))
                }
                _ => "..".to_owned(),
            };
            Some(format!("{}[{element}]", path_prefix(target)))
        }
        _ => None,
    }
}

/// The source spelling of what a path starts from or passes through.
pub(in crate::semantic) fn path_prefix(expression: &Expr) -> String {
    match expression {
        Expr::Identifier { name, .. } => name.clone(),
        Expr::Call { callee, arguments, .. } if arguments.is_empty() => format!("{callee}()"),
        Expr::Call { callee, .. } => format!("{callee}(..)"),
        Expr::StructLit { name, .. } => format!("{name} {{ .. }}"),
        _ => view_read_path(expression).unwrap_or_else(|| "(..)".to_owned()),
    }
}
