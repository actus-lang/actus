//! What an `if`, an `&&` and an `||` mean: control goes on in one of several blocks, and the paths
//! that stay meet again.

use crate::ast::{
    BinaryOp, Block, CaseBody, CaseMode, Expr, HeldType, Holding, IfBranch, Role, Stmt, UnaryOp,
};
use crate::lexer::SourceSpan;
use crate::mira::action::{Constant, Operand, Origin, Rvalue, StatementKind, TerminatorKind};
use crate::mira::body::{BlockId, LocalId, LocalKind};
use crate::mira::place::Place;
use crate::semantic::NodeYield;

use super::bodies::{BodyBuilder, MissingRecord, Stop};
use super::observed_choices::Kept;
use super::operands::Taking;
use super::places::is_place;
use super::scopes::Stay;

/// What takes the value of an expression.
#[derive(Clone)]
pub(super) enum Receiver {
    /// The place takes it as `taking` says.
    Place { target: Place, taking: Taking },
    /// The action observes it, and these temporaries keep it for that.
    Kept(Kept),
    /// The caller does: the body ends.
    Caller,
    /// The expression is evaluated, and nothing takes its value.
    Nobody,
    /// Nothing does either, but the arm of an `if` hands its value over: it ends with the arm.
    /// REQ-CLEAN-0098
    Released,
}

/// A block that control may go on in. It is there as soon as one path names it.
/// REQ-CG-0100
pub(super) type Label = Option<BlockId>;

/// Whether `expression` chooses one of several arms.
pub(super) fn is_choice(expression: &Expr) -> bool {
    matches!(expression, Expr::If { .. } | Expr::Case { .. })
}

impl BodyBuilder<'_> {
    /// Hands the value of `expression` to `receiver`.
    fn received(
        &mut self,
        expression: &Expr,
        receiver: &Receiver,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        match receiver {
            Receiver::Place { target, taking } => {
                self.give(target.clone(), (expression, *taking), span)
            }
            Receiver::Kept(kept) => self.keep(expression, kept, span),
            Receiver::Caller => self.returned(expression, span),
            Receiver::Nobody => self.unread(expression),
            Receiver::Released if is_choice(expression) => self.choice(expression, receiver),
            Receiver::Released => match self.handed(expression.id()) {
                NodeYield::Value(_) if !is_place(expression) || self.is_of_an_owner(expression) => {
                    self.made_value(expression, Stay::Scope).map(|_| ())
                }
                _ => self.unread(expression),
            },
        }
    }

    /// Whether an owner of the body can hand over what the place `expression` names. What is lent or
    /// observed stays with its owner. So does a part of a value that an action makes: the value
    /// ends whole.
    /// REQ-CG-0108
    fn is_of_an_owner(&self, expression: &Expr) -> bool {
        let root = expression.place_root().and_then(|name| self.named(name));
        let held = root.and_then(|root| Place::whole(root).held(&self.body));
        held.is_some_and(|held| held.holding == Holding::Owned)
    }

    /// Evaluates the `if` or the `case` `expression`. The arm that is taken hands its value to
    /// `receiver`. Where nothing takes the value, an arm of an `if` hands over what it names, and an
    /// arm of a `case` leaves it where it is.
    /// REQ-CG-0011, REQ-CG-0063, REQ-CG-0065, REQ-CG-0108, REQ-CLEAN-0098
    pub(super) fn choice(&mut self, expression: &Expr, receiver: &Receiver) -> Result<(), Stop> {
        let span = expression.span();
        match expression {
            Expr::If { condition, then_branch, else_branch, .. } => {
                let released = matches!(receiver, Receiver::Nobody);
                let receiver = if released { &Receiver::Released } else { receiver };
                self.if_taken(condition, (then_branch, else_branch.as_ref()), receiver, span)?;
            }
            Expr::Case { mode, subject, branches, .. } => {
                let released = matches!(receiver, Receiver::Released);
                let receiver = if released { &Receiver::Nobody } else { receiver };
                let takes = *mode == CaseMode::Dat;
                self.in_scope(span, |builder| {
                    builder.case((subject, branches), (receiver, takes), span)
                })?;
            }
            _ => return Err(MissingRecord { what: "the arms of a choice", span }.into()),
        }
        if self.open.is_some() { Ok(()) } else { Err(Stop::Left) }
    }

    /// The `if` at `span` with its arms `then` and `otherwise`. Where there is no `otherwise`,
    /// control goes on behind the `if`.
    /// REQ-CG-0009, REQ-CG-0010, REQ-CG-0108, REQ-CLEAN-0051
    pub(super) fn if_taken(
        &mut self,
        condition: &Expr,
        (then, otherwise): (&Block, Option<&IfBranch>),
        receiver: &Receiver,
        span: SourceSpan,
    ) -> Result<(), Stop> {
        self.in_scope(span, |builder| {
            let (mut holds, mut fails, mut join) = (None, None, None);
            builder.condition(condition, (&mut holds, &mut fails), span)?;
            if otherwise.is_none() {
                join = fails;
            }
            if builder.enter_label(holds) {
                builder.arm(then, receiver)?;
                builder.go_to(&mut join, span);
            }
            if let Some(otherwise) = otherwise
                && builder.enter_label(fails)
            {
                match otherwise {
                    IfBranch::Block(block) => builder.arm(block, receiver)?,
                    IfBranch::ElseIf(nested) => staying(builder.choice(nested, receiver))?,
                }
                builder.go_to(&mut join, span);
            }
            builder.enter_label(join);
            Ok(())
        })
    }

    /// The arm `block`, whose last expression, or the `if` that ends it, is its value.
    /// REQ-CG-0081, REQ-OWN-0111
    fn arm(&mut self, block: &Block, receiver: &Receiver) -> Result<(), Stop> {
        self.in_scope(block.span, |builder| builder.arm_statements(block, receiver))
    }

    fn arm_statements(&mut self, block: &Block, receiver: &Receiver) -> Result<(), Stop> {
        let last = block.statements.split_last();
        let Some((last, before)) = last.filter(|_| !matches!(receiver, Receiver::Nobody)) else {
            return self.statements(&block.statements);
        };
        self.statements(before)?;
        match (last, last.if_value()) {
            _ if self.open.is_none() => Ok(()),
            (Stmt::Expression { expression, span, .. }, _) => {
                self.in_scope(*span, |builder| builder.received(expression, receiver, *span))
            }
            (_, Some(value)) => self.choice(&value, receiver),
            _ => self.statement(last),
        }
    }

    /// The arm `body` of a `case`. What a block declares stands beside what the pattern names, in
    /// the scope of the arm.
    /// REQ-CG-0112, REQ-CLEAN-0051
    pub(super) fn case_arm(&mut self, body: &CaseBody, receiver: &Receiver) -> Result<(), Stop> {
        match body {
            CaseBody::Block(block) => self.arm_statements(block, receiver),
            CaseBody::Expression(value) => {
                let span = value.span();
                self.in_scope(span, |builder| builder.received(value, receiver, span))
            }
        }
    }

    /// Goes on in one of two blocks, as `condition` says. An `&&` or an `||` evaluates its second
    /// side only where the first one does not decide, and a `!` exchanges the two blocks. The
    /// choice that asks stands at `span`; what it knows of the condition lies in a temporary of the
    /// scope that is open, so nothing that the condition made is there any more in either block.
    /// REQ-CG-0108
    pub(super) fn condition(
        &mut self,
        condition: &Expr,
        (holds, fails): (&mut Label, &mut Label),
        span: SourceSpan,
    ) -> Result<(), Stop> {
        let holder = (!self.is_plain_condition(condition)).then(|| {
            let held = (HeldType::owned_bool().ty, Role::Erg);
            self.local(LocalKind::Temporary, held, condition.span())
        });
        self.tested((condition, holder), (holds, fails), span)
    }

    /// Whether every part of `condition` that decides is a constant or a name.
    fn is_plain_condition(&self, condition: &Expr) -> bool {
        match condition {
            Expr::Unary { operator: UnaryOp::LogicalNot, expression, .. } => {
                self.is_plain_condition(expression)
            }
            Expr::Binary { left, operator, right, .. } if operator.is_logical() => {
                self.is_plain_condition(left) && self.is_plain_condition(right)
            }
            _ => matches!(condition, Expr::Identifier { .. }) || self.constant(condition).is_some(),
        }
    }

    fn tested(
        &mut self,
        (condition, holder): (&Expr, Option<LocalId>),
        (holds, fails): (&mut Label, &mut Label),
        span: SourceSpan,
    ) -> Result<(), Stop> {
        match condition {
            Expr::Unary { operator: UnaryOp::LogicalNot, expression, .. } => {
                return self.tested((expression, holder), (fails, holds), span);
            }
            Expr::Binary { left, operator, right, .. } if operator.is_logical() => {
                let mut second = None;
                let first = match operator {
                    BinaryOp::LogicalAnd => (&mut second, &mut *fails),
                    _ => (&mut *holds, &mut second),
                };
                self.tested((left, holder), first, span)?;
                if self.enter_label(second) {
                    staying(self.tested((right, holder), (holds, fails), span))?;
                }
                return Ok(());
            }
            _ => {}
        }
        let operand = match holder.filter(|_| !self.is_plain_condition(condition)) {
            Some(holder) => {
                let target = Place::whole(holder);
                self.evaluated(condition, target.clone())?;
                Operand::Read(target)
            }
            None => self.operand(condition, Taking::Owned)?,
        };
        let then = self.label(holds);
        let otherwise = self.label(fails);
        let switch = TerminatorKind::SwitchBool { condition: operand, then, otherwise };
        self.terminate(switch, condition.span(), Origin::Conditional(span));
        Ok(())
    }

    /// Puts the scalar that `expression` makes at `target`, and ends what it made on the way.
    fn evaluated(&mut self, expression: &Expr, target: Place) -> Result<(), Stop> {
        let span = expression.span();
        self.in_scope(span, |builder| builder.give(target, (expression, Taking::Owned), span))?;
        if self.open.is_some() { Ok(()) } else { Err(Stop::Left) }
    }

    /// Puts at `target` whether `left` and `right` hold, for an `&&`, or whether one of them does,
    /// for an `||`.
    /// REQ-CG-0108
    pub(super) fn logical_value(
        &mut self,
        target: Place,
        (left, operator, right): (&Expr, BinaryOp, &Expr),
        span: SourceSpan,
    ) -> Result<(), Stop> {
        self.in_scope(span, |builder| {
            let (mut second, mut decided, mut join) = (None, None, None);
            let decides = operator == BinaryOp::LogicalOr;
            let first = match decides {
                true => (&mut decided, &mut second),
                false => (&mut second, &mut decided),
            };
            builder.condition(left, first, span)?;
            if builder.enter_label(second) {
                staying(builder.evaluated(right, target.clone()))?;
                builder.go_to(&mut join, span);
            }
            if builder.enter_label(decided) {
                let constant = Constant::Bool { value: decides, ty: HeldType::owned_bool().ty };
                let value = Rvalue::Use(Operand::Constant(constant));
                let assign = StatementKind::Assign { target, value };
                builder.act(assign, span, Origin::Conditional(span));
                builder.go_to(&mut join, span);
            }
            builder.enter_label(join);
            Ok(())
        })
    }

    /// The block of `label`.
    pub(super) fn label(&mut self, label: &mut Label) -> BlockId {
        *label.get_or_insert_with(|| self.new_block())
    }

    /// Goes on in the block of `label`, when a path leads there. Whether one does.
    pub(super) fn enter_label(&mut self, label: Label) -> bool {
        match label {
            Some(block) => self.enter(block),
            None => self.open = None,
        }
        label.is_some()
    }

    /// Goes from the open block to the one of `label`, where the paths of the choice at `span`
    /// meet.
    pub(super) fn go_to(&mut self, label: &mut Label, span: SourceSpan) {
        if self.open.is_some() {
            let next = self.label(label);
            self.terminate(TerminatorKind::Goto(next), span, Origin::Conditional(span));
        }
    }
}

/// `built`, one of several paths: another one may stay where control has left this one.
pub(super) fn staying(built: Result<(), Stop>) -> Result<(), Stop> {
    match built {
        Err(Stop::Left) => Ok(()),
        built => built,
    }
}
