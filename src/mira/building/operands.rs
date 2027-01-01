//! How the parts of an action take part in it.

use crate::ast::{DispatchMode, Expr, HeldType, Holding, Role, TypeId, UnaryOp};
use crate::mira::action::{Constant, Operand, Parameter};
use crate::mira::place::{Part, Place};
use crate::semantic::{NodeYield, parse_integer_magnitude};

use super::bodies::{BodyBuilder, Stop};
use super::choices::is_choice;
use super::places::{contents, is_place};

/// How a place takes the value that an expression hands over. A scalar is read in every one of
/// them (ADR-0126).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Taking {
    /// The place owns the value.
    Owned,
    /// The place observes a value of the type, when it names one: a box is observed as its
    /// contents where these are expected (REQ-STD-0020).
    Observed(Option<TypeId>),
    /// The place is lent for the action, a scalar too. The type is that of what is lent, as for a
    /// place that observes.
    Lent(Option<TypeId>),
    /// The value is held the way that the expression hands it over.
    Whole,
}

impl Taking {
    /// How a place that holds `slot` takes its value.
    pub(super) fn of(slot: HeldType) -> Self {
        match slot.holding {
            Holding::Observed => Self::Observed(Some(slot.ty)),
            Holding::Owned | Holding::Lent => Self::Owned,
        }
    }

    /// How `parameter` takes its argument. The type of a dynamic participant is the one that is
    /// given.
    /// REQ-CG-0107
    pub(super) fn of_parameter(parameter: &Parameter) -> Self {
        let ty = (parameter.dispatch == DispatchMode::Static).then_some(parameter.ty);
        match parameter.role {
            Some(Role::Abs) | None => Self::Observed(ty),
            Some(Role::Ins) => Self::Lent(ty),
            Some(Role::Erg | Role::Dat) => Self::Owned,
        }
    }

    /// Whether a value of the type `made` lies as it is where it is taken like this. A box does
    /// not where its contents are expected.
    /// REQ-STD-0020
    pub(super) fn takes_directly(self, made: TypeId) -> bool {
        match self {
            Self::Observed(Some(expected)) | Self::Lent(Some(expected)) => expected == made,
            Self::Observed(None) | Self::Lent(None) | Self::Owned | Self::Whole => true,
        }
    }

    /// How a temporary holds a value that is handed over as `held`, and how it takes it.
    pub(super) fn settled(self, held: HeldType) -> (HeldType, Self) {
        match self {
            Self::Owned => (held.owned(), self),
            Self::Observed(ty) => {
                let ty = ty.unwrap_or(held.ty);
                (HeldType { ty, holding: Holding::Observed }, self)
            }
            Self::Lent(ty) => {
                let ty = ty.unwrap_or(held.ty);
                (HeldType { ty, holding: Holding::Lent }, self)
            }
            Self::Whole if held.holding == Holding::Observed => (held, Self::Observed(None)),
            Self::Whole => (held.owned(), Self::Owned),
        }
    }
}

impl BodyBuilder<'_> {
    /// The operands of one action, which takes `parts` in the order they are written. What a later
    /// part may change is settled before it.
    /// REQ-CG-0106
    pub(super) fn operands(&mut self, parts: &[(&Expr, Taking)]) -> Result<Vec<Operand>, Stop> {
        let mut operands = Vec::new();
        for (position, (part, taking)) in parts.iter().enumerate() {
            let later = parts[position + 1..].iter().map(|(later, _)| *later);
            let settled = self.is_unsettled(part, &later.collect::<Vec<_>>());
            operands.push(match settled {
                true => {
                    let local = self.temporary_value(part, *taking)?;
                    self.taken(Place::whole(local), *taking)
                }
                false => self.operand(part, *taking)?,
            });
        }
        Ok(operands)
    }

    /// Whether the place that `part` reads has to be read before the parts `later` are evaluated:
    /// one of them may change it, or stop the program before the place does.
    /// REQ-CG-0106
    pub(super) fn is_unsettled(&self, part: &Expr, later: &[&Expr]) -> bool {
        let changed =
            |root: &str| later.iter().any(|later| later.changed_bindings().contains(root));
        is_place(part)
            && self.constant(part).is_none()
            && (part.place_root().is_some_and(changed)
                || part.is_element_place() && !later.iter().all(|later| later.is_harmless_value()))
    }

    /// The operand that `expression` is for an action that takes it as `taking` says. An
    /// expression that makes a value leaves it in a temporary.
    /// REQ-CG-0099
    pub(super) fn operand(&mut self, expression: &Expr, taking: Taking) -> Result<Operand, Stop> {
        if let Some(constant) = self.constant(expression) {
            return Ok(Operand::Constant(constant));
        }
        match expression {
            Expr::Borrow { expression, .. } => {
                let ty = if let Taking::Observed(ty) = taking { ty } else { None };
                self.operand(expression, Taking::Observed(ty))
            }
            expression if is_place(expression) || matches!(expression, Expr::Try { .. }) => {
                let place = self.place(expression)?;
                Ok(self.taken(place, taking))
            }
            _ if is_choice(expression) && matches!(taking, Taking::Observed(_)) => {
                let made = self.observed_choice(expression)?;
                Ok(self.taken(Place::whole(made), taking))
            }
            _ => {
                let made = self.temporary_value(expression, Taking::Whole)?;
                Ok(self.taken(Place::whole(made), taking))
            }
        }
    }

    /// The value at `place` as `taking` takes it. Where the contents of a box are expected, they
    /// take part and not the box.
    /// REQ-CG-0099, REQ-STD-0020
    pub(super) fn taken(&self, place: Place, taking: Taking) -> Operand {
        let expected = if let Taking::Observed(ty) | Taking::Lent(ty) = taking { ty } else { None };
        let held = place.slot(&self.body).and_then(contents);
        let place = match held.filter(|held| Some(held.ty) == expected) {
            Some(contents) => place.then(Part::Contents, contents),
            None => place,
        };
        let is_scalar = place.slot(&self.body).is_some_and(|slot| self.body.is_scalar(slot.ty));
        let holding = place.held(&self.body).map(|held| held.holding);
        match taking {
            Taking::Lent(_) => Operand::Lent(place),
            _ if is_scalar => Operand::Read(place),
            Taking::Observed(_) => Operand::Observed(place),
            Taking::Whole if holding == Some(Holding::Observed) => Operand::Observed(place),
            Taking::Owned | Taking::Whole => Operand::HandedOver(place),
        }
    }

    /// The value that `expression` has whenever it is evaluated; `None` when an action makes it or
    /// a participant holds it. A number under any number of `-` is one literal (REQ-CG-0055).
    pub(super) fn constant(&self, expression: &Expr) -> Option<Constant> {
        let ty = match self.handed(expression.id()) {
            NodeYield::Value(held) => held.ty,
            _ => return None,
        };
        match expression {
            Expr::Integer { value, .. } => {
                let magnitude = parse_integer_magnitude(value)?;
                Some(Constant::Integer { magnitude, negative: false, ty })
            }
            Expr::Unary { operator: UnaryOp::Negate, expression, .. } => {
                expression.integer_literal()?;
                let Constant::Integer { magnitude, negative, ty } = self.constant(expression)?
                else {
                    return None;
                };
                Some(Constant::Integer { magnitude, negative: !negative && magnitude != 0, ty })
            }
            Expr::FloatLiteral { value, .. } => {
                let single =
                    HeldType { ty, holding: Holding::Owned }.language_name() == Some("f32");
                let number = match single {
                    true => f64::from(value.parse::<f32>().ok()?),
                    false => value.parse::<f64>().ok()?,
                };
                Some(Constant::Float { bits: number.to_bits(), ty })
            }
            Expr::BoolLiteral { value, .. } => Some(Constant::Bool { value: *value, ty }),
            Expr::StringLiteral { value, .. } => {
                Some(Constant::String { value: value.clone(), ty })
            }
            Expr::Identifier { name, .. } if self.named(name).is_none() => {
                Some(match self.declarations.constant(name) {
                    Some(constant) => Constant::Declared { constant, ty },
                    None => Constant::Parameter { name: name.clone(), ty },
                })
            }
            _ => None,
        }
    }
}
