//! The graph of a body: every block and every local that is named exists, every block is reached,
//! and every action stands in the callable.

use std::collections::BTreeSet;

use crate::lexer::SourceSpan;
use crate::mira::action::{Origin, Source, StatementKind, TerminatorKind};
use crate::mira::body::{Block, BlockId, Body, LocalId, LocalKind};
use crate::mira::place::{Part, Place};

use super::faults::{BodyFault, BodyFaultKind, Site};

impl Body {
    /// REQ-CG-0097, REQ-CG-0100, REQ-CG-0101
    pub(super) fn graph_faults(&self) -> Vec<BodyFault> {
        let mut faults = Vec::new();
        if self.blocks.is_empty() {
            faults.push(BodyFault { site: Site::Body, kind: BodyFaultKind::NoBlock });
        }
        self.check_locals(&mut faults);
        for (block, content) in self.identified_blocks() {
            self.check_block(block, content, &mut faults);
        }
        let reached = self.reached_blocks();
        let unreached = self.identified_blocks().filter(|(block, _)| !reached.contains(block));
        faults.extend(unreached.map(|(block, _)| BodyFault {
            site: Site::Block(block),
            kind: BodyFaultKind::Unreachable,
        }));
        faults
    }

    /// The blocks with their identities, in the order of the body.
    pub(super) fn identified_blocks(&self) -> impl Iterator<Item = (BlockId, &Block)> {
        self.blocks.iter().enumerate().map(|(place, block)| (BlockId(place), block))
    }

    fn check_locals(&self, faults: &mut Vec<BodyFault>) {
        let result = self.result();
        for (place, local) in self.locals.iter().enumerate() {
            let site = Site::Local(LocalId(place));
            if local.kind == LocalKind::Result && result != Some(LocalId(place)) {
                let kind = BodyFaultKind::SecondResult(LocalId(place));
                faults.push(BodyFault { site: Site::Body, kind });
            }
            if !self.holds_span(local.span) {
                faults.push(BodyFault { site, kind: BodyFaultKind::SpanOutside });
            }
        }
    }

    fn check_block(&self, block: BlockId, content: &Block, faults: &mut Vec<BodyFault>) {
        for (place, statement) in content.statements.iter().enumerate() {
            let site = Site::Statement(block, place);
            let named = statement.kind.places().into_iter().flat_map(Place::locals);
            self.check_named(site, named.chain(statement.kind.whole_local()), faults);
            self.check_source(site, statement.source, faults);
        }
        let (site, terminator) = (Site::Terminator(block), &content.terminator);
        let named = terminator.kind.places().into_iter().flat_map(Place::locals);
        self.check_named(site, named, faults);
        self.check_source(site, terminator.source, faults);
        let unknown = |next: &BlockId| self.block(*next).is_none();
        let unknown = terminator.kind.successors().into_iter().filter(unknown);
        faults.extend(
            unknown.map(|next| BodyFault { site, kind: BodyFaultKind::UnknownBlock(next) }),
        );
        if let TerminatorKind::SwitchTag { arms, .. } = &terminator.kind {
            let mut variants = BTreeSet::new();
            let repeated = arms.iter().filter(|arm| !variants.insert(arm.variant));
            faults.extend(
                repeated.map(|arm| BodyFault {
                    site,
                    kind: BodyFaultKind::RepeatedVariant(arm.variant),
                }),
            );
        }
    }

    fn check_named(
        &self,
        site: Site,
        named: impl Iterator<Item = LocalId>,
        faults: &mut Vec<BodyFault>,
    ) {
        let unknown = named.filter(|local| self.local(*local).is_none());
        faults.extend(
            unknown.map(|local| BodyFault { site, kind: BodyFaultKind::UnknownLocal(local) }),
        );
    }

    fn check_source(&self, site: Site, source: Source, faults: &mut Vec<BodyFault>) {
        let construct = match source.origin {
            Origin::Written => source.span,
            Origin::Try(span)
            | Origin::Conditional(span)
            | Origin::Loop(span)
            | Origin::Argument(span)
            | Origin::ScopeEnd(span) => span,
        };
        if !(self.holds_span(source.span) && self.holds_span(construct)) {
            faults.push(BodyFault { site, kind: BodyFaultKind::SpanOutside });
        }
    }

    fn holds_span(&self, span: SourceSpan) -> bool {
        self.span.start <= span.start && span.start <= span.end && span.end <= self.span.end
    }

    fn reached_blocks(&self) -> BTreeSet<BlockId> {
        let mut reached = BTreeSet::new();
        let mut waiting = vec![Self::ENTRY];
        while let Some(block) = waiting.pop() {
            let Some(content) = self.block(block) else { continue };
            if reached.insert(block) {
                waiting.extend(content.terminator.kind.successors());
            }
        }
        reached
    }
}

impl Place {
    /// The local of the place, and the locals that hold the numbers of elements on the way.
    pub(super) fn locals(&self) -> impl Iterator<Item = LocalId> {
        std::iter::once(self.local).chain(self.indices())
    }

    /// The locals that hold the numbers of elements on the way to the place.
    pub(super) fn indices(&self) -> impl Iterator<Item = LocalId> {
        self.path.iter().filter_map(|projection| match projection.part {
            Part::Element { index } => Some(index),
            Part::Field { .. } | Part::Payload { .. } | Part::Contents => None,
        })
    }
}

impl StatementKind {
    /// The places that the statement names.
    fn places(&self) -> Vec<&Place> {
        match self {
            Self::Assign { target, value } => {
                let operands = value.operands().into_iter();
                operands.filter_map(|operand| operand.place()).chain([target]).collect()
            }
            Self::End(place) | Self::Freeze { owner: place, .. } => vec![place],
            Self::StorageLive(_) | Self::StorageDead(_) | Self::Thaw { .. } => Vec::new(),
        }
    }

    /// The local that the statement names as a whole and not as a place.
    fn whole_local(&self) -> Option<LocalId> {
        match self {
            Self::StorageLive(local) | Self::StorageDead(local) => Some(*local),
            Self::Freeze { view, .. } | Self::Thaw { view } => Some(*view),
            Self::Assign { .. } | Self::End(_) => None,
        }
    }
}

impl TerminatorKind {
    /// The places that the terminator names.
    fn places(&self) -> Vec<&Place> {
        match self {
            Self::SwitchBool { condition, .. } => condition.place().into_iter().collect(),
            Self::SwitchTag { subject, .. } => vec![subject],
            Self::Call { arguments, result, .. } => {
                let taken = arguments.iter().filter_map(|argument| argument.operand.place());
                taken.chain(result).collect()
            }
            Self::Goto(_) | Self::Return => Vec::new(),
        }
    }
}
