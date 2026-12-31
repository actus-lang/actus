//! The actions that a body gets, in the order in which they happen.

use crate::lexer::SourceSpan;
use crate::mira::action::{
    Origin, Rvalue, Source, Statement, StatementKind, Terminator, TerminatorKind,
};
use crate::mira::body::Block;
use crate::mira::place::Place;

use super::bodies::BodyBuilder;

/// A block that still takes actions.
#[derive(Default)]
pub(super) struct OpenBlock {
    statements: Vec<Statement>,
}

impl BodyBuilder<'_> {
    /// Writes one action down. Where control has left, no action happens.
    /// REQ-CG-0101
    pub(super) fn act(&mut self, kind: StatementKind, span: SourceSpan, origin: Origin) {
        if let Some(open) = &mut self.open {
            open.statements.push(Statement { kind, source: Source { span, origin } });
        }
    }

    pub(super) fn assign(&mut self, target: Place, value: Rvalue, span: SourceSpan) {
        self.act(StatementKind::Assign { target, value }, span, Origin::Written);
    }

    /// Ends the open block with `kind`.
    /// REQ-CG-0100
    pub(super) fn terminate(&mut self, kind: TerminatorKind, span: SourceSpan, origin: Origin) {
        if let Some(OpenBlock { statements }) = self.open.take() {
            let terminator = Terminator { kind, source: Source { span, origin } };
            self.blocks.push(Block { statements, terminator });
        }
    }
}
