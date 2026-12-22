//! The steps that a statement becomes before analysis, when a part of it may
//! leave the verb or the loop in the middle of the statement: a nested `?`
//! (`nested_tries`), or an arm of a conditional value that ends with `return`,
//! `break` or `continue`.
//!
//! What is written before such a part is evaluated before it (REQ-CG-0038).
//! The values that the statement has made by then belong to it, so they are
//! bound to generated `erg` locals, ordinary owners, and the exit list of
//! the part that leaves releases the ones that are live there (REQ-CLEAN-0043,
//! REQ-CLEAN-0091).

use std::collections::BTreeSet;

use crate::ast::{Expr, Role, Stmt, TypeName};

use super::conditional_reads::{is_conditional_value, observe_chosen, reads_chosen_element};
use super::generated_locals::NormalizationContext;
use super::tries::expression_span;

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
    /// An argument that a call observes: a participant, or a value that the call alone observes
    /// and that ends after it.
    Observed,
    /// A value that a call takes over: the one it makes, or a place, which is
    /// handed over when the call acts.
    Argument(Option<TypeName>),
    /// The value or the place that an index reads an element of.
    Base,
}

impl PartUse {
    fn expected(&self) -> Option<&TypeName> {
        match self {
            Self::Scalar(expected) | Self::Owned(expected) | Self::Argument(expected) => {
                expected.as_ref()
            }
            Self::Compared | Self::Participant | Self::Observed | Self::Base => None,
        }
    }
}

/// The statements that run before the statement being rewritten.
pub(super) struct Steps<'a, 'context> {
    pub(in crate::semantic) context: &'a mut NormalizationContext<'context>,
    pub(in crate::semantic) statements: Vec<Stmt>,
}

impl Steps<'_, '_> {
    /// Binds `value` to a new generated `erg` local and leaves the read of it.
    pub(in crate::semantic) fn bind(&mut self, value: &mut Expr) {
        self.bind_as(value, &PartUse::Scalar(None));
    }

    /// [`Steps::bind`] for a value that takes part as `part_use`. The type it
    /// is expected at gives the literals in the arms of a conditional value
    /// their type, and the view that a verb gives is observed by an `abs`
    /// local, as is what a conditional chooses for a view.
    /// REQ-VIEW-0109
    pub(super) fn bind_as(&mut self, value: &mut Expr, part_use: &PartUse) {
        let observed = matches!(part_use, PartUse::Participant | PartUse::Observed);
        let chosen = observed && is_conditional_value(value);
        let views = chosen || self.context.declared.gives_view(value, part_use);
        self.bind_in_role(value, part_use.expected(), views);
    }

    /// [`Steps::bind_as`] with a local that observes the value when `views`
    /// holds, and owns it otherwise.
    ///
    /// REQ-CG-0048: the value keeps its identity as the initializer of the
    /// local; the read of the local, its declaration and the `ref` before a
    /// value that is observed are new nodes.
    fn bind_in_role(&mut self, value: &mut Expr, expected: Option<&TypeName>, views: bool) {
        let span = expression_span(value);
        let name = self.context.generated_name();
        let read = Expr::Identifier { name: name.clone(), span, id: self.context.node_id() };
        let mut held = std::mem::replace(value, read);
        let mut role = Role::Erg;
        if views {
            role = Role::Abs;
            observe_chosen(&mut held, &mut self.context.node_ids);
            held = Expr::Borrow { expression: Box::new(held), span, id: self.context.node_id() };
        }
        let conditional = matches!(held, Expr::If { .. } | Expr::Case { .. });
        let expected = expected.filter(|_| conditional);
        self.statements.push(Stmt::OwnerDecl {
            origin: crate::ast::BindingOrigin::Analysis,
            role,
            name,
            ty: expected.map(TypeName::spelling),
            resolved_type: expected.cloned(),
            initializer: held,
            span,
            id: self.context.node_id(),
        });
    }

    /// Settles `part`, which is written before a step that changes the
    /// bindings `changed`: what makes a value or reads an element is bound,
    /// and so is the read of a scalar that the step changes, and what a field
    /// or a payload takes over, which it takes where it is written. Any other
    /// place stays where it is, and is read or handed over when the statement
    /// acts.
    /// REQ-CG-0038, REQ-CG-0039, REQ-OWN-0094
    pub(in crate::semantic) fn settle(
        &mut self,
        part: &mut Expr,
        part_use: &PartUse,
        changed: &BTreeSet<String>,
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
            _ => self.hold(part, part_use),
        }
    }

    fn settle_place(&mut self, place: &mut Expr, part_use: &PartUse, changed: &BTreeSet<String>) {
        let reads_changed = place.place_root().is_some_and(|root| changed.contains(root));
        match part_use {
            PartUse::Scalar(_) if reads_changed || place.is_element_place() => self.bind(place),
            PartUse::Compared if reads_changed => self.bind(place),
            PartUse::Owned(_) if !self.context.names_generated_local(place) => self.bind(place),
            _ => self.settle_place_indexes(place, changed),
        }
    }

    fn settle_place_indexes(&mut self, place: &mut Expr, changed: &BTreeSet<String>) {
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

    /// Binds every value that `expression` has made when a part of it leaves
    /// the verb or the loop, so that the exit releases it: a value that a part
    /// before the one that leaves makes, and a place that such a part hands
    /// over to a field or a payload. What is written before one of them is
    /// settled before it.
    /// REQ-CLEAN-0091, REQ-CG-0038
    fn hold_owners(&mut self, expression: &mut Expr) {
        let uses = self.part_uses(expression);
        let held = self.held_parts(expression, &uses);
        let steps = self.steps_of(expression, &held);
        let Some(last) = steps.iter().rposition(|step| *step) else { return };
        let parts = expression.evaluated_parts_mut();
        let changes = parts.iter().map(|part| part.changed_bindings()).collect::<Vec<_>>();
        for (index, part) in parts.into_iter().enumerate().take(last + 1) {
            self.hold_owners(part);
            if held[index] {
                self.hold(part, &uses[index]);
            } else if index < last {
                let later = changes[index + 1..=last].iter().flatten().cloned().collect();
                self.settle(part, &uses[index], &later);
            }
        }
    }

    /// [`Steps::hold_owners`] for the values that a statement evaluates, in
    /// this order: the ones before one that becomes steps are settled first.
    /// REQ-CLEAN-0091, REQ-CG-0038
    pub(super) fn hold_all(&mut self, values: Vec<&mut Expr>) {
        let Some(last) = values.iter().rposition(|value| self.holds_owners(value)) else { return };
        let changes = values.iter().map(|value| value.changed_bindings()).collect::<Vec<_>>();
        for (index, value) in values.into_iter().enumerate().take(last + 1) {
            self.hold_owners(value);
            if index < last {
                let later = changes[index + 1..=last].iter().flatten().cloned().collect();
                self.settle(value, &PartUse::Scalar(None), &later);
            }
        }
    }

    /// Whether each part of `expression` is bound because a later one leaves,
    /// and so is a conditional value whose element an index that acts selects.
    /// REQ-CLEAN-0091, REQ-CG-0036
    fn held_parts(&self, expression: &Expr, uses: &[PartUse]) -> Vec<bool> {
        let parts = expression.evaluated_parts();
        if reads_chosen_element(expression) {
            return vec![true, false];
        }
        let last = parts.iter().rposition(|part| part.may_leave()).unwrap_or(0);
        parts
            .into_iter()
            .enumerate()
            .map(|(index, part)| index < last && self.is_held(part, &uses[index]))
            .collect()
    }

    /// Whether holding the owners of `expression` makes a step of each part.
    fn steps_of(&self, expression: &Expr, held: &[bool]) -> Vec<bool> {
        let parts = expression.evaluated_parts().into_iter().zip(held);
        parts.map(|(part, held)| *held || self.holds_owners(part)).collect()
    }

    /// Whether [`Steps::hold_owners`] makes steps of `expression`.
    pub(super) fn holds_owners(&self, expression: &Expr) -> bool {
        let held = self.held_parts(expression, &self.part_uses(expression));
        self.steps_of(expression, &held).contains(&true)
    }

    fn is_held(&self, part: &Expr, part_use: &PartUse) -> bool {
        let part = part.ungrouped();
        if part.is_compile_time_constant() || self.context.names_constant(part) {
            return false;
        }
        let makes_owner = self.context.declared.makes_owner(part);
        match part_use {
            PartUse::Argument(_) | PartUse::Observed => makes_owner,
            PartUse::Base => part.place_root().is_none(),
            PartUse::Scalar(_) | PartUse::Compared | PartUse::Participant => false,
            PartUse::Owned(_) if self.context.names_generated_local(part) => false,
            PartUse::Owned(_) => {
                makes_owner
                    || part.place_root().is_some()
                    || matches!(part, Expr::If { .. } | Expr::Case { .. })
            }
        }
    }

    fn hold(&mut self, part: &mut Expr, part_use: &PartUse) {
        match (part, part_use) {
            (Expr::Grouping { expression, .. }, _) => self.hold(expression, part_use),
            // The element of the value that a conditional chooses is only read.
            (part @ (Expr::If { .. } | Expr::Case { .. }), PartUse::Base) => {
                self.bind_in_role(part, None, true)
            }
            (part, _) => self.bind_as(part, part_use),
        }
    }

    /// How each part of `expression` takes part in it.
    pub(super) fn part_uses(&self, expression: &Expr) -> Vec<PartUse> {
        match expression {
            Expr::Binary { operator, .. } if operator.is_comparison() => {
                vec![PartUse::Compared; 2]
            }
            Expr::Index { .. } => vec![PartUse::Base, PartUse::Scalar(None)],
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
