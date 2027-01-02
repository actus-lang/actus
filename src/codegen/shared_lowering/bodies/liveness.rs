//! Which participants a block needs where it begins.

use std::collections::BTreeSet;

use crate::ast::Holding;
use crate::mira::{Block, BlockId, Body, LocalId, Operand, Place, Rvalue};
use crate::mira::{StatementKind, TerminatorKind};

use super::homes::{Home, Stored};

/// The participants that each block needs, and the blocks that go on in it.
pub(super) struct Liveness {
    /// The participants whose value a path from the beginning of the block takes, before the path
    /// gives them another one.
    pub(super) needed: Vec<BTreeSet<LocalId>>,
    /// The blocks that go on in each block, once for each way.
    pub(super) before: Vec<Vec<BlockId>>,
}

/// What one block does with the participants.
#[derive(Default)]
struct Uses {
    /// Those that it takes before it gives them a value.
    taken: BTreeSet<LocalId>,
    /// Those that it gives a whole value.
    given: BTreeSet<LocalId>,
}

impl Liveness {
    /// `returned` are the participants that a body takes where it returns: the result, and the
    /// parameters whose word goes back to the caller.
    /// REQ-CG-0023
    pub(super) fn of(body: &Body, homes: &[Home], returned: &[LocalId]) -> Self {
        let mut before = vec![Vec::new(); body.blocks.len()];
        for (place, block) in body.blocks.iter().enumerate() {
            for next in block.terminator.kind.successors() {
                before[next.0].push(BlockId(place));
            }
        }
        let uses = body.blocks.iter().map(|block| Uses::of(block, homes, returned));
        let uses = uses.collect::<Vec<_>>();
        let mut needed = vec![BTreeSet::new(); body.blocks.len()];
        for (place, block) in uses.iter().enumerate() {
            for local in &block.taken {
                let mut waiting = vec![BlockId(place)];
                while let Some(block) = waiting.pop() {
                    if needed[block.0].insert(*local) {
                        let from = before[block.0].iter().copied();
                        waiting.extend(from.filter(|from| !uses[from.0].given.contains(local)));
                    }
                }
            }
        }
        Self { needed, before }
    }
}

impl Uses {
    /// What `block` does; a body that returns takes `returned`.
    fn of(block: &Block, homes: &[Home], returned: &[LocalId]) -> Self {
        let mut uses = Self::default();
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Assign { target, value } => {
                    uses.operands(value.operands(), homes);
                    let is_lent = matches!(value, Rvalue::Use(Operand::Lent(_)));
                    uses.give(target, is_lent, homes);
                }
                StatementKind::End(place) | StatementKind::Free(place) => uses.take(place, homes),
                // The storage of a large value is a block, which the participant holds.
                StatementKind::StorageLive(local) => {
                    if matches!(homes.get(local.0), Some(Home::Block(_))) {
                        uses.given.insert(*local);
                    }
                }
                StatementKind::StorageDead(local) => {
                    if matches!(homes.get(local.0), Some(Home::Block(_))) {
                        uses.take(&Place::whole(*local), homes);
                    }
                }
            }
        }
        match &block.terminator.kind {
            TerminatorKind::Goto(_) => {}
            TerminatorKind::SwitchBool { condition, .. } => uses.operands(vec![condition], homes),
            TerminatorKind::SwitchTag { subject, .. } => uses.take(subject, homes),
            TerminatorKind::Call { arguments, result, .. } => {
                let arguments = arguments.iter().map(|argument| &argument.operand);
                uses.operands(arguments.collect(), homes);
                result.iter().for_each(|result| uses.give(result, false, homes));
            }
            TerminatorKind::Box { value, result, .. } => {
                uses.operands(value.operands(), homes);
                uses.give(result, false, homes);
            }
            TerminatorKind::Return => {
                returned.iter().for_each(|local| uses.take(&Place::whole(*local), homes));
            }
        }
        uses
    }

    fn operands(&mut self, operands: Vec<&Operand>, homes: &[Home]) {
        let places = operands.into_iter().filter_map(Operand::place);
        places.for_each(|place| self.take(place, homes));
    }

    fn take(&mut self, place: &Place, homes: &[Home]) {
        for local in place.locals() {
            let is_carried = homes.get(local.0).is_some_and(|home| home.is_carried());
            if is_carried && !self.given.contains(&local) {
                self.taken.insert(local);
            }
        }
    }

    /// A word replaces what the participant held, and so does the address of what it observes, or
    /// is lent when `is_lent` says that the value is one. Every other value goes into what the
    /// participant holds the address of, and a part goes into the value around it.
    fn give(&mut self, place: &Place, is_lent: bool, homes: &[Home]) {
        let is_replaced = match homes.get(place.local.0) {
            Some(Home::Word(Stored::View(_), holding)) => is_lent || *holding == Holding::Observed,
            // Only a placement gives such a value, and each one is at another address.
            Some(Home::Word(..) | Home::Arena(_)) => true,
            _ => false,
        };
        if is_replaced && place.path.is_empty() {
            self.given.insert(place.local);
        } else {
            self.take(place, homes);
        }
    }
}
