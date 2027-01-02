//! How the participants of a body take part: each in its role, and with its type.

use crate::ast::{BinaryOp, DispatchMode, HeldType, Holding, Role, UnaryOp};
use crate::mira::action::{
    Argument, BuiltValue, Operand, Parameter, Rvalue, StatementKind, TerminatorKind,
};
use crate::mira::body::{BlockId, Body, LocalId};
use crate::mira::declarations::Declarations;
use crate::mira::place::{Part, Place};

use super::faults::{BodyFault, BodyFaultKind, Site};

impl Body {
    /// REQ-CG-0098, REQ-CG-0099
    pub(super) fn participant_faults(&self, types: &Declarations<'_>) -> Vec<BodyFault> {
        let mut check =
            ParticipantCheck { body: self, types, site: Site::Body, faults: Vec::new() };
        for (place, local) in self.locals.iter().enumerate() {
            check.site = Site::Local(LocalId(place));
            let is_value = self.is_value(local.ty);
            let fits = match local.role {
                None => is_value || types.is_plain_enum(local.ty),
                Some(Role::Ins) => true,
                Some(Role::Erg | Role::Dat | Role::Abs) => !is_value,
            };
            check.require(fits, BodyFaultKind::LocalRole(local.role.clone()));
        }
        for (block, content) in self.identified_blocks() {
            for (place, statement) in content.statements.iter().enumerate() {
                check.site = Site::Statement(block, place);
                check.statement(&statement.kind);
            }
            check.terminator(block, &content.terminator.kind);
        }
        check.faults
    }
}

struct ParticipantCheck<'b> {
    body: &'b Body,
    types: &'b Declarations<'b>,
    site: Site,
    faults: Vec<BodyFault>,
}

impl ParticipantCheck<'_> {
    fn require(&mut self, holds: bool, kind: BodyFaultKind) {
        if !holds {
            self.faults.push(BodyFault { site: self.site, kind });
        }
    }

    fn statement(&mut self, statement: &StatementKind) {
        match statement {
            StatementKind::Assign { target, value } => {
                let made = self.rvalue(value);
                let reached = self.place(target).filter(|_| !target.path.is_empty());
                if let Some(reached) = reached {
                    let changeable = reached.holding != Holding::Observed;
                    self.require(changeable, BodyFaultKind::NotHeldFor(reached));
                }
                if let Some((slot, found)) = target.slot(self.body).zip(made) {
                    // What is lent takes a new value as its owner does.
                    let lent = slot.holding == Holding::Lent && found.holding == Holding::Owned;
                    self.agree(if lent { slot.owned() } else { slot }, found);
                }
            }
            StatementKind::End(place) | StatementKind::Free(place) => {
                if let Some(held) = self.place(place) {
                    self.require(!self.body.is_value(held.ty), BodyFaultKind::ValueInRole(held));
                    // What is lent may end when a new value follows it, as in its owner.
                    let changeable = held.holding != Holding::Observed;
                    self.require(changeable, BodyFaultKind::NotHeldFor(held));
                }
            }
            StatementKind::StorageLive(_) | StatementKind::StorageDead(_) => {}
        }
    }

    fn terminator(&mut self, block: BlockId, terminator: &TerminatorKind) {
        self.site = Site::Terminator(block);
        match terminator {
            TerminatorKind::SwitchBool { condition, .. } => {
                if let Some(found) = self.operand(condition) {
                    self.require(found.is_bool(), BodyFaultKind::ReadOfParticipant(found));
                }
            }
            TerminatorKind::SwitchTag { subject, .. } => {
                self.place(subject);
            }
            TerminatorKind::Call { arguments, result, .. } => {
                arguments.iter().for_each(|argument| self.argument(argument));
                result.iter().for_each(|result| {
                    self.place(result);
                });
            }
            TerminatorKind::Box { contents, value, result, .. } => {
                if let Some(made) = self.built(value) {
                    self.agree(*contents, made);
                }
                self.place(result);
            }
            TerminatorKind::Goto(_) | TerminatorKind::Return => {}
        }
    }

    /// What the place holds. The number of an element on the way to it is an integer.
    fn place(&mut self, place: &Place) -> Option<HeldType> {
        for projection in &place.path {
            let Part::Element { index } = projection.part else { continue };
            if let Some(number) = Place::whole(index).held(self.body) {
                self.require(number.is_integer(), BodyFaultKind::ReadOfParticipant(number));
            }
        }
        place.held(self.body)
    }

    /// What the operand gives to its action, held as the action takes it.
    fn operand(&mut self, operand: &Operand) -> Option<HeldType> {
        let place = match operand {
            Operand::Constant(constant) => {
                return Some(HeldType { ty: constant.ty(), holding: Holding::Owned });
            }
            Operand::Read(place)
            | Operand::HandedOver(place)
            | Operand::Observed(place)
            | Operand::Lent(place) => place,
        };
        let held = self.place(place)?;
        let is_value = self.body.is_value(held.ty);
        let holding = match operand {
            Operand::Constant(_) | Operand::Read(_) => {
                let is_read = is_value || self.types.is_plain_enum(held.ty);
                self.require(is_read, BodyFaultKind::ReadOfParticipant(held));
                Holding::Owned
            }
            Operand::HandedOver(_) => {
                self.require(!is_value, BodyFaultKind::ValueInRole(held));
                let owned = held.holding == Holding::Owned;
                self.require(owned, BodyFaultKind::NotHeldFor(held));
                Holding::Owned
            }
            Operand::Observed(_) => {
                self.require(!is_value, BodyFaultKind::ValueInRole(held));
                Holding::Observed
            }
            Operand::Lent(_) => {
                let changeable = held.holding != Holding::Observed;
                self.require(changeable, BodyFaultKind::NotHeldFor(held));
                Holding::Lent
            }
        };
        Some(HeldType { ty: held.ty, holding })
    }

    /// The type of the value that `value` makes.
    fn rvalue(&mut self, value: &Rvalue) -> Option<HeldType> {
        let taken =
            value.operands().into_iter().map(|operand| self.operand(operand)).collect::<Vec<_>>();
        let made = |ty| Some(HeldType { ty, holding: Holding::Owned });
        match value {
            Rvalue::Use(_) => taken[0],
            Rvalue::Unary { operator, .. } => {
                let operand = taken[0]?;
                let fits = *operator != UnaryOp::LogicalNot || operand.is_bool();
                self.require(fits, BodyFaultKind::ReadOfParticipant(operand));
                Some(operand)
            }
            Rvalue::Binary { operator, .. } => self.binary(*operator, taken[0]?, taken[1]?),
            Rvalue::Cast { target, .. } => made(*target),
            Rvalue::Struct { ty, .. } | Rvalue::Variant { ty, .. } | Rvalue::Buffer { ty, .. } => {
                made(*ty)
            }
        }
    }

    /// The type of the value that is built as `value` says. Each part has the type of its slot.
    fn built(&mut self, value: &BuiltValue) -> Option<HeldType> {
        let (ty, parts) = match value {
            BuiltValue::Part(operand) => return self.operand(operand),
            BuiltValue::Zeroes { ty } => (*ty, Vec::new()),
            BuiltValue::Struct { ty, fields } => {
                let parts = fields.iter().map(|(name, part)| (self.types.field(*ty, name), part));
                (*ty, parts.collect())
            }
            BuiltValue::Variant { ty, variant, slots } => {
                let payload = |slot: usize| self.types.payload(*ty, *variant, slot);
                (*ty, slots.iter().map(|(slot, part)| (payload(*slot), part)).collect())
            }
        };
        for (slot, part) in parts {
            if let Some((slot, made)) = slot.zip(self.built(part)) {
                self.agree(slot, made);
            }
        }
        Some(HeldType { ty, holding: Holding::Owned })
    }

    /// The type of what `operator` makes of its two sides. The number of places that a shift moves
    /// has a type of its own. A comparison makes a `Bool`, which the place that takes it checks.
    fn binary(&mut self, operator: BinaryOp, left: HeldType, right: HeldType) -> Option<HeldType> {
        let branches = matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr);
        self.require(!branches, BodyFaultKind::BranchAsOperator);
        if operator.requires_same_operand_type() || operator.is_comparison() {
            let right = HeldType { holding: left.holding, ..right };
            self.agree(left, right);
        }
        match operator.is_comparison() {
            true => Some(HeldType::owned_bool()),
            false => Some(left),
        }
    }

    /// The operand takes part as the role of its parameter says and has its type. A dynamic
    /// participant may be of any type that performs the role.
    /// REQ-CG-0099, REQ-CG-0107
    fn argument(&mut self, argument: &Argument) {
        let Some(held) = self.operand(&argument.operand) else { return };
        let Parameter { role, ty, dispatch } = &argument.parameter;
        let fits = match (role, &argument.operand) {
            (None, Operand::Constant(_)) => self.body.is_value(held.ty),
            (Some(Role::Abs | Role::Erg | Role::Dat), Operand::Constant(_)) => {
                !self.body.is_value(held.ty)
            }
            (None, Operand::Read(_))
            | (Some(Role::Abs), Operand::Observed(_))
            | (Some(Role::Ins), Operand::Lent(_))
            | (Some(Role::Erg | Role::Dat), Operand::HandedOver(_)) => true,
            _ => false,
        };
        self.require(fits, BodyFaultKind::ArgumentRole(role.clone()));
        if *dispatch == DispatchMode::Static {
            self.agree(HeldType { ty: *ty, ..held }, held);
        }
    }

    fn agree(&mut self, expected: HeldType, found: HeldType) {
        self.require(expected == found, BodyFaultKind::TypeDisagrees { expected, found });
    }
}
