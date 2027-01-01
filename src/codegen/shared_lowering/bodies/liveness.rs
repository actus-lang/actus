//! Which participants a block needs where it begins.

use std::collections::BTreeSet;

use crate::mira::{Block, BlockId, Body, LocalId, LocalKind, Operand, Place};
use crate::mira::{StatementKind, TerminatorKind};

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
    /// `is_lent` says of a parameter whether what it holds goes back where the body returns.
    pub(super) fn of(body: &Body, is_lent: impl Fn(LocalId) -> bool) -> Self {
        let mut before = vec![Vec::new(); body.blocks.len()];
        for (place, block) in body.blocks.iter().enumerate() {
            for next in block.terminator.kind.successors() {
                before[next.0].push(BlockId(place));
            }
        }
        let parameters = body.locals.iter().enumerate();
        let parameters = parameters
            .filter(|(_, local)| matches!(local.kind, LocalKind::Parameter { .. }))
            .map(|(place, _)| LocalId(place));
        let returned =
            parameters.filter(|local| is_lent(*local)).chain(body.result()).collect::<Vec<_>>();
        let uses = body.blocks.iter().map(|block| Uses::of(block, &returned)).collect::<Vec<_>>();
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
    fn of(block: &Block, returned: &[LocalId]) -> Self {
        let mut uses = Self::default();
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Assign { target, value } => {
                    uses.operands(value.operands());
                    uses.give(target);
                }
                StatementKind::End(place) | StatementKind::Free(place) => uses.take(place),
                StatementKind::StorageLive(_) | StatementKind::StorageDead(_) => {}
            }
        }
        match &block.terminator.kind {
            TerminatorKind::Goto(_) => {}
            TerminatorKind::SwitchBool { condition, .. } => uses.operands(vec![condition]),
            TerminatorKind::SwitchTag { subject, .. } => uses.take(subject),
            TerminatorKind::Call { arguments, result, .. } => {
                uses.operands(arguments.iter().map(|argument| &argument.operand).collect());
                for argument in arguments {
                    if let Operand::Lent(place) = &argument.operand {
                        uses.give(place);
                    }
                }
                result.iter().for_each(|result| uses.give(result));
            }
            TerminatorKind::Return => {
                returned.iter().for_each(|local| uses.take(&Place::whole(*local)));
            }
        }
        uses
    }

    fn operands(&mut self, operands: Vec<&Operand>) {
        operands.into_iter().filter_map(Operand::place).for_each(|place| self.take(place));
    }

    fn take(&mut self, place: &Place) {
        for local in place.locals() {
            if !self.given.contains(&local) {
                self.taken.insert(local);
            }
        }
    }

    /// A whole value replaces what the participant held. A part goes into the value around it.
    fn give(&mut self, place: &Place) {
        if place.path.is_empty() {
            self.given.insert(place.local);
        } else {
            self.take(place);
        }
    }
}
