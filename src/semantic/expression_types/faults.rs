//! The check of the records of a program against its nodes (ADR-0148, step
//! M1): whether the records were kept for this program, which node has to
//! have a record, which may not, and which records have to agree.

use std::collections::BTreeSet;

use crate::ast::{
    Block, CaseBody, DeclarationId, DeclarationIdentity, Expr, HeldType, Holding, IfBranch, Node,
    NodeId, Owner, OwnerBody, Place, Program, Stmt, TypeId, UnaryOp, VerbDecl,
};

use super::joined_arms::agreed_yield;
use super::places::place_faults;
use super::table::{BodyTypes, NodeYield, ProgramTypes};

/// A node whose record breaks REQ-CG-0049, REQ-CG-0050 or REQ-CG-0054, or an
/// owner whose records break REQ-CG-0053.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TypeFault {
    /// The verb, the method (`Role for Type::name`), the constant or the pack
    /// that owns the node, by the name its [`Owner`] has. Where records are
    /// kept and the program has no owner, the place in words
    /// ([`crate::ast::OwnerId`]).
    pub owner: String,
    /// The identity of the node inside its owner. `None` when the fault is of
    /// all the records kept for the owner and of no single node.
    pub node: Option<NodeId>,
    /// The rule that the record of the node, or the records of the owner,
    /// break.
    pub kind: TypeFaultKind,
}

/// How the record of a node, or the records of an owner, break a rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TypeFaultKind {
    /// REQ-CG-0050: an expression, a place or a node that introduces a
    /// participant, of an owner that the analysis judges, has no record.
    Missing,
    /// REQ-CG-0050: a record stands under an identity that no expression,
    /// place or node that introduces a participant has, or in an owner that
    /// the analysis does not judge.
    Misplaced,
    /// REQ-CG-0049: the recorded type, or a type one of its slots holds at
    /// any depth, names no declaration: a name that no declaration has, or a
    /// builtin of a name that the language declares no type for.
    Unknown,
    /// REQ-CG-0050: the node was recorded a second time with another record.
    /// It keeps `recorded`; `offered` was refused.
    Contradicts { recorded: NodeYield, offered: NodeYield },
    /// REQ-CG-0054: the node stands where an action takes its value, and it
    /// hands over nothing (REQ-CG-0051). REQ-CG-0057: no fault in the instance
    /// of a generic verb at a node where the verb, as it is written, hands
    /// over a value of a type parameter that the instance gives `Void`.
    ValueExpected,
    /// REQ-CG-0054: the record is not the one that the form of the node
    /// requires.
    Disagreement {
        /// What the node has to agree with.
        with: Agreement,
        /// The record of the node.
        recorded: NodeYield,
        /// The record the node has to have. `None` when the node is a cast
        /// whose target has no identity (REQ-CG-0049).
        required: Option<NodeYield>,
    },
    /// REQ-CG-0053: records are kept at a place where the program has no
    /// owner, so they name the nodes of another program.
    NoOwner,
    /// REQ-CG-0053: the records kept for the owner have `places` places and
    /// the owner gave `given` identities, so they were kept for the owner
    /// that another program has at this place.
    OtherOwner { places: usize, given: usize },
}

/// REQ-CG-0054: what a record has to agree with because of the form of its
/// node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Agreement {
    /// A view hands over what the expression inside it hands over.
    Inner,
    /// A cast hands over an owned value of the type it names.
    CastTarget,
    /// A comparison and a `!` hand over an owned `Bool`.
    Bool,
    /// The value of an arm that stays is the value of its `if` or `case`.
    Conditional,
    /// The value that an owner is declared with and the bounds of a range have the type of the
    /// binding that receives them, and an assigned value has the type of its place.
    Place,
}

impl ProgramTypes {
    /// REQ-CG-0049, REQ-CG-0050, REQ-CG-0053, REQ-CG-0054: the faults of the
    /// records against the nodes of `program`, which has to be the program
    /// whose owners the records were kept for. What a record says is taken as
    /// it stands: whether the node hands over nothing or control leaves it,
    /// and how a value is held, is said where the records are made. Of how a
    /// value is held the check knows only what a form fixes: a cast, a
    /// comparison and a `!` make an owned value, and a conditional holds the
    /// value of its arms as their join does (REQ-CG-0054, REQ-CG-0085).
    ///
    /// The owners are taken in the order of [`Program::owners`], each as
    /// [`owner_faults`] says; then come the places where records are kept and
    /// the program has no owner (REQ-CG-0053), in the order of the places.
    pub(in crate::semantic) fn faults(&self, program: &Program) -> Vec<TypeFault> {
        let mut faults = Vec::new();
        let mut owners = BTreeSet::new();
        for owner in program.owners() {
            owners.insert(owner.id);
            faults.extend(owner_faults(&owner, self.body(owner.id)));
        }
        let ownerless = self.kept_places().filter(|place| !owners.contains(place));
        faults.extend(ownerless.map(|place| TypeFault {
            owner: place.to_string(),
            node: None,
            kind: TypeFaultKind::NoOwner,
        }));
        faults
    }
}

/// REQ-CG-0049, REQ-CG-0050, REQ-CG-0053, REQ-CG-0054: the faults of `kept`,
/// the records kept for `owner`, against the nodes of the owner.
///
/// Records are kept with one place per identity their owner gave. Records
/// with another number of places were kept for the owner that another program
/// has at this place (REQ-CG-0053): that is their one fault, and they are not
/// compared with nodes they do not name.
///
/// Otherwise come first the nodes without a record, with a record they may
/// not have or with a type that names no declaration, by identity; then the
/// refused records, in the order they were offered; then the nodes that hand
/// over nothing where a value is taken and the records that do not agree, in
/// the order the nodes are written. A node without any of these faults is last
/// held to the place that receives it (`place_faults`).
fn owner_faults(owner: &Owner<'_>, kept: Option<&BodyTypes>) -> Vec<TypeFault> {
    let fault = |node, kind| TypeFault { owner: owner.name.to_string(), node, kind };
    let given = owner.node_ids.count();
    if let Some(places) = kept.map(BodyTypes::places).filter(|places| *places != given) {
        return vec![fault(None, TypeFaultKind::OtherOwner { places, given })];
    }
    let unrecorded = BodyTypes::default();
    let records = kept.unwrap_or(&unrecorded);
    let instance = match owner.body {
        OwnerBody::Verb(verb) | OwnerBody::Method { method: verb, .. } => Some(verb),
        OwnerBody::Constant(_) | OwnerBody::Pack(_) => None,
    };
    let mut check = BodyCheck { records, instance, recorded_nodes: BTreeSet::new(), found: vec![] };
    owner.for_each_node(|node| check.node(node));
    let mut found = check.placement(owner);
    found.append(&mut check.found);
    owner.for_each_node(|node| {
        for (node, kind) in place_faults(records, node) {
            if found.iter().all(|(faulty, _)| *faulty != node) {
                found.push((node, kind));
            }
        }
    });
    found.into_iter().map(|(node, kind)| fault(Some(node), kind)).collect()
}

/// REQ-CG-0050: whether the analysis judges the nodes of the owner, so each
/// expression and place of it has a record. The methods of a `perform` of
/// another module are judged with that module, and the default value of a
/// pack field hands nothing over (ADR-0148, "M1: the type of every node").
pub(in crate::semantic) fn is_judged(owner: &OwnerBody<'_>) -> bool {
    match owner {
        OwnerBody::Verb(_) | OwnerBody::Constant(_) => true,
        OwnerBody::Method { perform, .. } => !perform.module_import,
        OwnerBody::Pack(_) => false,
    }
}

/// REQ-CG-0050, REQ-CG-0052: whether the node is one that has a record: an
/// expression, a place, or a node that introduces a participant (the
/// statement that declares an owner, a pattern binding, a `for` binding).
fn has_a_record(node: Node<'_>) -> bool {
    match node {
        Node::Expression(_) | Node::Place(_) | Node::ForBinding(_) | Node::PatternBinding(_) => {
            true
        }
        Node::Statement(statement) => matches!(statement, Stmt::OwnerDecl { .. }),
        Node::Block(_) | Node::Branch(_) | Node::Pattern(_) => false,
    }
}

/// REQ-CG-0049: whether the type, or a type one of its slots holds at any
/// depth, names no declaration: a name that no declaration has, or a builtin
/// of a name that the language declares no type for.
fn names_no_declaration(held: HeldType) -> bool {
    !held.ty.declaration().identity().names_a_declaration()
        || held.ty.arguments().iter().any(|argument| names_no_declaration(*argument))
}

/// REQ-CG-0054: the expressions whose value `expression` takes: its operands,
/// arguments, field values, condition and subject. A view takes none: it
/// hands on whatever the expression inside it hands over. A program is judged
/// without its parentheses (REQ-PARSE-0006), so no form of a node is one.
fn expression_operands(expression: &Expr) -> Vec<&Expr> {
    match expression {
        Expr::Borrow { .. } => Vec::new(),
        // The right operand of `&&` and `||` runs on one path only and is an
        // operand all the same.
        Expr::Binary { left, right, .. } => vec![left, right],
        _ => expression.evaluated_parts(),
    }
}

/// REQ-CG-0054: the expressions whose value `statement` takes: the
/// initializer of an owner, an assigned value, the condition of an `if`, the
/// bounds of a range, the collection of a `for` and the value of a `return`
/// (REQ-OWN-0108). The expression of an expression statement is not one: the
/// statement drops what it hands over.
fn statement_operands(statement: &Stmt) -> Vec<&Expr> {
    match statement {
        Stmt::OwnerDecl { initializer: value, .. }
        | Stmt::Assignment { value, .. }
        | Stmt::CompoundAssignment { value, .. }
        | Stmt::If { condition: value, .. }
        | Stmt::Return { value, .. }
        | Stmt::ForArray { collection: value, .. } => vec![value],
        Stmt::ForRange { start, end, .. } => vec![start, end],
        Stmt::Expression { .. }
        | Stmt::Loop(_)
        | Stmt::Break { .. }
        | Stmt::Continue { .. }
        | Stmt::Drop { .. }
        | Stmt::Block(_) => Vec::new(),
    }
}

/// The arms of a conditional that are asked for the expression that ends
/// them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::semantic) enum Arms {
    /// The arms that stay: they hand over the value of the conditional.
    Staying,
    /// Every arm, also one that leaves on every path and hands over nothing.
    Written,
}

/// REQ-CG-0054: the expressions through which the arms of an `if` or a `case`
/// that stay hand over their values. Any other expression has no arms.
pub(super) fn arm_values(conditional: &Expr) -> Vec<&Expr> {
    arm_ends(conditional, Arms::Staying)
}

/// The expressions that end the arms `arms` of an `if` or a `case` as their
/// values. Any other expression has no arms.
pub(super) fn arm_ends(conditional: &Expr, arms: Arms) -> Vec<&Expr> {
    match conditional {
        Expr::If { then_branch, else_branch, .. } => {
            if_ends(then_branch, else_branch.as_ref(), arms)
        }
        Expr::Case { branches, .. } => {
            branches.iter().flat_map(|branch| body_ends(&branch.body, arms)).collect()
        }
        _ => Vec::new(),
    }
}

/// The expressions that end the arm `body` of a `case` as its values: the arm itself, the
/// expression that ends its block, or the values of the arms of the `if` statement that ends it
/// (REQ-OWN-0111 in ADR-0153).
/// REQ-CG-0054
pub(in crate::semantic) fn body_ends(body: &CaseBody, arms: Arms) -> Vec<&Expr> {
    match body {
        CaseBody::Expression(value) if arms == Arms::Staying && value.always_leaves() => Vec::new(),
        CaseBody::Expression(value) => vec![value.as_ref()],
        CaseBody::Block(block) => block_ends(block, arms),
    }
}

/// The expressions that end the arms of an `if` as their values; an
/// `else if` is the value of the arm it is.
fn if_ends<'a>(
    then_branch: &'a Block,
    otherwise: Option<&'a IfBranch>,
    arms: Arms,
) -> Vec<&'a Expr> {
    let mut ends = block_ends(then_branch, arms);
    match otherwise {
        Some(IfBranch::Block(block)) => ends.extend(block_ends(block, arms)),
        Some(IfBranch::ElseIf(nested)) if arms == Arms::Staying && nested.arms_always_leave() => {}
        Some(IfBranch::ElseIf(nested)) => ends.push(nested),
        None => {}
    }
    ends
}

/// The expressions through which a block arm of an `if` or a `case` hands
/// over its value: its last statement, when that is an expression, or the
/// values of the arms of the `if` statement that ends it, which is the value
/// of the arm (REQ-OWN-0111 in ADR-0153). An arm that leaves on every path
/// hands over none.
fn block_ends(block: &Block, arms: Arms) -> Vec<&Expr> {
    if arms == Arms::Staying && block.always_leaves() {
        return Vec::new();
    }
    match block.statements.last() {
        Some(Stmt::Expression { expression, .. }) => vec![expression],
        Some(Stmt::If { then_branch, else_branch, .. }) => {
            if_ends(then_branch, else_branch.as_ref(), arms)
        }
        _ => Vec::new(),
    }
}

/// The check of the records of one owner while its nodes are met.
struct BodyCheck<'a> {
    records: &'a BodyTypes,
    /// The verb or the method that owns the nodes: the instance of a generic verb says at
    /// which nodes its verb hands over a value of a type parameter that it gives `Void`
    /// (REQ-CG-0057).
    instance: Option<&'a VerbDecl>,
    /// The identities of the nodes that have a record by REQ-CG-0050.
    recorded_nodes: BTreeSet<NodeId>,
    /// The faults that the form of a node shows, in the order the nodes are
    /// written.
    found: Vec<(NodeId, TypeFaultKind)>,
}

impl BodyCheck<'_> {
    /// Meets one node: notes whether it has a record, and checks the record
    /// its form requires. REQ-CG-0054: a node whose value it takes may not
    /// hand over nothing. REQ-CG-0057: in the instance of a generic verb the
    /// nodes at which the verb, as it is written, hands over a value of a type
    /// parameter that the instance gives `Void` hand over nothing, and no
    /// other node may.
    fn node(&mut self, node: Node<'_>) {
        if has_a_record(node) {
            self.recorded_nodes.insert(node.id());
        }
        let operands = match node {
            Node::Expression(expression) => {
                self.agreement(expression);
                expression_operands(expression)
            }
            Node::Statement(statement) => statement_operands(statement),
            Node::Place(Place::Index { index, .. }) => vec![index.as_ref()],
            Node::Branch(branch) => branch.guard.iter().map(Box::as_ref).collect(),
            Node::Place(_)
            | Node::Block(_)
            | Node::ForBinding(_)
            | Node::Pattern(_)
            | Node::PatternBinding(_) => Vec::new(),
        };
        for operand in operands {
            let node = operand.id();
            let nothing = self.records.recorded(node) == Some(NodeYield::Nothing);
            let of_parameter = self.instance.is_some_and(|verb| verb.hands_over_void_at(node));
            if nothing && !of_parameter {
                self.found.push((node, TypeFaultKind::ValueExpected));
            }
        }
    }

    /// REQ-CG-0054: checks the record that the form of `expression`
    /// requires. A view has the record of the expression inside it; a cast
    /// hands over an owned value of its target type, and a comparison and a
    /// `!` hand over an owned `Bool`, unless their record says that control
    /// leaves; the value of an arm that stays is the value of its
    /// conditional, held the same way or owned beside an arm that only
    /// observes (REQ-CG-0085).
    fn agreement(&mut self, expression: &Expr) {
        let Some(recorded) = self.records.recorded(expression.id()) else { return };
        let node = expression.id();
        match expression {
            Expr::Borrow { expression: inner, .. } => {
                if let Some(required) = self.records.recorded(inner.id()) {
                    self.require(node, Agreement::Inner, recorded, Some(required));
                }
            }
            _ if matches!(recorded, NodeYield::Leaves { .. }) => {}
            Expr::Cast { target, .. } => {
                let required = HeldType::of(target).ok().map(NodeYield::Value);
                self.require(node, Agreement::CastTarget, recorded, required);
            }
            Expr::Unary { operator: UnaryOp::LogicalNot, .. } => {
                self.require(node, Agreement::Bool, recorded, Some(owned_bool()));
            }
            Expr::Binary { operator, .. } if operator.is_comparison() => {
                self.require(node, Agreement::Bool, recorded, Some(owned_bool()));
            }
            Expr::If { .. } | Expr::Case { .. } if matches!(recorded, NodeYield::Value(_)) => {
                self.arms_agreement(expression, recorded);
            }
            _ => {}
        }
    }

    /// REQ-CG-0054, REQ-CG-0085: `recorded`, the record of `conditional`, is the join of what its
    /// arms that stay hand over: one arm hands over just that, and every other one agrees with it.
    fn arms_agreement(&mut self, conditional: &Expr, recorded: NodeYield) {
        let arms = arm_values(conditional).into_iter().map(Expr::id);
        let handed = arms.filter_map(|arm| Some((arm, self.records.recorded(arm)?)));
        let staying = handed.filter(|(_, handed)| !matches!(handed, NodeYield::Leaves { .. }));
        let staying = staying.collect::<Vec<_>>();
        let given = staying.iter().any(|(_, handed)| *handed == recorded);
        for (arm, handed) in staying {
            if !given || agreed_yield(recorded, handed) != Some(recorded) {
                self.require(arm, Agreement::Conditional, handed, Some(recorded));
            }
        }
    }

    /// Notes a disagreement of `node` when its record is not the required
    /// one.
    fn require(
        &mut self,
        node: NodeId,
        with: Agreement,
        recorded: NodeYield,
        required: Option<NodeYield>,
    ) {
        if required != Some(recorded) {
            self.found.push((node, TypeFaultKind::Disagreement { with, recorded, required }));
        }
    }

    /// REQ-CG-0050, REQ-CG-0049: the faults of where the records of `owner`
    /// stand, by identity, followed by the records that were refused. An
    /// identity the owner did not give is the fault of REQ-CG-0048 and is not
    /// looked at.
    fn placement(&self, owner: &Owner<'_>) -> Vec<(NodeId, TypeFaultKind)> {
        let judged = is_judged(&owner.body);
        let mut faults = Vec::new();
        for node in owner.node_ids.given() {
            let has_a_record = judged && self.recorded_nodes.contains(&node);
            let kind = match self.records.recorded(node) {
                None if has_a_record => TypeFaultKind::Missing,
                Some(_) if !has_a_record => TypeFaultKind::Misplaced,
                Some(NodeYield::Value(held)) if names_no_declaration(held) => {
                    TypeFaultKind::Unknown
                }
                _ => continue,
            };
            faults.push((node, kind));
        }
        let refused = self.records.contradictions().iter().map(|refused| {
            let (recorded, offered) = (refused.recorded, refused.offered);
            (refused.node, TypeFaultKind::Contradicts { recorded, offered })
        });
        faults.extend(refused);
        faults
    }
}

/// REQ-CG-0052: an owned `Bool`, the value a comparison and a `!` make.
fn owned_bool() -> NodeYield {
    let declaration = DeclarationIdentity::Builtin { name: "Bool".to_owned() };
    let ty = TypeId::intern(DeclarationId::intern(declaration), &[]);
    NodeYield::Value(HeldType { ty, holding: Holding::Owned })
}
