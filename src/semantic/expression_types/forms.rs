//! What each form of expression hands over, as the action that judged it says (ADR-0148, step M1).

use crate::ast::{Expr, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;

use super::recording::handed_value;
use super::table::NodeYield;

/// What an action that the analysis has judged hands over; `None` when its type names no
/// declaration, so its node gets no record (REQ-CG-0049).
pub(in crate::semantic) type Handed = Option<NodeYield>;

impl Analyzer {
    /// What the call at `span` hands over when its action makes a value of `type_name`: nothing
    /// when the type is `Void`.
    /// REQ-CG-0051, REQ-CG-0052
    pub(in crate::semantic) fn call_makes(
        &mut self,
        span: SourceSpan,
        type_name: TypeName,
    ) -> Handed {
        let handed = handed_value(&type_name);
        self.inferred_expression_types.insert(self.expression_cache_key(span), type_name);
        handed
    }

    /// Records the call `call`, which its action judged and which hands over `handed`. Where control
    /// leaves an operand of the call, the action never takes place and `handed` is what its form
    /// names.
    /// REQ-CG-0080, REQ-CG-0051
    pub(in crate::semantic) fn record_call(&self, call: &Expr, handed: Handed) {
        let recorded = match call.always_leaves() {
            true => Some(NodeYield::Leaves { named: handed.and_then(NodeYield::named_type) }),
            false => handed,
        };
        if let Some(recorded) = recorded {
            self.record(call.id(), recorded);
        }
    }
}
