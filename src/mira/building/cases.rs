//! What a `case` means: control goes on in the first arm that matches its subject and whose guard
//! holds.

use crate::ast::{BinaryOp, CaseBranch, Expr, HeldType, Holding, LiteralPattern, Pattern, Role};
use crate::lexer::SourceSpan;
use crate::mira::action::{
    Constant, Operand, Origin, Rvalue, StatementKind, TagArm, TerminatorKind,
};
use crate::mira::body::{LocalId, LocalKind};
use crate::mira::place::{Part, Place};
use crate::semantic::{NodeYield, parse_integer_magnitude, sub_patterns};

use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::choices::{Label, Receiver};
use super::operands::Taking;
use super::places::is_place;

/// What a pattern asks of the subject.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Asked {
    Variant(usize),
    Bool(bool),
    Integer(Constant),
    /// The pattern `_` matches whatever the subject is.
    Nothing,
}

/// The subject of a `case`, ready to be asked.
enum Subject {
    /// The enum at the place.
    Enum(Place),
    /// A scalar, and where the answer of a comparison with a number lies.
    Scalar { value: Operand, equal: Option<LocalId> },
    /// No pattern asks for anything.
    Unasked,
}

/// The arms of the `case` at `span`: what each of them asks, and the block that it begins in.
struct Arms {
    asked: Vec<Asked>,
    entries: Vec<Label>,
    span: SourceSpan,
}

impl Arms {
    /// The first arm from `from` on that matches a subject which is what `known` asks for. Of a
    /// subject that nothing is known of only `_` is sure to match.
    fn first(&self, from: usize, known: &Asked) -> Option<usize> {
        let matches = |place: &usize| {
            let asked = &self.asked[*place];
            *asked == Asked::Nothing || asked == known
        };
        (from..self.asked.len()).find(matches)
    }
}

impl BodyBuilder<'_> {
    /// The `case` at `span` over `subject`. The arm that is taken hands its value to `receiver`,
    /// and a `case dat` hands its subject over to the arm (`takes`).
    /// REQ-CG-0109
    pub(super) fn case(
        &mut self,
        (subject, branches): (&Expr, &[CaseBranch]),
        (receiver, takes): (&Receiver, bool),
        span: SourceSpan,
    ) -> Result<(), Stop> {
        if self.handed(subject.id()) != NodeYield::Nothing {
            self.value_of(subject)?;
        }
        let asked = branches.iter().map(|branch| self.asked(&branch.pattern, subject));
        let asked = asked.collect::<Result<Vec<_>, _>>()?;
        let subject = self.subject(subject, &asked)?;
        let mut arms = Arms { entries: vec![None; asked.len()], asked, span };
        let mut join = None;
        self.decide(&subject, &mut arms, 0)?;
        for (place, branch) in branches.iter().enumerate() {
            if !self.enter_label(arms.entries[place]) {
                continue;
            }
            if let Some(guard) = &branch.guard {
                self.guarded((guard, branch), &subject, (&mut arms, place))?;
            }
            if self.open.is_some() {
                self.in_scope(branch.span, |builder| {
                    builder.bind_payload(&branch.pattern, &subject, true)?;
                    if takes {
                        builder.take_rest(branch, &subject)?;
                    }
                    builder.case_arm(&branch.body, receiver)
                })?;
                self.go_to(&mut join, span);
            }
        }
        self.enter_label(join);
        Ok(())
    }

    fn asked(&self, pattern: &Pattern, subject: &Expr) -> Result<Asked, Stop> {
        Ok(match pattern {
            Pattern::Wildcard { .. } => Asked::Nothing,
            Pattern::Variant { id, span, .. } => {
                Asked::Variant(self.variant_of(*id, *span)?.variant)
            }
            Pattern::Literal { value: LiteralPattern::Bool(value), .. } => Asked::Bool(*value),
            Pattern::Literal { value: LiteralPattern::Integer { value, .. }, span, .. } => {
                let digits = value.trim_start_matches('-');
                let magnitude = parse_integer_magnitude(digits);
                let magnitude = magnitude
                    .ok_or(MissingRecord { what: "the number of a pattern", span: *span })?;
                let negative = digits.len() < value.len() && magnitude != 0;
                let ty = self.held_by(subject.id(), subject.span())?.ty;
                Asked::Integer(Constant::Integer { magnitude, negative, ty })
            }
        })
    }

    /// Evaluates the subject `expression` once. Its guards only read, so nothing changes it until
    /// an arm is taken.
    fn subject(&mut self, expression: &Expr, asked: &[Asked]) -> Result<Subject, Stop> {
        if asked.iter().any(|asked| matches!(asked, Asked::Variant(_))) {
            return self.place(expression).map(Subject::Enum);
        }
        if asked.iter().all(|asked| *asked == Asked::Nothing) {
            return self.unread(expression).map(|()| Subject::Unasked);
        }
        let is_name = matches!(expression, Expr::Identifier { .. });
        let value = match is_place(expression) && !is_name {
            true => {
                let settled = self.temporary_value(expression, Taking::Owned)?;
                Operand::Read(Place::whole(settled))
            }
            false => self.operand(expression, Taking::Owned)?,
        };
        let compares = asked.iter().any(|asked| matches!(asked, Asked::Integer(_)));
        let equal = compares.then(|| {
            let held = (HeldType::owned_bool().ty, Role::Erg);
            self.local(LocalKind::Temporary, held, expression.span())
        });
        Ok(Subject::Scalar { value, equal })
    }

    /// Goes on in the first of the arms from `from` on that matches the subject. An arm behind a
    /// `_` is reached only from the guard of that one.
    /// REQ-CG-0109
    fn decide(&mut self, subject: &Subject, arms: &mut Arms, from: usize) -> Result<(), Stop> {
        let any = arms.first(from, &Asked::Nothing);
        let asking = from..any.unwrap_or(arms.asked.len());
        match subject {
            Subject::Enum(place) => self.decide_variant(place, arms, (asking, any)),
            Subject::Scalar { value, equal: Some(equal) } => {
                self.decide_number((value, *equal), arms, (asking, any));
            }
            Subject::Scalar { value, equal: None } => {
                let holds = arms.first(from, &Asked::Bool(true));
                let fails = arms.first(from, &Asked::Bool(false));
                match (holds, fails) {
                    (Some(holds), Some(fails)) if holds != fails => {
                        let then = self.label(&mut arms.entries[holds]);
                        let otherwise = self.label(&mut arms.entries[fails]);
                        let condition = value.clone();
                        let switch = TerminatorKind::SwitchBool { condition, then, otherwise };
                        self.terminate(switch, arms.span, Origin::Conditional(arms.span));
                    }
                    (Some(taken), _) | (_, Some(taken)) => {
                        self.go_to(&mut arms.entries[taken], arms.span);
                    }
                    (None, None) => {}
                }
            }
            Subject::Unasked => {
                if let Some(any) = any {
                    self.go_to(&mut arms.entries[any], arms.span);
                }
            }
        }
        match self.open {
            Some(_) => {
                Err(MissingRecord { what: "the arm that a `case` ends in", span: arms.span }.into())
            }
            None => Ok(()),
        }
    }

    /// Asks the enum at `place` for its variant.
    fn decide_variant(
        &mut self,
        place: &Place,
        arms: &mut Arms,
        (asking, any): (std::ops::Range<usize>, Option<usize>),
    ) {
        let mut variants: Vec<TagArm> = Vec::new();
        for arm in asking {
            let Asked::Variant(variant) = arms.asked[arm] else { continue };
            if variants.iter().all(|known| known.variant != variant) {
                let block = self.label(&mut arms.entries[arm]);
                variants.push(TagArm { variant, block });
            }
        }
        let otherwise = any.map(|any| self.label(&mut arms.entries[any]));
        let kind = match (variants.is_empty(), otherwise) {
            (true, Some(otherwise)) => TerminatorKind::Goto(otherwise),
            _ => TerminatorKind::SwitchTag { subject: place.clone(), arms: variants, otherwise },
        };
        self.terminate(kind, arms.span, Origin::Conditional(arms.span));
    }

    /// Compares `value` with one number after another.
    fn decide_number(
        &mut self,
        (value, equal): (&Operand, LocalId),
        arms: &mut Arms,
        (asking, any): (std::ops::Range<usize>, Option<usize>),
    ) {
        let origin = Origin::Conditional(arms.span);
        let mut numbers: Vec<(usize, Constant)> = Vec::new();
        for arm in asking {
            if let Asked::Integer(number) = &arms.asked[arm]
                && numbers.iter().all(|(_, known)| known != number)
            {
                numbers.push((arm, number.clone()));
            }
        }
        let count = numbers.len();
        for (place, (arm, number)) in numbers.into_iter().enumerate() {
            let (left, right) = (value.clone(), Operand::Constant(number));
            let value = Rvalue::Binary { operator: BinaryOp::Equals, left, right };
            let target = Place::whole(equal);
            self.act(StatementKind::Assign { target, value }, arms.span, origin);
            let condition = Operand::Read(Place::whole(equal));
            let then = self.label(&mut arms.entries[arm]);
            let mut next = None;
            let otherwise = match any.filter(|_| place + 1 == count) {
                Some(any) => self.label(&mut arms.entries[any]),
                None => self.label(&mut next),
            };
            let switch = TerminatorKind::SwitchBool { condition, then, otherwise };
            self.terminate(switch, arms.span, origin);
            if let Some(next) = next {
                self.enter(next);
            }
        }
        if let Some(any) = any.filter(|_| count == 0) {
            self.go_to(&mut arms.entries[any], arms.span);
        }
    }

    /// Asks the `guard` of the arm at `place`, which only observes the payload: the arm takes it
    /// when the guard holds. Where it does not, the next arm that matches is asked.
    /// REQ-CG-0109, REQ-OWN-0012
    fn guarded(
        &mut self,
        (guard, branch): (&Expr, &CaseBranch),
        subject: &Subject,
        (arms, place): (&mut Arms, usize),
    ) -> Result<(), Stop> {
        let (mut holds, mut fails) = (None, None);
        let asks = |builder: &mut Self| {
            builder.bind_payload(&branch.pattern, subject, false)?;
            builder.condition(guard, (&mut holds, &mut fails), branch.span)
        };
        let (observed, built) = self.within(branch.span, asks);
        built?;
        for (label, goes_on) in [(fails, true), (holds, false)] {
            if !self.enter_label(label) {
                continue;
            }
            self.end_storage(&observed);
            if goes_on {
                match arms.asked[place].clone() {
                    Asked::Nothing => self.decide(subject, arms, place + 1)?,
                    known => {
                        let next = arms.first(place + 1, &known);
                        let next = next.ok_or(MissingRecord {
                            what: "the arm behind a guard",
                            span: branch.span,
                        })?;
                        self.go_to(&mut arms.entries[next], arms.span);
                    }
                }
            }
        }
        Ok(())
    }

    /// Binds what `pattern` names of the payload. The arm takes it as its bindings say (`takes`),
    /// and a guard observes it. Nothing is read for a slot that holds nothing.
    /// REQ-CG-0052, REQ-CG-0109, REQ-CG-0057
    fn bind_payload(
        &mut self,
        pattern: &Pattern,
        subject: &Subject,
        takes: bool,
    ) -> Result<(), Stop> {
        let (Pattern::Variant { payload, id, span, .. }, Subject::Enum(subject)) =
            (pattern, subject)
        else {
            return Ok(());
        };
        let named = self.variant_of(*id, *span)?.clone();
        let unknown = MissingRecord { what: "the declaration of a slot", span: *span };
        let ty = subject.slot(&self.body).ok_or(unknown)?.ty;
        for (written, slot) in sub_patterns(payload).into_iter().zip(named.slots) {
            let binding = written.binding;
            if binding.name == "_" {
                continue;
            }
            let held = self.held_by(binding.id, binding.span)?;
            let declared = self.declarations.payload(ty, named.variant, slot).ok_or(unknown)?;
            let part = Part::Payload { variant: named.variant, slot };
            let (role, taking) = match Taking::of(held) {
                Taking::Owned if takes => (Role::Dat, Taking::Owned),
                _ => (Role::Abs, Taking::Observed(Some(held.ty))),
            };
            let value = Rvalue::Use(match declared.holds_nothing() {
                true => Operand::Constant(Constant::nothing()),
                false => self.taken(subject.clone().then(part, declared), taking),
            });
            let kind = LocalKind::Binding { name: binding.name.clone() };
            let local = self.local(kind, (held.ty, role), binding.span);
            let target = Place::whole(local);
            self.act(StatementKind::Assign { target, value }, binding.span, Origin::Written);
            self.name(&binding.name, local);
        }
        Ok(())
    }

    /// Takes what the arm `branch` of a `case dat` does not name: the payload
    /// slots that own something, or the whole subject where the arm knows no variant or a drop
    /// contract ends it whole. They are participants without a name that come after the named ones,
    /// so they end before them, and before what the arm declares.
    /// REQ-CG-0109, REQ-CG-0112, REQ-CLEAN-0001
    fn take_rest(&mut self, branch: &CaseBranch, subject: &Subject) -> Result<(), Stop> {
        let Subject::Enum(subject) = subject else { return Ok(()) };
        let unknown = MissingRecord { what: "the type of a subject", span: branch.span };
        let held = subject.slot(&self.body).ok_or(unknown)?;
        if !self.ends_by_action(held.ty) {
            return Ok(());
        }
        let named = match &branch.pattern {
            Pattern::Variant { payload, id, span, .. } if !self.ends_by_contract(held.ty) => {
                Some((payload, self.variant_of(*id, *span)?.clone()))
            }
            _ => None,
        };
        let Some((payload, named)) = named else {
            self.take_unnamed(subject.clone(), branch.span);
            return Ok(());
        };
        for (written, slot) in sub_patterns(payload).into_iter().zip(named.slots) {
            let declared = self.declarations.payload(held.ty, named.variant, slot);
            let declared = declared.ok_or(unknown)?;
            let owned = declared.holding == Holding::Owned && self.ends_by_action(declared.ty);
            if written.binding.name == "_" && owned {
                let part = Part::Payload { variant: named.variant, slot };
                self.take_unnamed(subject.clone().then(part, declared), written.binding.span);
            }
        }
        Ok(())
    }

    fn take_unnamed(&mut self, place: Place, span: SourceSpan) {
        let Some(held) = place.slot(&self.body) else { return };
        let target = Place::whole(self.unnamed((held.ty, Role::Dat), span));
        let value = Rvalue::Use(Operand::HandedOver(place));
        self.act(StatementKind::Assign { target, value }, span, Origin::Written);
    }
}
