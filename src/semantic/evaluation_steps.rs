//! The steps that a statement becomes before analysis, when a nested `?` in it
//! may leave the verb in the middle of the statement (`nested_tries`).
//!
//! What is written before such a part is evaluated before it (REQ-CG-0038).
//! The values that the statement has made by then are bound to generated `erg`
//! locals, ordinary owners, and the exit list of the `?` releases the ones
//! that are live there (REQ-CLEAN-0043).

use std::collections::HashSet;

use crate::ast::{Expr, Role, Stmt, TypeName};

use super::declared_parts::Gives;
use super::generated_locals::NormalizationContext;
use super::nested_tries::expression_span;

/// How a part of an expression takes part in it. The type that a part is
/// expected at is `None` when the declarations do not give one.
#[derive(Clone, Debug)]
pub(super) enum PartUse {
    /// Its value, a scalar, is read where it is written.
    Scalar(Option<TypeName>),
    /// An operand of `==` or `!=`: a scalar, or an enum that stays where it is.
    Compared,
    /// It hands a value over to the field or the payload that takes it.
    Owned(Option<TypeName>),
    /// It is observed or lent: a view field, or an argument that names its
    /// participant.
    Participant,
    /// A value that a call takes over: the one it makes, or a place, which is
    /// handed over when the call acts.
    Argument(Option<TypeName>),
}

impl PartUse {
    fn expected(&self) -> Option<&TypeName> {
        match self {
            Self::Scalar(expected) | Self::Owned(expected) | Self::Argument(expected) => {
                expected.as_ref()
            }
            Self::Compared | Self::Participant => None,
        }
    }
}

/// The statements that run before the statement being rewritten.
pub(super) struct Steps<'a, 'context> {
    pub(super) context: &'a mut NormalizationContext<'context>,
    pub(super) statements: Vec<Stmt>,
}

impl Steps<'_, '_> {
    /// Binds `value` to a new generated `erg` local and leaves the read of it.
    pub(super) fn bind(&mut self, value: &mut Expr) {
        self.bind_as(value, None);
    }

    /// [`Steps::bind`] for a value expected at `expected`, which gives the
    /// literals in the arms of a conditional value their type. The view that a
    /// verb gives is observed by an `abs` local.
    fn bind_as(&mut self, value: &mut Expr, expected: Option<&TypeName>) {
        let span = expression_span(value);
        let name = self.context.generated_name();
        let mut held = std::mem::replace(value, Expr::Identifier { name: name.clone(), span });
        let mut role = Role::Erg;
        if self.context.declared.gives(&held) == Gives::View {
            role = Role::Abs;
            held = Expr::Borrow { expression: Box::new(held), span };
        }
        let conditional = matches!(held, Expr::If { .. } | Expr::Case { .. });
        let expected = expected.filter(|_| conditional);
        self.statements.push(Stmt::OwnerDecl {
            role,
            name,
            ty: expected.map(TypeName::spelling),
            resolved_type: expected.cloned(),
            initializer: held,
            span,
        });
    }

    /// Settles `part`, which is written before a step that changes the
    /// bindings `changed`: what makes a value or reads an element is bound,
    /// and so is the read of a scalar that the step changes, and what a field
    /// or a payload takes over, which it takes where it is written. Any other
    /// place stays where it is, and is read or handed over when the statement
    /// acts.
    /// REQ-CG-0038, REQ-CG-0039, REQ-OWN-0094
    pub(super) fn settle(
        &mut self,
        part: &mut Expr,
        part_use: &PartUse,
        changed: &HashSet<String>,
    ) {
        if part.is_compile_time_constant() || self.context.names_constant(part) {
            return;
        }
        match part {
            Expr::Grouping { expression, .. } => self.settle(expression, part_use, changed),
            Expr::Borrow { expression, .. } => {
                self.settle(expression, &PartUse::Participant, changed)
            }
            _ if part.place_root().is_some() => self.settle_place(part, part_use, changed),
            _ => self.bind_as(part, part_use.expected()),
        }
    }

    fn settle_place(&mut self, place: &mut Expr, part_use: &PartUse, changed: &HashSet<String>) {
        let reads_changed = place.place_root().is_some_and(|root| changed.contains(root));
        match part_use {
            PartUse::Scalar(_) if reads_changed || place.is_element_place() => self.bind(place),
            PartUse::Compared if reads_changed => self.bind(place),
            PartUse::Owned(_) => self.bind(place),
            _ => self.settle_place_indexes(place, changed),
        }
    }

    fn settle_place_indexes(&mut self, place: &mut Expr, changed: &HashSet<String>) {
        match place {
            Expr::Index { target, index, .. } => {
                self.settle_place_indexes(target, changed);
                self.settle(index, &PartUse::Scalar(None), changed);
            }
            Expr::Grouping { expression: object, .. } | Expr::FieldAccess { object, .. } => {
                self.settle_place_indexes(object, changed)
            }
            _ => {}
        }
    }

    /// How each part of `expression` takes part in it.
    pub(super) fn part_uses(&self, expression: &Expr) -> Vec<PartUse> {
        match expression {
            Expr::Binary { operator, .. } if operator.is_comparison() => {
                vec![PartUse::Compared; 2]
            }
            Expr::Index { .. } => vec![PartUse::Participant, PartUse::Scalar(None)],
            Expr::StructLit { name, fields, .. } => fields
                .iter()
                .map(|field| self.context.declared.field_use(name, &field.name))
                .collect(),
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                self.context.declared.payload_uses(enum_type, variant, arguments)
            }
            Expr::Call { callee, arguments, .. }
                if !callee.starts_with(|first: char| first.is_ascii_uppercase()) =>
            {
                self.context.declared.argument_uses(callee, arguments)
            }
            Expr::Call { arguments, .. } => vec![PartUse::Owned(None); arguments.len()],
            _ => vec![PartUse::Scalar(None); expression.evaluated_parts().len()],
        }
    }
}
