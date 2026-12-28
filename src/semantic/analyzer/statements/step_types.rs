//! The type that the value of a step is expected at. A `?` or an arm that leaves in the middle of
//! an expression makes steps of the values that are written before it, each bound to a generated
//! local (`normalization`). The step is written nowhere, so its value takes part where the program
//! wrote it: at the place that receives the expression, through the operators around it.

use crate::ast::{Argument, Expr, NodeId, Place, Stmt, StructFieldInit, TypeName};
use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::enums::payload_slots;

impl Analyzer {
    /// The type expected of the value of the step that `statement` declares, from the first of the
    /// statements `following` it that reads the step; `arm` is the type expected of the value that
    /// ends the block. `None` for a statement that the program wrote, and where the place names no
    /// type.
    /// REQ-TYPE-0079
    pub(super) fn step_type(
        &self,
        statement: &Stmt,
        following: &[Stmt],
        arm: Option<&TypeName>,
    ) -> Option<TypeName> {
        let Stmt::OwnerDecl { origin, name, resolved_type: None, .. } = statement else {
            return None;
        };
        if !origin.is_generated() {
            return None;
        }
        following.iter().enumerate().find_map(|(index, reader)| {
            let step = Step { name, before_reader: &following[..index] };
            let place = || self.type_received_by(reader, &following[index + 1..], arm);
            received_values(reader).into_iter().find_map(|value| self.type_at(value, &step, &place))
        })
    }

    /// The type of the place that receives the value of `statement`: a binding, the place of an
    /// assignment, the result of the verb, the number that a range counts with, or what an arm
    /// hands over. A step hands its value to the statement that reads it.
    fn type_received_by(
        &self,
        statement: &Stmt,
        following: &[Stmt],
        arm: Option<&TypeName>,
    ) -> Option<TypeName> {
        match statement {
            Stmt::OwnerDecl { resolved_type: Some(declared), .. } => Some(declared.clone()),
            Stmt::OwnerDecl { .. } => self.step_type(statement, following, arm),
            Stmt::Assignment { target, .. } | Stmt::CompoundAssignment { target, .. } => {
                self.assigned_place_type(target)
            }
            Stmt::Return { .. } => self.current_return_type_name.clone(),
            Stmt::ForRange { binding, .. } => binding.written_type.clone(),
            Stmt::Expression { .. } if following.is_empty() => arm.cloned(),
            _ => None,
        }
    }

    fn assigned_place_type(&self, target: &Place) -> Option<TypeName> {
        self.offered_type(&target.to_expr())
    }

    /// The type expected where `value`, which a place of the type `place` receives, reads `step`.
    fn type_at(
        &self,
        value: &Expr,
        step: &Step<'_>,
        place: &dyn Fn() -> Option<TypeName>,
    ) -> Option<TypeName> {
        match value {
            Expr::Identifier { name, .. } => (name == step.name).then(place)?,
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Borrow { expression, .. } => self.type_at(expression, step, place),
            Expr::Binary { left, operator, right, .. } if !operator.is_comparison() => {
                self.type_at(left, step, place).or_else(|| self.type_at(right, step, place))
            }
            Expr::StructLit { name, resolved_type, fields, .. } => {
                self.field_type_at((name, resolved_type.as_ref()), fields, step)
            }
            Expr::Constructor { enum_type, variant, arguments, id, .. } => {
                let built = enum_type.clone().or_else(place)?;
                self.payload_type_at((&built, variant), (*id, arguments), step)
            }
            Expr::Call { arguments, .. } => {
                let written = step.with_steps_before_reader(value);
                let expected = self.expected_arguments(&written, place);
                let expected = expected.unwrap_or_else(|| vec![None; arguments.len()]);
                arguments.iter().zip(expected).find_map(|(argument, expected)| {
                    self.type_at(&argument.expression, step, &|| expected.clone())
                })
            }
            // What the place expects is the result of the form, and not what its parts are.
            _ => {
                let parts = value.evaluated_parts();
                parts.into_iter().find_map(|part| self.type_at(part, step, &|| None))
            }
        }
    }

    fn field_type_at(
        &self,
        (name, resolved): (&str, Option<&TypeName>),
        fields: &[StructFieldInit],
        step: &Step<'_>,
    ) -> Option<TypeName> {
        fields.iter().find_map(|field| {
            let named = || TypeName::builtin(name.to_owned(), Vec::new(), None, field.span);
            let declared = || {
                let literal = resolved.cloned().unwrap_or_else(named);
                self.specialized_field_type(&literal, &field.name)
            };
            self.type_at(&field.value, step, &declared)
        })
    }

    fn payload_type_at(
        &self,
        (enum_type, variant): (&TypeName, &str),
        (constructor, arguments): (NodeId, &[Argument]),
        step: &Step<'_>,
    ) -> Option<TypeName> {
        let definition = self.enum_types.get(&enum_type.name)?;
        let variant = definition.variants.iter().find(|declared| declared.name == variant)?;
        let given = TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &enum_type.arguments,
            enum_type.span,
        );
        let given = given.ok()?;
        let slots = payload_slots::declared_slots(&variant.payload);
        let slots = slots.into_iter().map(|(name, slot)| (name, given.apply(slot)));
        let slots = slots.collect::<Vec<_>>();
        let holds = slots.iter().map(|(name, slot)| (name.as_str(), !slot.holds_nothing()));
        let names = payload_slots::argument_names(arguments);
        let places = self.judged_slots(constructor, &names, &holds.collect::<Vec<_>>()).ok()?;
        arguments.iter().zip(places).find_map(|(argument, place)| {
            let declared = || Some(slots[place?].1.clone());
            self.type_at(&argument.expression, step, &declared)
        })
    }
}

/// A step whose value is judged.
struct Step<'a> {
    /// The generated local that holds the value.
    name: &'a str,
    /// The statements between the step and the one that reads it, which the analysis has not
    /// judged: the steps of what the program writes beside the value.
    before_reader: &'a [Stmt],
}

impl Step<'_> {
    /// `reader` as the program wrote it, with the values of the later steps where they are read: a
    /// participant beside the step may say which action takes part, and what its types are.
    fn with_steps_before_reader(&self, reader: &Expr) -> Expr {
        let mut written = reader.clone();
        self.put_steps_back(&mut written);
        written
    }

    fn put_steps_back(&self, expression: &mut Expr) {
        if let Expr::Identifier { name: read, .. } = expression {
            let value = self.before_reader.iter().find_map(|statement| match statement {
                Stmt::OwnerDecl { origin, name, initializer, .. }
                    if origin.is_generated() && name == read =>
                {
                    Some(initializer.clone())
                }
                _ => None,
            });
            let Some(value) = value else { return };
            *expression = value;
        }
        expression.evaluated_parts_mut().into_iter().for_each(|part| self.put_steps_back(part));
    }
}

/// The values that `statement` evaluates itself, in which it may read a step.
fn received_values(statement: &Stmt) -> Vec<&Expr> {
    match statement {
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Assignment { value, .. }
        | Stmt::CompoundAssignment { value, .. }
        | Stmt::Return { value, .. }
        | Stmt::Expression { expression: value, .. }
        | Stmt::If { condition: value, .. } => vec![value],
        Stmt::ForRange { start, end, .. } => vec![start, end],
        _ => Vec::new(),
    }
}
