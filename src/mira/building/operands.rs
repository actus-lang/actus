//! How the parts of an action take part in it.

use std::collections::BTreeSet;

use crate::ast::{
    DispatchMode, Expr, HeldType, Holding, PrimitiveType, Role, TypeId, UnaryOp, primitive_type,
};
use crate::mira::action::{Constant, Operand, Parameter, Rvalue};
use crate::mira::body::LocalKind;
use crate::mira::place::{Part, Place, contents};
use crate::semantic::{NodeYield, parse_integer_magnitude};

use super::actions::Making;
use super::bodies::{BodyBuilder, Stop};
use super::choices::is_choice;
use super::places::is_place;
use super::scopes::Stay;

/// How a place takes the value that an expression hands over. A value is read in every one of
/// them (ADR-0126).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Taking {
    /// The place owns the value.
    Owned,
    /// The place observes a value of the type, when it names one: a box is observed as its
    /// contents where these are expected (REQ-STD-0020).
    Observed(Option<TypeId>),
    /// The place observes a value like the one before, for longer than the action: it is a slot of
    /// a value that the action makes.
    Kept(Option<TypeId>),
    /// The place is lent for the action, a value too. The type is that of what is lent, as for a
    /// place that observes.
    Lent(Option<TypeId>),
    /// The value is held the way that the expression hands it over.
    Whole,
    /// The place gets what is read where the value lies, and the value stays there.
    /// REQ-CG-0116
    Read,
}

impl Taking {
    /// How a place that holds `slot` takes its value.
    pub(super) fn of(slot: HeldType) -> Self {
        match slot.holding {
            Holding::Observed => Self::Observed(Some(slot.ty)),
            Holding::Owned | Holding::Lent => Self::Owned,
        }
    }

    /// How the slot `slot` of a value that an action makes takes its part.
    pub(super) fn of_part(slot: HeldType) -> Self {
        match Self::of(slot) {
            Self::Observed(ty) => Self::Kept(ty),
            taking => taking,
        }
    }

    /// Whether the value keeps its owner, and the place only reaches it.
    pub(super) fn reaches(self) -> bool {
        matches!(self, Self::Observed(_) | Self::Kept(_) | Self::Lent(_))
    }

    /// How long what an action makes for the place stays.
    fn stay(self) -> Stay {
        if matches!(self, Self::Kept(_)) { Stay::Turn } else { Stay::Scope }
    }

    /// The type that a place which only reaches its value expects, when it names one.
    fn expected(self) -> Option<TypeId> {
        match self {
            Self::Observed(ty) | Self::Kept(ty) | Self::Lent(ty) => ty,
            Self::Owned | Self::Whole | Self::Read => None,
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
        self.expected().is_none_or(|expected| expected == made)
    }

    /// How a temporary holds a value that is handed over as `held`, and how it takes it.
    pub(super) fn settled(self, held: HeldType) -> (HeldType, Self) {
        match self {
            Self::Owned | Self::Read => (held.owned(), self),
            Self::Observed(ty) | Self::Kept(ty) => {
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
    /// The operands of the action that makes one value of `parts`, in the order they are written.
    /// What a later part may change is settled before it.
    /// REQ-CG-0106
    pub(super) fn operands(&mut self, parts: &[(&Expr, Taking)]) -> Result<Vec<Operand>, Stop> {
        let mut operands = Vec::new();
        for (position, (part, taking)) in parts.iter().enumerate() {
            operands.push(match self.is_unsettled(part, &written_after(parts, position)) {
                true if matches!(taking, Taking::Observed(_)) && self.is_plain(part) => {
                    let (ty, span) = (self.value_of(part)?.ty, part.span());
                    let read = self.read_local(LocalKind::Temporary, ty, span);
                    self.give(Place::whole(read), (part, Taking::Read), span)?;
                    self.taken(Place::whole(read), *taking)
                }
                true => {
                    let local = self.temporary_value(part, *taking)?;
                    self.taken(Place::whole(local), *taking)
                }
                false => self.operand(part, *taking)?,
            });
        }
        Ok(operands)
    }

    /// The operands of a call with the arguments `parts`, in the order they are written. A value
    /// that a later part may change is settled before it. The place of a participant is settled,
    /// with the numbers of its elements, and the participant waits for the action.
    /// REQ-CG-0106, REQ-CG-0107, REQ-CG-0116
    pub(super) fn arguments(&mut self, parts: &[(&Expr, Taking)]) -> Result<Vec<Operand>, Stop> {
        let mut operands = Vec::new();
        let mut leaving = Vec::new();
        for (position, (part, taking)) in parts.iter().enumerate() {
            let held = self.value_of(part)?;
            // What has a drop contract takes part itself: a copy of it would be released again.
            let is_plain = self.is_plain(part) && !self.declarations.has_contract(held.ty);
            let is_read = self.body.is_value(held.ty) || is_plain;
            let waits = matches!(taking, Taking::Lent(_)) || !is_read;
            if waits || !self.is_unsettled(part, &written_after(parts, position)) {
                operands.push(self.operand(part, *taking)?);
                continue;
            }
            if self.body.is_value(held.ty) {
                let local = self.temporary_value(part, *taking)?;
                operands.push(self.taken(Place::whole(local), *taking));
                continue;
            }
            let place = self.place(part)?;
            let read = self.read_local(LocalKind::Temporary, held.ty, part.span());
            let value = Making::Value(Rvalue::Use(Operand::Read(place.clone())));
            self.put(Some(Place::whole(read)), value, part.span());
            operands.push(self.taken(Place::whole(read), *taking));
            if !taking.reaches() {
                leaving.push((place, held.ty, part.span()));
            }
        }
        for (place, ty, span) in leaving {
            let left = self.local(LocalKind::Temporary, (ty, Role::Erg), span);
            let value = Making::Value(Rvalue::Use(Operand::HandedOver(place)));
            self.put(Some(Place::whole(left)), value, span);
        }
        Ok(operands)
    }

    /// Whether `part` hands over an enum without a payload, which is read like a value.
    /// REQ-CG-0116
    fn is_plain(&self, part: &Expr) -> bool {
        matches!(self.handed(part.id()), NodeYield::Value(held)
            if self.declarations.is_plain_enum(held.ty))
    }

    /// Whether the place that `part` reads has to be read before the parts `later` are evaluated:
    /// one of them may change it or take it over, or stop the program before the place does. An
    /// arena that changes may leave every value that lies in it behind, whatever names the value.
    /// REQ-CG-0106
    pub(super) fn is_unsettled(&self, part: &Expr, later: &[&Expr]) -> bool {
        if !is_place(part) || self.constant(part).is_some() {
            return false;
        }
        let changed = later.iter().flat_map(|later| later.bindings_not_kept());
        let changed = changed.collect::<BTreeSet<_>>();
        part.place_root().is_some_and(|root| changed.contains(root))
            || part.is_element_place() && !later.iter().all(|later| later.is_harmless_value())
            || self.may_lie_in_an_arena(part) && changed.iter().any(|name| self.names_arena(name))
    }

    /// Whether `part` may be bytes that an arena has. A binding that holds a scalar or a `String`
    /// is a value of its own.
    /// REQ-CG-0124
    fn may_lie_in_an_arena(&self, part: &Expr) -> bool {
        !matches!(part, Expr::Identifier { .. })
            || !matches!(self.handed(part.id()), NodeYield::Value(held)
                if self.body.is_value(held.ty))
    }

    /// Whether `name` is a participant that is an arena or owns one.
    fn names_arena(&self, name: &str) -> bool {
        let local = self.named(name).and_then(|local| self.body.local(local));
        local.is_some_and(|local| self.declarations.holds_arena(local.ty))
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
                let observes = matches!(taking, Taking::Observed(_) | Taking::Kept(_));
                let taking = if observes { taking } else { Taking::Observed(None) };
                self.operand(expression, taking)
            }
            _ if self.takes_out(expression, taking) => {
                let read = self.temporary_value(expression, taking)?;
                Ok(self.taken(Place::whole(read), taking))
            }
            _ if is_place(expression) || matches!(expression, Expr::Try { .. }) => {
                self.part(expression, taking)
            }
            _ if is_choice(expression) && taking.reaches() => {
                let made = self.observed_choice(expression, taking.stay())?;
                Ok(self.taken(Place::whole(made), taking))
            }
            _ => {
                let made = self.made_value(expression, taking.stay())?;
                Ok(self.taken(Place::whole(made), taking))
            }
        }
    }

    /// Whether `expression` reads a part out of a value that nothing else holds, for a place that
    /// takes the part. The rest of the value ends with the read, before the next part of the action
    /// is evaluated.
    /// REQ-CG-0113, REQ-CLEAN-0040, REQ-CLEAN-0090
    fn takes_out(&self, expression: &Expr, taking: Taking) -> bool {
        let is_value = matches!(self.handed(expression.id()), NodeYield::Value(held)
            if self.body.is_value(held.ty));
        matches!(expression, Expr::FieldAccess { .. } | Expr::Index { .. })
            && expression.place_root().is_none()
            && (is_value || !taking.reaches())
    }

    /// The operand that the place `expression` is.
    pub(super) fn part(&mut self, expression: &Expr, taking: Taking) -> Result<Operand, Stop> {
        let place = self.place_staying(expression, taking.stay())?;
        Ok(self.taken(place, taking))
    }

    /// The value at `place` as `taking` takes it. Where the contents of a box are expected, they
    /// take part and not the box.
    /// REQ-CG-0099, REQ-STD-0020
    pub(super) fn taken(&self, place: Place, taking: Taking) -> Operand {
        let expected = taking.expected();
        let held = place.slot(&self.body).and_then(contents);
        let place = match held.filter(|held| Some(held.ty) == expected) {
            Some(contents) => place.then(Part::Contents, contents),
            None => place,
        };
        let is_value = place.slot(&self.body).is_some_and(|slot| self.body.is_value(slot.ty));
        let holding = place.held(&self.body).map(|held| held.holding);
        match taking {
            Taking::Read => Operand::Read(place),
            Taking::Lent(_) => Operand::Lent(place),
            _ if is_value => Operand::Read(place),
            Taking::Observed(_) | Taking::Kept(_) => Operand::Observed(place),
            Taking::Whole if holding == Some(Holding::Observed) => Operand::Observed(place),
            Taking::Owned | Taking::Whole => Operand::HandedOver(place),
        }
    }

    /// The value that `expression` has whenever it is evaluated; `None` when an action makes it or
    /// a participant holds it. A number under any number of `-` is one literal (REQ-CG-0055).
    /// REQ-CG-0066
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
                let negative = !negative && magnitude != 0;
                // No number below zero is one of an unsigned type. Only an instance has one here,
                // from a number that it is given, and the run stops where it is negated.
                let is_one = !negative || !is_unsigned(ty);
                is_one.then_some(Constant::Integer { magnitude, negative, ty })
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

/// Whether `ty` is an integer type without numbers below zero.
fn is_unsigned(ty: TypeId) -> bool {
    let name = HeldType { ty, holding: Holding::Owned }.language_name();
    let primitive = name.and_then(primitive_type);
    matches!(primitive, Some(PrimitiveType::Integer { signed: false, .. }))
}

/// The parts that are written after the one at `position`.
fn written_after<'e>(parts: &[(&'e Expr, Taking)], position: usize) -> Vec<&'e Expr> {
    parts[position + 1..].iter().map(|(later, _)| *later).collect()
}
