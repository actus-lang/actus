//! What a call of `box` means: the parts of the value, and the value that is built of them in a
//! block of its own.

use crate::ast::{Argument, Expr, HeldType, WrittenValue};
use crate::lexer::SourceSpan;
use crate::mira::action::{BuiltValue, Operand, Origin, StatementKind, TerminatorKind};
use crate::mira::place::{Part, Place};

use super::actions::Making;
use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::operands::Taking;

/// How a value is written, before its parts are ready.
enum Written {
    Part,
    Struct {
        value: HeldType,
        fields: Vec<(String, Written)>,
    },
    /// A slot without bytes is `None`: its argument is evaluated, and nothing of it is stored.
    Variant {
        value: HeldType,
        variant: usize,
        slots: Vec<(Option<usize>, Written)>,
    },
    Zeroes {
        value: HeldType,
    },
}

/// The parts of a value in the order in which they are written, and how each one is taken.
type WrittenParts<'e> = Vec<(&'e Expr, Taking)>;

impl BodyBuilder<'_> {
    /// The value of the type `contents` that `arguments` gives to `box`, with its parts ready.
    /// REQ-STD-0019, REQ-CG-0106
    pub(super) fn boxed(
        &mut self,
        contents: HeldType,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Making, Stop> {
        let [argument] = arguments else {
            return Err(MissingRecord { what: "the value of a box", span }.into());
        };
        let mut parts = Vec::new();
        let written = self.written((&argument.expression, contents), &mut parts)?;
        let mut operands = self.operands(&parts)?.into_iter();
        let value = ready(written, &mut operands);
        let value = value.ok_or(MissingRecord { what: "a part of the value of a box", span })?;
        Ok(Making::Box { contents, value })
    }

    /// How `expression` writes the value for a slot that holds `slot`, whose parts go to `parts`.
    fn written<'e>(
        &self,
        (expression, slot): (&'e Expr, HeldType),
        parts: &mut WrittenParts<'e>,
    ) -> Result<Written, Stop> {
        let span = expression.span();
        let value = slot.owned();
        let in_parts = expression.written_value().filter(|_| {
            slot == value && !self.declarations.is_pack(slot.ty) && !self.body.is_value(slot.ty)
        });
        match in_parts {
            Some(WrittenValue::ZeroedArray) => Ok(Written::Zeroes { value }),
            Some(WrittenValue::Literal(given)) => {
                let mut fields = Vec::new();
                for field in given {
                    let slot = self.declarations.field(slot.ty, &field.name);
                    let slot =
                        slot.ok_or(MissingRecord { what: "the declaration of a field", span })?;
                    let part = self.written((&field.value, slot), parts)?;
                    fields.push((field.name.clone(), part));
                }
                Ok(Written::Struct { value, fields })
            }
            Some(WrittenValue::Variant { constructor, arguments, .. }) => {
                let named = self.variant_of(constructor, span)?;
                let mut slots = Vec::new();
                for (argument, place) in arguments.iter().zip(&named.slots) {
                    let slot = self.declarations.payload(slot.ty, named.variant, *place);
                    let slot =
                        slot.ok_or(MissingRecord { what: "the declaration of a slot", span })?;
                    let part = self.written((&argument.expression, slot), parts)?;
                    slots.push(((!slot.holds_nothing()).then_some(*place), part));
                }
                Ok(Written::Variant { value, variant: named.variant, slots })
            }
            None => {
                parts.push((expression, Taking::of_part(slot)));
                Ok(Written::Part)
            }
        }
    }

    /// Builds `value` in a block of its own and goes on behind that. Without a block, the owners
    /// that were to be its parts end there, the one whose slot is declared last first.
    /// REQ-STD-0022
    pub(super) fn build(
        &mut self,
        (contents, value): (HeldType, BuiltValue),
        result: Place,
        span: SourceSpan,
    ) {
        if self.open.is_none() {
            return;
        }
        let mut owners = Vec::new();
        self.owners(&value, &mut owners);
        let built = self.new_block();
        let refused = if owners.is_empty() { built } else { self.new_block() };
        let boxed = TerminatorKind::Box { contents, value, result, built, refused };
        self.terminate(boxed, span, Origin::Written);
        if !owners.is_empty() {
            self.enter(refused);
            for owner in owners.into_iter().rev() {
                self.act(StatementKind::End(owner), span, Origin::Written);
            }
            self.terminate(TerminatorKind::Goto(built), span, Origin::Written);
        }
        self.enter(built);
    }

    /// The parts of `value` that are handed over and whose end acts, in the order in which their
    /// slots are declared.
    fn owners(&self, value: &BuiltValue, owners: &mut Vec<Place>) {
        match value {
            BuiltValue::Part(Operand::HandedOver(place)) => {
                let acts = place.slot(&self.body).is_some_and(|held| self.ends_by_action(held.ty));
                owners.extend(acts.then(|| place.clone()));
            }
            BuiltValue::Struct { ty, fields } => {
                let declared = self.declarations.slots(*ty);
                let place = |name: &String| {
                    let named =
                        |part: &Part| matches!(part, Part::Field { name: field } if field == name);
                    declared.iter().position(|slot| named(&slot.part))
                };
                let mut fields = fields.iter().collect::<Vec<_>>();
                fields.sort_by_key(|(name, _)| place(name));
                fields.iter().for_each(|(_, part)| self.owners(part, owners));
            }
            BuiltValue::Variant { slots, .. } => {
                let mut slots = slots.iter().collect::<Vec<_>>();
                slots.sort_by_key(|(slot, _)| *slot);
                slots.iter().for_each(|(_, part)| self.owners(part, owners));
            }
            BuiltValue::Part(_) | BuiltValue::Zeroes { .. } => {}
        }
    }
}

/// The value that is written as `written`, whose next parts are the next ones of `operands`.
fn ready(written: Written, operands: &mut impl Iterator<Item = Operand>) -> Option<BuiltValue> {
    Some(match written {
        Written::Part => BuiltValue::Part(operands.next()?),
        Written::Zeroes { value } => BuiltValue::Zeroes { ty: value.ty },
        Written::Struct { value, fields } => {
            let fields =
                fields.into_iter().map(|(name, part)| Some((name, ready(part, operands)?)));
            BuiltValue::Struct { ty: value.ty, fields: fields.collect::<Option<_>>()? }
        }
        Written::Variant { value, variant, slots } => {
            let slots = slots.into_iter().map(|(slot, part)| Some((slot, ready(part, operands)?)));
            let slots = slots.collect::<Option<Vec<_>>>()?.into_iter();
            let slots = slots.filter_map(|(slot, part)| Some((slot?, part))).collect();
            BuiltValue::Variant { ty: value.ty, variant, slots }
        }
    })
}
