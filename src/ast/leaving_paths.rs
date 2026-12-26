//! Whether a part of a program leaves the verb or the loop that it stands in:
//! on some path, or on every one, so that nothing after it runs.

use super::{Block, CaseBody, CaseBranch, Expr, IfBranch, Stmt, UnaryOp};

/// The exits that a search looks for.
#[derive(Clone, Copy)]
struct Exits {
    /// A `return`, or a `?`.
    of_the_verb: bool,
    /// A `break` of the loop around the part.
    breaks: bool,
    /// A `continue` of the loop around the part.
    continues: bool,
}

impl Exits {
    const ANY: Self = Self { of_the_verb: true, breaks: true, continues: true };
    const BREAK: Self = Self { of_the_verb: false, breaks: true, continues: false };

    /// The exits of a part inside a loop of its own that leave the loop's surroundings too.
    fn inside_loop(self) -> Self {
        Self { breaks: false, continues: false, ..self }
    }
}

impl Expr {
    /// Whether the evaluation of the expression may leave the verb or the
    /// loop it stands in: an arm of a conditional value in it holds a
    /// `return`, a `break`, a `continue` or a `?`.
    pub fn may_leave(&self) -> bool {
        self.has_exit(Exits::ANY)
    }

    fn has_exit(&self, exits: Exits) -> bool {
        let takes = match self {
            Self::Try { .. } => exits.of_the_verb,
            Self::If { then_branch, else_branch, .. } => {
                then_branch.has_exit(exits)
                    || else_branch.as_ref().is_some_and(|branch| branch.has_exit(exits))
            }
            Self::Case { branches, .. } => branches.iter().any(|branch| branch.has_exit(exits)),
            // Any other operator evaluates it on every path: it is a part.
            Self::Binary { operator, right, .. } if operator.is_logical() => right.has_exit(exits),
            _ => false,
        };
        takes || self.evaluated_parts().into_iter().any(|part| part.has_exit(exits))
    }

    /// Whether evaluating the expression leaves the verb or the loop on every
    /// path: one of its parts is a conditional whose every arm leaves.
    pub fn always_leaves(&self) -> bool {
        self.leaving_part().is_some()
    }

    /// The part at which evaluating the expression leaves the verb or the loop on every path:
    /// the conditional whose every arm leaves.
    pub fn leaving_part(&self) -> Option<&Expr> {
        if self.arms_always_leave() {
            return Some(self);
        }
        self.evaluated_parts().into_iter().find_map(Self::leaving_part)
    }

    /// Whether the expression is a conditional that leaves the verb or the
    /// loop in every one of its arms, so it yields no value.
    pub fn arms_always_leave(&self) -> bool {
        match self {
            Self::If { then_branch, else_branch, .. } => {
                then_branch.always_leaves()
                    && else_branch.as_ref().is_some_and(IfBranch::always_leaves)
            }
            Self::Case { branches, .. } => {
                branches.iter().all(|branch| branch.body.always_leaves())
            }
            _ => false,
        }
    }

    /// Whether the expression is a number or a truth that no value is computed for: a conditional
    /// whose every arm leaves, or an operator over nothing else. Such an operand names no type.
    /// REQ-TYPE-0077
    pub fn leaves_without_a_type(&self) -> bool {
        match self.ungrouped() {
            Self::Unary { operator: UnaryOp::LogicalNot, .. } => false,
            Self::Unary { expression, .. } => expression.leaves_without_a_type(),
            Self::Binary { left, operator, right, .. } => {
                let typed = operator.is_comparison() || operator.is_logical();
                let shifts = !operator.requires_same_operand_type();
                !typed && left.leaves_without_a_type() && (shifts || right.leaves_without_a_type())
            }
            conditional => conditional.arms_always_leave(),
        }
    }
}

impl CaseBranch {
    fn has_exit(&self, exits: Exits) -> bool {
        self.guard.as_ref().is_some_and(|guard| guard.has_exit(exits))
            || match &self.body {
                CaseBody::Expression(value) => value.has_exit(exits),
                CaseBody::Block(block) => block.has_exit(exits),
            }
    }
}

impl CaseBody {
    /// [`Block::always_leaves`] for the arm of a `case`.
    pub fn always_leaves(&self) -> bool {
        match self {
            Self::Expression(value) => value.always_leaves(),
            Self::Block(block) => block.always_leaves(),
        }
    }
}

impl Block {
    /// Whether the statements of the block may leave the verb or the loop
    /// that the block stands in.
    pub fn may_leave(&self) -> bool {
        self.has_exit(Exits::ANY)
    }

    fn has_exit(&self, exits: Exits) -> bool {
        self.statements.iter().any(|statement| statement.has_exit(exits))
    }

    /// Whether the block leaves the verb or the loop it stands in on every
    /// path, so that nothing after it runs: one of its statements does.
    pub fn always_leaves(&self) -> bool {
        self.statements.iter().any(Stmt::always_leaves)
    }
}

impl IfBranch {
    fn has_exit(&self, exits: Exits) -> bool {
        match self {
            Self::Block(block) => block.has_exit(exits),
            Self::ElseIf(nested) => nested.has_exit(exits),
        }
    }

    /// [`Block::always_leaves`] for the `else` of an `if`.
    pub fn always_leaves(&self) -> bool {
        match self {
            Self::Block(block) => block.always_leaves(),
            Self::ElseIf(nested) => nested.arms_always_leave(),
        }
    }
}

impl Stmt {
    /// Whether the statement leaves the verb or the loop it stands in on
    /// every path: a `return`, a `break` or a `continue`, a conditional whose
    /// every arm leaves, a block that does, and a `loop` that no `break` ends.
    /// REQ-OWN-0097
    pub fn always_leaves(&self) -> bool {
        match self {
            Self::Return { .. } | Self::Break { .. } | Self::Continue { .. } => true,
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.always_leaves()
                    || then_branch.always_leaves()
                        && else_branch.as_ref().is_some_and(IfBranch::always_leaves)
            }
            Self::Block(block) => block.always_leaves(),
            Self::Loop(body) => !body.has_exit(Exits::BREAK),
            Self::OwnerDecl { initializer: value, .. }
            | Self::Expression { expression: value, .. } => value.always_leaves(),
            Self::Assignment { target, value, .. }
            | Self::CompoundAssignment { target, value, .. } => {
                target.indexes().into_iter().chain([value]).any(Expr::always_leaves)
            }
            Self::ForRange { start, end, .. } => start.always_leaves() || end.always_leaves(),
            Self::ForArray { collection, .. } => collection.always_leaves(),
            Self::Drop { .. } => false,
        }
    }

    fn has_exit(&self, exits: Exits) -> bool {
        match self {
            Self::Return { value, .. } => exits.of_the_verb || value.has_exit(exits),
            Self::Break { .. } => exits.breaks,
            Self::Continue { .. } => exits.continues,
            Self::OwnerDecl { initializer: value, .. }
            | Self::Expression { expression: value, .. } => value.has_exit(exits),
            Self::Assignment { target, value, .. }
            | Self::CompoundAssignment { target, value, .. } => {
                target.indexes().into_iter().chain([value]).any(|part| part.has_exit(exits))
            }
            Self::If { condition, then_branch, else_branch, .. } => {
                condition.has_exit(exits)
                    || then_branch.has_exit(exits)
                    || else_branch.as_ref().is_some_and(|branch| branch.has_exit(exits))
            }
            Self::Block(nested) => nested.has_exit(exits),
            Self::Loop(body) => body.has_exit(exits.inside_loop()),
            Self::ForRange { start, end, body, .. } => {
                start.has_exit(exits) || end.has_exit(exits) || body.has_exit(exits.inside_loop())
            }
            Self::ForArray { collection, body, .. } => {
                collection.has_exit(exits) || body.has_exit(exits.inside_loop())
            }
            Self::Drop { .. } => false,
        }
    }
}
