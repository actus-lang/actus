//! Where the analysis makes the records of what the nodes hand over
//! (ADR-0148, step M1).
//!
//! REQ-CG-0050: the action that judges a node makes its record when it
//! finishes the node, while the scopes of the node are open and the type that
//! its place expects is known. A record is the answer of the analysis at that
//! moment; nothing works it out again afterwards.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, HeldType, Holding, NodeId, Owner, OwnerId, Place, Role, Stmt, TypeId, TypeName,
};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::{Analyzer, JudgedNodes, expression_span};
use crate::semantic::errors::SemanticError;
use crate::semantic::implied_releases::ShortForm;
use crate::semantic::model::LiteralFact;
use crate::semantic::resolutions::{BodyResolutions, CallableId, Callee, ProgramResolutions};

use super::forms::Handed;
use super::table::{BodyTypes, NodeYield, ProgramTypes};
use crate::semantic::types::canonical_type_name;

/// The records that an analysis makes: those of the owner it is judging, and
/// those of the owners it has judged.
#[derive(Default)]
pub(crate) struct Recording {
    /// The records of the owner that is being judged; `None` between owners,
    /// where the analysis judges declarations and no node (REQ-CG-0050). A
    /// check that only reads the analysis makes records too, so the table is
    /// reached through a shared reference.
    open: RefCell<Option<BodyTypes>>,
    /// The types that nodes offered before they were judged, in a build with debug assertions.
    offers: RefCell<BTreeMap<NodeId, TypeId>>,
    /// What calls named before they were judged, in a build with debug assertions.
    offered_callees: RefCell<BTreeMap<NodeId, Callee>>,
    /// The offers that were found for the question that is being answered.
    asked: RefCell<Option<BTreeMap<NodeId, Handed>>>,
    /// The literals of the owner that is being judged, each with its place in the facts of the
    /// editor, which name the type of its record.
    literals: Vec<(usize, NodeId)>,
    /// Where the literals stand that the facts of the editor hold. The instances of a generic verb
    /// repeat the literals of the verb.
    literal_spans: BTreeSet<SourceSpan>,
    /// The records of the owners that were judged (REQ-CG-0053).
    kept: ProgramTypes,
    /// What the calls and the variants of those owners name (REQ-CG-0090, REQ-CG-0092).
    resolutions: ProgramResolutions,
    /// Which body each of those owners is (REQ-CG-0089).
    bodies: BTreeMap<OwnerId, CallableId>,
}

impl Recording {
    /// REQ-CG-0053: the records of every owner that was judged: what its nodes hand over, and what
    /// its calls and its variants name; and which body each of them is.
    pub(crate) fn into_kept(
        self,
    ) -> (ProgramTypes, ProgramResolutions, BTreeMap<OwnerId, CallableId>) {
        (self.kept, self.resolutions, self.bodies)
    }

    /// Which body the owner `owner`, which was judged, is, and what its calls and its variants name.
    pub(in crate::semantic) fn kept_body(
        &self,
        owner: OwnerId,
    ) -> Option<(&CallableId, &BodyResolutions)> {
        Some((self.bodies.get(&owner)?, self.resolutions.body(owner)?))
    }
}

impl Analyzer {
    /// REQ-CG-0050: judges `owner` with `judge` and keeps the records that
    /// the judgement makes of its nodes. The records of an owner that is
    /// rejected are dropped with the analysis.
    pub(in crate::semantic) fn judge_owner(
        &mut self,
        owner: &Owner<'_>,
        judge: impl FnOnce(&mut Self) -> Result<(), SemanticError>,
    ) -> Result<(), SemanticError> {
        let judged = self.record_nodes(judge);
        self.keep_short_forms(owner.id);
        let observing = std::mem::take(&mut self.nodes.observing_constructors);
        self.observing_constructors.entry(owner.id).or_default().extend(observing);
        let body = judged?;
        self.keep_parameter_values(owner, &body);
        self.recording.kept.keep(owner, body);
        let resolutions = std::mem::take(&mut self.nodes.resolutions);
        self.assert_names_what_was_judged(&resolutions);
        self.recording.resolutions.keep(owner, resolutions);
        let body = self.current_callable.iter().map(|body| (owner.id, body.clone()));
        self.recording.bodies.extend(body);
        let lent = std::mem::take(&mut self.nodes.inferred_loans);
        self.inferred_loans.entry(owner.id).or_default().extend(lent);
        let constructed = std::mem::take(&mut self.nodes.constructed_types);
        self.constructed_types.entry(owner.id).or_default().extend(constructed);
        Ok(())
    }

    /// REQ-OWN-0111: keeps what the short forms of the conditionals of `owner` mean, also when it
    /// is rejected.
    fn keep_short_forms(&mut self, owner: OwnerId) {
        let releases = std::mem::take(&mut self.arm_releases);
        if !releases.is_empty() {
            let mut value_tails = std::mem::take(&mut self.nodes.value_tails);
            value_tails.append(&mut self.nodes.valued_if_tails);
            self.short_forms.insert(owner, ShortForm { releases, value_tails });
        }
    }

    /// Judges nodes with `judge` and gives back the records that the judgement makes of them. A
    /// rule reads them while it judges (REQ-CG-0079); who judges an owner of REQ-CG-0050 keeps them.
    pub(in crate::semantic) fn record_nodes(
        &mut self,
        judge: impl FnOnce(&mut Self) -> Result<(), SemanticError>,
    ) -> Result<BodyTypes, SemanticError> {
        *self.recording.open.get_mut() = Some(BodyTypes::default());
        self.recording.offers.get_mut().clear();
        self.recording.offered_callees.get_mut().clear();
        self.nodes = JudgedNodes::default();
        let judged = judge(self);
        let body = self.recording.open.get_mut().take().unwrap_or_default();
        self.type_literal_facts(&body);
        judged.map(|()| body)
    }

    /// Keeps the literal `literal` for the editor. Its type is the one of its record, which the
    /// place that receives the literal may still have to make ([`Self::type_literal_facts`]).
    pub(in crate::semantic) fn record_literal_fact(&mut self, literal: &Expr) {
        let (kind, value, suffix) = match literal {
            Expr::Integer { value, suffix, .. } => ("integer", value.clone(), suffix),
            Expr::FloatLiteral { value, suffix, .. } => ("float", value.clone(), suffix),
            Expr::BoolLiteral { value, .. } => ("boolean", value.to_string(), &None),
            _ => return,
        };
        let (span, facts) = (expression_span(literal), &mut self.model.literal_facts);
        if !self.recording.literal_spans.insert(span) {
            return;
        }
        self.recording.literals.push((facts.len(), literal.id()));
        facts.push(LiteralFact { span, kind, value, suffix: suffix.clone(), type_name: None });
    }

    /// REQ-DIAG-0035: names, in the facts of the literals of the owner that was judged with the
    /// records `body`, the type that each literal hands over.
    fn type_literal_facts(&mut self, body: &BodyTypes) {
        for (fact, literal) in std::mem::take(&mut self.recording.literals) {
            let Some(NodeYield::Value(held)) = body.recorded(literal) else { continue };
            let named = self.spelled(held, self.model.literal_facts[fact].span);
            self.model.literal_facts[fact].type_name = Some(canonical_type_name(&named));
        }
    }

    /// REQ-CG-0054: keeps, for the instances of the generic verb `owner` that was judged with
    /// the records `body`, the nodes that hand over a value of the type of a type parameter of
    /// the verb, each with the name of that parameter. In an instance that gives the
    /// parameter `Void` such a node hands over nothing ([`crate::semantic::WrittenVerb`]).
    fn keep_parameter_values(&mut self, owner: &Owner<'_>, body: &BodyTypes) {
        let Some(written) = self.written_verb.as_mut() else { return };
        for node in owner.node_ids.given() {
            let Some(NodeYield::Value(held)) = body.recorded(node) else { continue };
            let identity = held.ty.declaration().identity();
            let parameter = identity.declared_name().filter(|_| identity.is_type_parameter());
            if let Some(name) = parameter {
                written.parameter_values.insert(node, name.to_owned());
            }
        }
    }

    /// REQ-CG-0050: records what `node` hands over, once (`BodyTypes::record`).
    pub(in crate::semantic) fn record(&self, node: NodeId, handed: NodeYield) {
        if let Some(body) = self.recording.open.borrow_mut().as_mut() {
            body.record(node, handed);
        }
    }

    /// The record of `node`, when the owner that is being judged has one.
    pub(in crate::semantic) fn recorded(&self, node: NodeId) -> Option<NodeYield> {
        self.recording.open.borrow().as_ref().and_then(|body| body.recorded(node))
    }

    /// REQ-CG-0050: makes the record of `expression`, which the analysis has
    /// just finished. REQ-CG-0055: an unsuffixed integer literal makes none
    /// here; the action that receives it does, and an operand of `expression`
    /// that no action gave a type is an `Int`.
    pub(in crate::semantic) fn settle(&self, expression: &Expr) {
        if expression.is_plain_numeric_literal() {
            return;
        }
        self.settle_received_literals(expression);
        if let Some(handed) = self.handed_over(expression) {
            self.assert_offer_agrees(expression, handed);
            self.record(expression.id(), handed);
        }
        self.settle_arm_values(expression);
    }

    /// Keeps, in a build with debug assertions, the type of what `expression`, which is not judged
    /// yet, offers.
    /// REQ-TYPE-0084
    pub(in crate::semantic) fn note_offer(&self, expression: &Expr, offered: Handed) {
        if let (true, Some(NodeYield::Value(held))) = (cfg!(debug_assertions), offered) {
            self.recording.offers.borrow_mut().insert(expression.id(), held.ty);
        }
    }

    /// Keeps, in a build with debug assertions, what the call `call`, which is not judged yet, names.
    /// REQ-CG-0095
    pub(in crate::semantic) fn note_offered_callee(&self, call: NodeId, callee: Option<Callee>) {
        if let (true, Some(callee)) = (cfg!(debug_assertions), callee) {
            self.recording.offered_callees.borrow_mut().insert(call, callee);
        }
    }

    /// The judgement of the call `call` found the callee that the call named before.
    /// REQ-CG-0095
    pub(in crate::semantic) fn assert_callee_agrees(&self, call: NodeId, callee: &Callee) {
        let offered = self.recording.offered_callees.borrow_mut().remove(&call);
        let agrees = offered.as_ref().is_none_or(|offered| offered.has_declaration_of(callee));
        assert!(agrees, "the call {call:?} offered {offered:?} and names {callee:?}");
    }

    /// The answer of `find` to what `node` offers. One question asks a node once, however many
    /// participants of the calls around it ask for it: nothing is judged while it is answered.
    /// REQ-TYPE-0084
    pub(in crate::semantic) fn offer_once(
        &self,
        node: NodeId,
        find: impl FnOnce() -> Handed,
    ) -> Handed {
        let asked = &self.recording.asked;
        let outermost = asked.borrow().is_none();
        if outermost {
            *asked.borrow_mut() = Some(BTreeMap::new());
        }
        let known = asked.borrow().as_ref().and_then(|asked| asked.get(&node).copied());
        let offered = known.unwrap_or_else(find);
        match &mut *asked.borrow_mut() {
            Some(asked) if !outermost => {
                asked.insert(node, offered);
            }
            asked => *asked = None,
        }
        offered
    }

    /// The record of `expression`, which was judged, agrees with what it offered before. A
    /// conditional that offered a literal hands over the type of its place (REQ-CG-0055).
    /// REQ-TYPE-0084
    fn assert_offer_agrees(&self, expression: &Expr, handed: NodeYield) {
        let offered = self.recording.offers.borrow_mut().remove(&expression.id());
        let (Some(offered), NodeYield::Value(held)) = (offered, handed) else { return };
        assert!(
            offered == held.ty || self.takes_the_type_of_its_place(expression, held),
            "{expression:?} offered {offered:?} and hands over {held:?}"
        );
    }

    /// REQ-CG-0051: what `expression` hands to the place it stands in, or, where control leaves
    /// it, the type that its form names. A conditional whose arms all leave names the type that
    /// the place expects (REQ-TYPE-0063).
    fn handed_over(&self, expression: &Expr) -> Option<NodeYield> {
        if !expression.always_leaves() {
            return self.handed_by_form(expression);
        }
        let expected = self.expected_expression_type.as_ref();
        let named = match expected.filter(|_| expression.arms_always_leave()) {
            Some(expected) => handed_value(expected),
            None => self.handed_by_form(expression),
        };
        Some(NodeYield::Leaves { named: named.and_then(NodeYield::named_type) })
    }

    /// REQ-CG-0051: what the `if` or `case` `conditional` hands over. No
    /// place receives the value of a conditional that a statement drops, and
    /// one whose arms that stay give no value hands over nothing. `None` for
    /// an `if` that is the value of the arm it ends and has no type of its
    /// own (REQ-OWN-0111): it hands over the value of the conditional that
    /// receives it, which makes its record (`settle_arm_values`).
    pub(super) fn conditional_yield(&self, conditional: &Expr) -> Option<NodeYield> {
        if !self.conditional_is_received(conditional) {
            return Some(NodeYield::Nothing);
        }
        let joined = self.joined_arms(conditional);
        let waits = joined.is_none() && self.nodes.valued_if_tails.contains(&conditional.id());
        (!waits).then(|| joined.unwrap_or(NodeYield::Nothing))
    }

    /// Whether a place receives the value of `conditional`, as the analysis
    /// judged it: it is an operand, or the value of the arm it ends
    /// (REQ-TYPE-0019, REQ-OWN-0111); an `if` is also received by a place
    /// with a declared type.
    pub(super) fn conditional_is_received(&self, conditional: &Expr) -> bool {
        let typed_place =
            matches!(conditional, Expr::If { .. }) && self.expected_expression_type.is_some();
        !self.discarded_expression
            || typed_place
            || self.nodes.value_tails.contains(&conditional.id())
            || self.nodes.valued_if_tails.contains(&conditional.id())
    }

    /// REQ-CG-0050, REQ-CG-0052: records the place `place` and every place it
    /// is a part of that has no record yet. A place is the node that is read
    /// when the place is read, so it has the record of that read: a value
    /// taken out of a slot is held the way the slot holds it.
    pub(in crate::semantic) fn record_place(&self, place: &Place) {
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.record_place(object),
            Place::Index { target, index, .. } => {
                self.record_place(target);
                self.settle_literal(index, None);
            }
        }
        if self.recorded(place.id()).is_some() {
            return;
        }
        let handed = match place {
            Place::Binding { name, span, .. } => self.named_yield(name, *span),
            Place::Field { object, field, span, .. } => {
                self.recorded(object.id()).and_then(|object| self.field_yield(object, field, *span))
            }
            Place::Index { target, span, .. } => {
                self.recorded(target.id()).and_then(|target| self.element_yield(target, *span))
            }
        };
        handed.into_iter().for_each(|handed| self.record(place.id(), handed));
    }

    /// REQ-CG-0050: records the parts of the read `path` that the analysis
    /// judged as one path and did not visit one by one: the object of a
    /// field read that starts at a binding or at an element.
    pub(in crate::semantic) fn record_read_path(&self, path: &Expr) {
        if self.recorded(path.id()).is_some() || path.is_plain_numeric_literal() {
            return;
        }
        match path {
            Expr::FieldAccess { object, .. } => self.record_read_path(object),
            Expr::Index { target, index, .. } => {
                self.record_read_path(target);
                self.record_read_path(index);
            }
            _ => {}
        }
        self.settle(path);
    }

    /// REQ-CG-0050, REQ-CG-0052: records the nodes that `statement`, which
    /// the analysis has just accepted, introduces or writes: the owner it
    /// declares and the place it assigns. REQ-CG-0051: an explicit discard
    /// (`drop(call);`, REQ-TYPE-0020) has no result and hands over nothing.
    pub(in crate::semantic) fn record_statement(&self, statement: &Stmt) {
        match statement {
            Stmt::Expression { expression, .. }
                if crate::ast::explicit_discard_operand(expression).is_some() =>
            {
                self.record(expression.id(), NodeYield::Nothing);
            }
            Stmt::OwnerDecl { name, initializer, .. } => {
                self.record_declared_owner(statement.id(), name, initializer);
            }
            Stmt::Assignment { target, .. } | Stmt::CompoundAssignment { target, .. } => {
                self.record_place(target);
            }
            _ => {}
        }
    }

    /// REQ-CG-0052: records the statement `statement`, which declared the
    /// owner `name` with the value of `initializer`: the type of the
    /// participant, held by its role. The record is no use of the owner.
    fn record_declared_owner(&self, statement: NodeId, name: &str, initializer: &Expr) {
        let index = self.declared_binding(name).expect("the statement declared the owner");
        let role = &self.model.bindings[index].role;
        let held = self.binding_type_names.get(&index);
        self.record_participant(statement, role, held, initializer.always_leaves());
    }

    /// REQ-CG-0052: records the node `node` that introduces a participant of
    /// the type `type_name` in the role `role`: the participant owns its
    /// value, or observes it when its role is `abs` or when the value was
    /// taken out of a slot that observes. A scalar is a value and is owned in
    /// every role (ADR-0126). `leaves` is whether control leaves before the
    /// participant is given a value (REQ-CG-0051): its node then names the type that it has.
    pub(in crate::semantic) fn record_participant(
        &self,
        node: NodeId,
        role: &Role,
        type_name: Option<&TypeName>,
        leaves: bool,
    ) {
        let held = type_name.and_then(|type_name| participant_type(role, type_name));
        if leaves {
            let named = type_name.filter(|type_name| !type_name.holds_nothing()).and(held);
            self.record(node, NodeYield::Leaves { named });
        } else if let Some(held) = held {
            self.record(node, NodeYield::Value(held));
        }
    }
}

/// REQ-CG-0052: how a participant of the type `type_name` holds its value in the role `role`.
fn participant_type(role: &Role, type_name: &TypeName) -> Option<HeldType> {
    let held = HeldType::of(type_name).ok()?;
    let holding = match role {
        _ if type_name.names_scalar() => Holding::Owned,
        Role::Abs => Holding::Observed,
        _ => held.holding,
    };
    Some(HeldType { ty: held.ty, holding })
}

/// REQ-CG-0050, REQ-CG-0051: a value of `type_name`, held the way the type
/// says; nothing when the type is `Void`; `None` when the type has no
/// identity (REQ-CG-0049).
pub(in crate::semantic) fn handed_value(type_name: &TypeName) -> Option<NodeYield> {
    if !crate::ast::returns_value(Some(type_name)) {
        return Some(NodeYield::Nothing);
    }
    HeldType::of(type_name).ok().map(NodeYield::Value)
}
