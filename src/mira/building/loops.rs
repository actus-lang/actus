//! What the loops mean: a block that control comes back to, and the paths that leave it.

use crate::ast::{BinaryOp, Block, DeclarationIdentity, Expr, ForBinding, HeldType, Role, TypeId};
use crate::lexer::SourceSpan;
use crate::mira::action::{Constant, Operand, Origin, Rvalue, StatementKind, TerminatorKind};
use crate::mira::body::{LocalId, LocalKind};
use crate::mira::place::{Place, contents};
use crate::semantic::parse_integer_magnitude;

use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::choices::Label;
use super::operands::Taking;

/// A loop that is open.
pub(super) struct OpenLoop {
    /// How many scopes were open where the loop began. A path that leaves a turn leaves the others.
    pub(super) scopes: usize,
    /// Where the next turn is made ready.
    next: Label,
    /// Behind the loop.
    exit: Label,
}

/// The way that a path leaves a turn of a loop before the turn ends.
#[derive(Clone, Copy)]
pub(super) enum Leaving {
    Break,
    Continue,
}

/// The number that a `for` counts with.
struct Counter {
    index: LocalId,
    /// Whether the next number is one of the loop.
    more: LocalId,
    ty: TypeId,
    span: SourceSpan,
}

impl BodyBuilder<'_> {
    /// Repeats `body` until a path leaves it.
    /// REQ-CG-0110
    pub(super) fn endless_loop(&mut self, body: &Block) -> Result<(), Stop> {
        let origin = Origin::Loop(body.span);
        let turn = self.new_block();
        self.terminate(TerminatorKind::Goto(turn), body.span, origin);
        self.enter(turn);
        let OpenLoop { exit, .. } = self.turn(body, (Some(turn), None))?;
        self.terminate(TerminatorKind::Goto(turn), body.span, origin);
        self.enter_label(exit);
        Ok(())
    }

    /// Counts from `start` while the number is below `end`, which is evaluated once. A body that
    /// changes the number leaves the loop when the number is no longer below `end`: the one after
    /// it is only made where it is a number of the type.
    /// REQ-CG-0110
    pub(super) fn range_loop(
        &mut self,
        binding: &ForBinding,
        (start, end): (&Expr, &Expr),
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        self.in_scope(span, |builder| {
            let counter = builder.counter(binding, span)?;
            let target = Place::whole(counter.index);
            builder.give(target, (start, Taking::Owned), start.span())?;
            let end = match builder.constant(end) {
                Some(constant) => Operand::Constant(constant),
                None => {
                    let settled = builder.temporary_value(end, Taking::Owned)?;
                    Operand::Read(Place::whole(settled))
                }
            };
            let header = builder.new_block();
            let origin = Origin::Loop(span);
            builder.terminate(TerminatorKind::Goto(header), span, origin);
            builder.enter(header);
            let (mut turn, mut exit) = (None, None);
            builder.go_on_below(&counter, &end, (&mut turn, &mut exit));
            builder.enter_label(turn);
            builder.name(&binding.name, counter.index);
            let OpenLoop { next, mut exit, .. } = builder.counted_turn(body, exit)?;
            if builder.enter_label(next) {
                if body.first_change(&binding.name).is_some() {
                    let mut step = None;
                    builder.go_on_below(&counter, &end, (&mut step, &mut exit));
                    builder.enter_label(step);
                }
                builder.step(&counter);
                builder.terminate(TerminatorKind::Goto(header), span, origin);
            }
            builder.enter_label(exit);
            Ok(())
        })
    }

    /// Counts the elements of the array `collection`, which has at least one. Only how many there
    /// are is read, and the number behind the last one is never made, because the type of the
    /// index may not have it.
    /// REQ-CG-0110, REQ-TYPE-0074
    pub(super) fn array_loop(
        &mut self,
        binding: &ForBinding,
        collection: &Expr,
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        self.in_scope(span, |builder| {
            let held = builder.value_of(collection)?;
            if !collection.is_harmless_value() {
                builder.in_scope(collection.span(), |builder| builder.unread(collection))?;
            }
            let counter = builder.counter(binding, span)?;
            let origin = Origin::Loop(span);
            let first = Constant::Integer { magnitude: 0, negative: false, ty: counter.ty };
            let value = Rvalue::Use(Operand::Constant(first));
            let target = Place::whole(counter.index);
            builder.act(StatementKind::Assign { target, value }, span, origin);
            let last = builder.last_index(contents(held).unwrap_or(held), &counter)?;
            let turn = builder.new_block();
            builder.terminate(TerminatorKind::Goto(turn), span, origin);
            builder.enter(turn);
            builder.name(&binding.name, counter.index);
            let OpenLoop { next, mut exit, .. } = builder.counted_turn(body, None)?;
            if builder.enter_label(next) {
                let mut step = None;
                builder.go_on_below(&counter, &last, (&mut step, &mut exit));
                builder.enter_label(step);
                builder.step(&counter);
                builder.terminate(TerminatorKind::Goto(turn), span, origin);
            }
            builder.enter_label(exit);
            Ok(())
        })
    }

    /// The number of the last element of `array`, in the type that `counter` counts with.
    fn last_index(&mut self, array: HeldType, counter: &Counter) -> Result<Operand, Stop> {
        let Counter { ty, span, .. } = *counter;
        let capacity = array.ty.arguments().get(1).map(|held| held.ty.declaration().identity());
        let name = match capacity {
            Some(DeclarationIdentity::Const { value }) => {
                let last = parse_integer_magnitude(value).and_then(|number| number.checked_sub(1));
                let magnitude =
                    last.ok_or(MissingRecord { what: "the last element of an array", span })?;
                let last = Constant::Integer { magnitude, negative: false, ty };
                return Ok(Operand::Constant(last));
            }
            Some(DeclarationIdentity::GenericParameter { name, .. }) => name.clone(),
            _ => return Err(MissingRecord { what: "the capacity of an array", span }.into()),
        };
        let origin = Origin::Loop(span);
        let size = HeldType::of_language("Usize").ty;
        let [last, index] = [size, ty]
            .map(|ty| Place::whole(self.local(LocalKind::Temporary, (ty, Role::Erg), span)));
        let capacity = Operand::Constant(Constant::Parameter { name, ty: size });
        let one = Constant::Integer { magnitude: 1, negative: false, ty: size };
        let (operator, right) = (BinaryOp::Subtract, Operand::Constant(one));
        let value = Rvalue::Binary { operator, left: capacity, right };
        self.act(StatementKind::Assign { target: last.clone(), value }, span, origin);
        let value = Rvalue::Cast { operand: Operand::Read(last), target: ty };
        self.act(StatementKind::Assign { target: index.clone(), value }, span, origin);
        Ok(Operand::Read(index))
    }

    fn counter(&mut self, binding: &ForBinding, span: SourceSpan) -> Result<Counter, Stop> {
        let ty = self.held_by(binding.id, binding.span)?.ty;
        let kind = LocalKind::Binding { name: binding.name.clone() };
        let index = self.local(kind, (ty, Role::Erg), binding.span);
        let held = (HeldType::owned_bool().ty, Role::Erg);
        let more = self.local(LocalKind::Temporary, held, span);
        Ok(Counter { index, more, ty, span })
    }

    /// Goes on in the first of the two blocks while the number of `counter` is below `bound`, and
    /// in the second one otherwise.
    fn go_on_below(
        &mut self,
        counter: &Counter,
        bound: &Operand,
        (below, otherwise): (&mut Label, &mut Label),
    ) {
        let Counter { index, more, span, .. } = *counter;
        let (left, operator) = (Operand::Read(Place::whole(index)), BinaryOp::LessThan);
        let value = Rvalue::Binary { operator, left, right: bound.clone() };
        let target = Place::whole(more);
        self.act(StatementKind::Assign { target, value }, span, Origin::Loop(span));
        let then = self.label(below);
        let otherwise = self.label(otherwise);
        let condition = Operand::Read(Place::whole(more));
        let switch = TerminatorKind::SwitchBool { condition, then, otherwise };
        self.terminate(switch, span, Origin::Loop(span));
    }

    /// Makes the next number. It is below the bound of the loop or is the bound itself, so the type
    /// has it.
    fn step(&mut self, counter: &Counter) {
        let Counter { index, ty, span, .. } = *counter;
        let target = Place::whole(index);
        let one = Constant::Integer { magnitude: 1, negative: false, ty };
        let (left, right) = (Operand::Read(target.clone()), Operand::Constant(one));
        let value = Rvalue::Binary { operator: BinaryOp::Add, left, right };
        self.act(StatementKind::Assign { target, value }, span, Origin::Loop(span));
    }

    /// One turn of a loop that counts and that ends at `exit`. A path that reaches the end of `body`
    /// goes on where the next number is made.
    fn counted_turn(&mut self, body: &Block, exit: Label) -> Result<OpenLoop, Stop> {
        let mut left = self.turn(body, (None, exit))?;
        if self.open.is_some() {
            let next = self.label(&mut left.next);
            self.terminate(TerminatorKind::Goto(next), body.span, Origin::Loop(body.span));
        }
        Ok(left)
    }

    /// One turn of a loop whose next one is made ready at `next` and that ends at `exit`, as far as
    /// a path leads there already. The loop that is given back has the blocks that its paths name.
    fn turn(&mut self, body: &Block, (next, exit): (Label, Label)) -> Result<OpenLoop, Stop> {
        self.loops.push(OpenLoop { scopes: self.scopes.len(), next, exit });
        let built = self.block(body);
        let left = self.loops.pop();
        built?;
        left.ok_or(MissingRecord { what: "the loop of a turn", span: body.span }.into())
    }

    /// Leaves a turn of the innermost loop. The storage of every scope of the turn ends on the way.
    /// REQ-CG-0103, REQ-CG-0110
    pub(super) fn leave_turn(&mut self, leaving: Leaving, span: SourceSpan) -> Result<(), Stop> {
        let outside = MissingRecord { what: "the loop that a path leaves", span };
        let mut innermost = self.loops.pop().ok_or(outside)?;
        self.leave_scopes(innermost.scopes);
        let target = match leaving {
            Leaving::Break => self.label(&mut innermost.exit),
            Leaving::Continue => self.label(&mut innermost.next),
        };
        self.loops.push(innermost);
        self.terminate(TerminatorKind::Goto(target), span, Origin::Written);
        Ok(())
    }
}
