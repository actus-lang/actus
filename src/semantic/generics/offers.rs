//! What an expression offers before the analysis judges it.
//!
//! REQ-TYPE-0084: an action finds out who takes part in it before it judges the participants. The
//! type of a participant is what its declarations name; what happens to it, only the action says.

use crate::ast::{Block, CaseBranch, Expr, IfBranch, TypeName};
use crate::semantic::NodeYield;
use crate::semantic::analyzer::{Analyzer, canonical_type_name};
use crate::semantic::expression_types::{Arms, Handed, body_ends, handed_value};
use crate::semantic::types::BlockValue;

impl Analyzer {
    /// The type of what `expression` offers ([`Analyzer::offered`]), as the unit spells it.
    pub(in crate::semantic) fn offered_type(&self, expression: &Expr) -> Option<TypeName> {
        match self.offered(expression)? {
            NodeYield::Leaves { named } => Some(self.spelled(named?, expression.span())),
            handed => Some(self.yielded_type(handed, expression.span())),
        }
    }

    /// The text that names the type of what `expression` offers.
    pub(in crate::semantic) fn offered_type_name(&self, expression: &Expr) -> Option<String> {
        self.offered_type(expression).as_ref().map(canonical_type_name)
    }

    /// What `expression` hands over as its declarations say it, without a judgement: a name is
    /// not read, no owner moves and no index is checked. A node that the analysis has finished
    /// answers by its record. `None` for the call of a generic verb whose type arguments the call
    /// leaves open, and for an action of the language.
    /// REQ-TYPE-0084, REQ-CG-0082
    pub(in crate::semantic) fn offered(&self, expression: &Expr) -> Handed {
        if let Some(recorded) = self.recorded(expression.id()) {
            return Some(recorded);
        }
        let offered = match expression {
            Expr::Call { callee, resolved_type: Some(made), .. }
                if crate::ast::is_type_constructor_callee(callee) =>
            {
                handed_value(made)
            }
            Expr::Call { .. } => self.called_type(expression).as_ref().and_then(handed_value),
            Expr::If { then_branch, else_branch, .. } => {
                self.offered_by_if(then_branch, else_branch.as_ref())
            }
            Expr::Case { subject, branches, .. } => self.offered_by_case(subject, branches),
            _ => self.yield_of_form(expression, &|part| self.offered(part)),
        };
        self.note_offer(expression, offered);
        offered
    }

    /// What the first arm of an `if` that hands a value over offers.
    fn offered_by_if(&self, then_branch: &Block, otherwise: Option<&IfBranch>) -> Handed {
        self.if_ends(then_branch, otherwise).flatten().find_map(|end| match end {
            BlockValue::Expression(expression) => self.offered(expression),
            BlockValue::If { then_branch, else_branch, .. } => {
                self.offered_by_if(then_branch, else_branch)
            }
        })
    }

    /// What the first arm of a `case` that hands a value over offers; the binding of a pattern
    /// offers the slot of its variant.
    /// REQ-TYPE-0061, REQ-TYPE-0058
    fn offered_by_case(&self, subject: &Expr, branches: &[CaseBranch]) -> Handed {
        let leaves = |branch: &CaseBranch| branch.body.always_leaves();
        let arms = if branches.iter().all(leaves) { Arms::Written } else { Arms::Staying };
        branches.iter().find_map(|branch| {
            body_ends(&branch.body, arms).into_iter().find_map(|end| match end {
                Expr::Identifier { name, .. } => self
                    .pattern_binding_type(
                        &branch.pattern,
                        name,
                        self.offered_type(subject).as_ref(),
                    )
                    .as_ref()
                    .and_then(handed_value)
                    .or_else(|| self.offered(end)),
                _ => self.offered(end),
            })
        })
    }
}
