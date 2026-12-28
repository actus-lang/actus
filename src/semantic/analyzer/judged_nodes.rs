//! What the analysis keeps of the nodes of the owner that it judges, beside their records
//! (ADR-0148, step M1).
//!
//! REQ-CG-0048, REQ-CG-0050: a `NodeId` is unique inside one owner, so these tables belong to one
//! owner: `Analyzer::record_nodes` opens them with the records of the owner.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::ast::{Expr, NodeId, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::calls::VerbSignature;
use crate::semantic::resolutions::BodyResolutions;
use crate::semantic::views::{ArmValue, ConditionalOrigin};

/// A node that is judged: its identity, by which the analysis keeps what it finds of the node, and
/// its place in the source, for the messages.
#[derive(Clone, Copy, Debug)]
pub(in crate::semantic) struct JudgedNode {
    pub(in crate::semantic) id: NodeId,
    pub(in crate::semantic) span: SourceSpan,
}

impl JudgedNode {
    pub(in crate::semantic) fn of(expression: &Expr) -> Self {
        Self { id: expression.id(), span: expression.span() }
    }
}

/// What is kept of the nodes of one owner, by the identity of the node.
/// REQ-CG-0050
#[derive(Default)]
pub(in crate::semantic) struct JudgedNodes {
    /// What the value of each judged `if` and `case` observes and holds (ADR-0046 2.3).
    pub(in crate::semantic) conditional_origins: BTreeMap<NodeId, ConditionalOrigin>,
    /// What is known of the value of each judged arm of an `if` or a `case`.
    pub(in crate::semantic) arm_values: BTreeMap<NodeId, ArmValue>,
    /// The signature that each judged call of the program took: of a verb, a role method, a C
    /// function or the instance of a generic verb.
    pub(in crate::semantic) call_signatures: BTreeMap<NodeId, VerbSignature>,
    /// What each judged call and each judged constructor and pattern of a variant names.
    pub(in crate::semantic) resolutions: BodyResolutions,
    /// The arguments that take part in their call as `ins` without the word (REQ-OWN-0133).
    pub(in crate::semantic) inferred_loans: BTreeSet<NodeId>,
    /// The type that its place gave each judged constructor that names none (REQ-TYPE-0094).
    pub(in crate::semantic) constructed_types: BTreeMap<NodeId, TypeName>,
    /// Those of `constructed_types` whose `Result` holds a view and whose payload is a conditional:
    /// its arms observe what they choose, which the rewriting before the analysis can write only
    /// where the type of the constructor is written (REQ-VIEW-0109).
    pub(in crate::semantic) observing_constructors: BTreeMap<NodeId, TypeName>,
    /// The arena that each judged placement puts its value into.
    pub(in crate::semantic) placed_arenas: BTreeMap<NodeId, usize>,
    /// The identities of the borrows that were taken while the read of a part of a value that
    /// nothing holds was judged, by the read: what the value and its arguments observe.
    pub(in crate::semantic) read_borrows: BTreeMap<NodeId, Range<usize>>,
    /// The expressions that are the value of an arm of a `case` or an `if` whose value is used:
    /// such a tail is received by the construct, not discarded (REQ-TYPE-0019).
    pub(in crate::semantic) value_tails: BTreeSet<NodeId>,
    /// The `if` statements that are the value of the block they end, as the last statement of an
    /// arm of a `case` whose value is used, and the expressions and the `if` statements that end
    /// their arms. A release of the short form of a conditional is written before such a value
    /// (REQ-OWN-0111).
    pub(in crate::semantic) valued_if_tails: BTreeSet<NodeId>,
    /// The `if`s that are discarded, and what ends the arms of such a conditional: a value that is
    /// handed over there has no receiver (REQ-CLEAN-0098).
    pub(in crate::semantic) unreceived_values: BTreeSet<NodeId>,
    /// The `case`s and `if`s whose value a `return` returns and that are not judged yet. Each of
    /// their arms leaves the verb by a `return` of its own, so each arm gets an exit list of its
    /// own (ADR-0125). The conditional takes its mark: another `return`, in an arm, says nothing
    /// about it.
    pub(in crate::semantic) returned_conditionals: BTreeSet<NodeId>,
}
