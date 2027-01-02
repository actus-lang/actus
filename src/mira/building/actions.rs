//! The actions that a body gets, in the order in which they happen.

use crate::ast::HeldType;
use crate::lexer::SourceSpan;
use crate::mira::action::{
    Argument, BuiltValue, Constant, Operand, Origin, Rvalue, Source, Statement, StatementKind,
    Terminator, TerminatorKind,
};
use crate::mira::body::{Block, BlockId};
use crate::mira::place::Place;
use crate::semantic::Callee;

use super::bodies::BodyBuilder;

/// A block that still takes actions.
pub(super) struct OpenBlock {
    block: BlockId,
    statements: Vec<Statement>,
}

impl OpenBlock {
    /// The block, and how many actions it has so far.
    pub(super) fn position(&self) -> (BlockId, usize) {
        (self.block, self.statements.len())
    }
}

/// The action that makes a value, with its participants ready.
pub(super) enum Making {
    Value(Rvalue),
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
    },
    /// A value of the type `contents` in a block of its own.
    Box {
        contents: HeldType,
        value: BuiltValue,
    },
}

impl BodyBuilder<'_> {
    /// Writes one action down. Where control has left, no action happens.
    /// REQ-CG-0101
    pub(super) fn act(&mut self, kind: StatementKind, span: SourceSpan, origin: Origin) {
        if let Some(open) = &mut self.open {
            open.statements.push(Statement { kind, source: Source { span, origin } });
        }
    }

    /// Performs `making` and puts what it gives at `target`. A call ends its block, and control
    /// goes on in a new one. A callee gives no value without bytes: the value is made where the
    /// caller takes it.
    /// REQ-CG-0100, REQ-CG-0057
    pub(super) fn put(&mut self, target: Option<Place>, making: Making, span: SourceSpan) {
        match (making, target) {
            (call @ Making::Call { .. }, Some(target)) if self.takes_nothing(&target) => {
                self.put(None, call, span);
                let value = Rvalue::Use(Operand::Constant(Constant::nothing()));
                self.act(StatementKind::Assign { target, value }, span, Origin::Written);
            }
            (Making::Value(value), Some(target)) => {
                self.act(StatementKind::Assign { target, value }, span, Origin::Written);
            }
            (Making::Box { contents, value }, Some(target)) => {
                self.build((contents, value), target, span);
            }
            (Making::Value(_) | Making::Box { .. }, None) => {}
            (Making::Call { callee, arguments }, result) if self.open.is_some() => {
                let next = self.new_block();
                let call = TerminatorKind::Call { callee, arguments, result, next };
                self.terminate(call, span, Origin::Written);
                self.enter(next);
            }
            (Making::Call { .. }, _) => {}
        }
    }

    /// Whether the place `target` takes a value without bytes.
    /// REQ-CG-0057
    fn takes_nothing(&self, target: &Place) -> bool {
        target.slot(&self.body).is_some_and(HeldType::holds_nothing)
    }

    /// A new block, which gets its actions when it is entered.
    pub(super) fn new_block(&mut self) -> BlockId {
        self.blocks.push(None);
        BlockId(self.blocks.len() - 1)
    }

    /// The next actions happen in `block`.
    pub(super) fn enter(&mut self, block: BlockId) {
        self.open = Some(OpenBlock { block, statements: Vec::new() });
    }

    /// Ends the open block with `kind`.
    /// REQ-CG-0100
    pub(super) fn terminate(&mut self, kind: TerminatorKind, span: SourceSpan, origin: Origin) {
        if let Some(OpenBlock { block, statements }) = self.open.take() {
            let terminator = Terminator { kind, source: Source { span, origin } };
            self.blocks[block.0] = Some(Block { statements, terminator });
        }
    }
}
