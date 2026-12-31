//! Where the locals of a body have storage and hold a value, on every path to every action.

use std::collections::BTreeSet;

use crate::mira::action::{Operand, StatementKind, TerminatorKind};
use crate::mira::body::{Block, BlockId, Body, LocalId, LocalKind};
use crate::mira::place::Place;

use super::faults::{BodyFault, BodyFaultKind, Site};

/// What is known of a local before an action, whatever path led there. A smaller state knows
/// less, so where paths meet the smallest one holds.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Storage {
    Absent,
    Empty,
    Holding,
}

type Locals = Vec<Storage>;

impl Body {
    /// REQ-CG-0103: a local has storage where it takes part, and it holds a value where an action
    /// needs one, on every path.
    pub(super) fn storage_faults(&self) -> Vec<BodyFault> {
        let entries = self.storage_at_entries();
        let mut faults = Vec::new();
        for ((block, content), entry) in self.identified_blocks().zip(&entries) {
            let Some(entry) = entry else { continue };
            let mut walk =
                StorageWalk { body: self, locals: entry.clone(), site: Site::Block(block), faults };
            walk.block(block, content);
            for next in content.terminator.kind.successors() {
                walk.differing(next, entries[next.0].as_ref());
            }
            faults = walk.faults;
        }
        faults
    }

    /// The states of the locals where each block begins; `None` for a block that is not reached.
    fn storage_at_entries(&self) -> Vec<Option<Locals>> {
        let mut entries = vec![None; self.blocks.len()];
        let at_the_beginning = |kind: &LocalKind| match kind {
            LocalKind::Parameter { .. } => Storage::Holding,
            LocalKind::Result => Storage::Empty,
            LocalKind::Binding { .. } | LocalKind::Temporary => Storage::Absent,
        };
        entries[Self::ENTRY.0] =
            Some(self.locals.iter().map(|local| at_the_beginning(&local.kind)).collect::<Locals>());
        let mut waiting = BTreeSet::from([Self::ENTRY]);
        while let Some(block) = waiting.pop_first() {
            let (Some(content), Some(entry)) = (self.block(block), entries[block.0].clone()) else {
                continue;
            };
            let site = Site::Block(block);
            let mut walk = StorageWalk { body: self, locals: entry, site, faults: Vec::new() };
            walk.block(block, content);
            for next in content.terminator.kind.successors() {
                if meet(&mut entries[next.0], &walk.locals) {
                    waiting.insert(next);
                }
            }
        }
        entries
    }
}

/// Lowers what is known in `entry` to what also holds in `arriving`. Whether that changed it.
fn meet(entry: &mut Option<Locals>, arriving: &Locals) -> bool {
    let Some(known) = entry else {
        *entry = Some(arriving.clone());
        return true;
    };
    let mut changed = false;
    for (known, arriving) in known.iter_mut().zip(arriving) {
        changed |= arriving < known;
        *known = (*known).min(*arriving);
    }
    changed
}

/// One walk through the actions of a block.
struct StorageWalk<'b> {
    body: &'b Body,
    locals: Locals,
    site: Site,
    faults: Vec<BodyFault>,
}

impl StorageWalk<'_> {
    fn block(&mut self, block: BlockId, content: &Block) {
        for (place, statement) in content.statements.iter().enumerate() {
            self.site = Site::Statement(block, place);
            self.statement(&statement.kind);
        }
        self.site = Site::Terminator(block);
        self.terminator(&content.terminator.kind);
    }

    fn fault(&mut self, kind: BodyFaultKind) {
        self.faults.push(BodyFault { site: self.site, kind });
    }

    fn statement(&mut self, statement: &StatementKind) {
        match statement {
            StatementKind::Assign { target, value } => {
                self.operands(value.operands());
                self.fill(target);
            }
            StatementKind::StorageLive(local) if !self.is_of_the_caller(*local) => {
                if self.locals[local.0] != Storage::Absent {
                    self.fault(BodyFaultKind::StorageTwice(*local));
                }
                self.locals[local.0] = Storage::Empty;
            }
            StatementKind::StorageDead(local) if !self.is_of_the_caller(*local) => {
                self.require_storage(*local);
                self.locals[local.0] = Storage::Absent;
            }
            StatementKind::StorageLive(local) | StatementKind::StorageDead(local) => {
                self.fault(BodyFaultKind::StorageOfCaller(*local));
            }
            StatementKind::End(place) => {
                self.require_value(place);
                self.empty(place);
            }
            StatementKind::Freeze { owner, view } => {
                self.require_value(owner);
                self.require_value(&Place::whole(*view));
            }
            StatementKind::Thaw { view } => self.require_storage(*view),
        }
    }

    fn terminator(&mut self, terminator: &TerminatorKind) {
        match terminator {
            TerminatorKind::SwitchBool { condition, .. } => self.operands(vec![condition]),
            TerminatorKind::SwitchTag { subject, .. } => self.require_value(subject),
            TerminatorKind::Call { arguments, result, .. } => {
                self.operands(arguments.iter().map(|argument| &argument.operand).collect());
                result.iter().for_each(|result| self.fill(result));
            }
            TerminatorKind::Return => self.returned(),
            TerminatorKind::Goto(_) => {}
        }
    }

    /// Where the body returns, the result holds a value and only what the caller holds has storage.
    fn returned(&mut self) {
        if let Some(result) = self.body.result() {
            self.require_value(&Place::whole(result));
        }
        for (place, storage) in self.locals.clone().into_iter().enumerate() {
            if storage != Storage::Absent && !self.is_of_the_caller(LocalId(place)) {
                self.fault(BodyFaultKind::StorageLeft(LocalId(place)));
            }
        }
    }

    fn is_of_the_caller(&self, local: LocalId) -> bool {
        self.body.local(local).is_some_and(|local| local.kind.is_of_the_caller())
    }

    /// The action takes every operand before it acts, and what it is handed is gone afterwards.
    fn operands(&mut self, operands: Vec<&Operand>) {
        for operand in operands {
            let Some(place) = operand.place() else { continue };
            self.require_value(place);
            if matches!(operand, Operand::HandedOver(_)) {
                self.empty(place);
            }
        }
    }

    /// `place` holds a value from now on. A part is filled only in a value that is there.
    fn fill(&mut self, place: &Place) {
        place.indices().for_each(|index| self.require_value(&Place::whole(index)));
        if place.path.is_empty() {
            self.require_storage(place.local);
            self.locals[place.local.0] = Storage::Holding;
        } else {
            self.require_value(&Place::whole(place.local));
        }
    }

    /// `place` holds nothing from now on. Where only a part is gone, the ownership analysis knows
    /// which one.
    fn empty(&mut self, place: &Place) {
        if place.path.is_empty() && self.locals[place.local.0] == Storage::Holding {
            self.locals[place.local.0] = Storage::Empty;
        }
    }

    fn require_storage(&mut self, local: LocalId) {
        if self.locals[local.0] == Storage::Absent {
            self.fault(BodyFaultKind::NoStorage(local));
        }
    }

    fn require_value(&mut self, place: &Place) {
        for local in place.locals() {
            match self.locals[local.0] {
                Storage::Absent => self.fault(BodyFaultKind::NoStorage(local)),
                Storage::Empty => self.fault(BodyFaultKind::NoValue(local)),
                Storage::Holding => {}
            }
        }
    }

    /// Reports the locals that this path brings storage for to `next` and another one does not.
    fn differing(&mut self, next: BlockId, entry: Option<&Locals>) {
        let Some(entry) = entry else { return };
        self.site = Site::Block(next);
        for (place, (left, met)) in self.locals.clone().into_iter().zip(entry).enumerate() {
            if left != Storage::Absent && *met == Storage::Absent {
                self.fault(BodyFaultKind::StorageDiffers(LocalId(place)));
            }
        }
    }
}
