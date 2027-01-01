//! The place that an expression names: a participant, and the way to a part of it.

use crate::ast::{Expr, HeldType, Role};
use crate::lexer::SourceSpan;
use crate::mira::action::{Constant, Operand, Origin, Rvalue, StatementKind};
use crate::mira::body::LocalId;
use crate::mira::place::{Part, Place, contents};

use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::operands::Taking;
use super::scopes::Stay;

/// Whether `expression` reads a place: a name, a field or an element. The value that a field is
/// read from may be one that an action makes, and then the place lies in a temporary.
pub(super) fn is_place(expression: &Expr) -> bool {
    matches!(expression, Expr::Identifier { .. } | Expr::FieldAccess { .. } | Expr::Index { .. })
}

impl BodyBuilder<'_> {
    /// The place that `expression` names. The numbers of the elements on the way are evaluated in
    /// the order they are written.
    /// REQ-CG-0083
    pub(super) fn place(&mut self, expression: &Expr) -> Result<Place, Stop> {
        self.place_staying(expression, Stay::Scope)
    }

    /// The place that `expression` names. A value that an action makes for it stays as long as
    /// `stay` says.
    /// REQ-CG-0083, REQ-CLEAN-0093
    pub(super) fn place_staying(&mut self, expression: &Expr, stay: Stay) -> Result<Place, Stop> {
        let missing = |what| MissingRecord { what, span: expression.span() };
        match expression {
            Expr::Identifier { name, .. } => self
                .named(name)
                .map(Place::whole)
                .ok_or(missing("the participant of a name").into()),
            Expr::Borrow { expression, .. } => self.place_staying(expression, stay),
            Expr::FieldAccess { object, field, .. } => {
                let object = self.place_staying(object, stay)?;
                let object = self.opened(object);
                let owner = object.slot(&self.body).ok_or(missing("the type of an object"))?;
                let held = self.declarations.field(owner.ty, field);
                let held = held.ok_or(missing("the declaration of a field"))?;
                Ok(object.then(Part::Field { name: field.clone() }, held))
            }
            Expr::Try { expression, span, .. } => {
                let taken = self.tried(expression, *span)?;
                Ok(taken.unwrap_or_else(|| self.made_nothing(*span)))
            }
            Expr::Index { target, index, id, span } => {
                let target = self.place_staying(target, stay)?;
                let target = self.opened(target);
                let index = self.temporary_value(index, Taking::Owned)?;
                // Where there is no such element, the program names the element and not its number.
                self.body.locals[index.0].span = *span;
                let array = target.slot(&self.body).ok_or(missing("the type of an array"))?;
                let element = array.ty.arguments().first().copied();
                let element = element.map_or_else(|| self.held_by(*id, *span), Ok)?;
                Ok(target.then(Part::Element { index }, element))
            }
            _ => self.made_value(expression, stay).map(Place::whole),
        }
    }

    /// The contents of a box at `place`, whose parts are the parts of the box, and any other
    /// place itself.
    /// REQ-CG-0082
    fn opened(&self, place: Place) -> Place {
        match place.slot(&self.body).and_then(contents) {
            Some(contents) => place.then(Part::Contents, contents),
            None => place,
        }
    }

    /// A temporary that holds the value without bytes, where nothing is read for it.
    /// REQ-CG-0057
    fn made_nothing(&mut self, span: SourceSpan) -> Place {
        let held = (HeldType::owned_void().ty, Role::Erg);
        let made = Place::whole(self.temporary(Stay::Scope, held, span));
        let value = Rvalue::Use(Operand::Constant(Constant::nothing()));
        self.act(StatementKind::Assign { target: made.clone(), value }, span, Origin::Written);
        made
    }

    /// A temporary that holds the value of `expression`, for an action that takes it as `taking`
    /// says.
    pub(super) fn temporary_value(
        &mut self,
        expression: &Expr,
        taking: Taking,
    ) -> Result<LocalId, Stop> {
        self.settled_value(expression, (taking, Stay::Scope))
    }

    /// A temporary that holds the value which the action `expression` makes, as long as `stay`
    /// says.
    pub(super) fn made_value(&mut self, expression: &Expr, stay: Stay) -> Result<LocalId, Stop> {
        self.settled_value(expression, (Taking::Whole, stay))
    }

    fn settled_value(
        &mut self,
        expression: &Expr,
        (taking, stay): (Taking, Stay),
    ) -> Result<LocalId, Stop> {
        let held = self.value_of(expression)?;
        let (held, taking) = taking.settled(held);
        let role = held.holding.role().unwrap_or(Role::Erg);
        let local = self.temporary(stay, (held.ty, role), expression.span());
        self.give(Place::whole(local), (expression, taking), expression.span())?;
        Ok(local)
    }
}
