//! Where the analysis makes the records of what the nodes hand over
//! (ADR-0148, step M1).
//!
//! REQ-CG-0050: the action that judges a node makes its record when it
//! finishes the node, while the scopes of the node are open and the type that
//! its place expects is known. A record is the answer of the analysis at that
//! moment; nothing works it out again afterwards.

use std::cell::RefCell;

use crate::ast::{
    BinaryOp, Expr, HeldType, Holding, IntrinsicKind, NodeId, Owner, Place, Role, Stmt, TypeName,
    UnaryOp, lookup_call_intrinsic,
};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::SemanticError;

use super::faults::arm_values;
use super::table::{BodyTypes, NodeYield, ProgramTypes};

/// The records that an analysis makes: those of the owner it is judging, and
/// those of the owners it has judged.
#[derive(Default)]
pub(crate) struct Recording {
    /// The records of the owner that is being judged; `None` between owners,
    /// where the analysis judges declarations and no node (REQ-CG-0050). A
    /// check that only reads the analysis makes records too, so the table is
    /// reached through a shared reference.
    open: RefCell<Option<BodyTypes>>,
    /// The records of the owners that were judged (REQ-CG-0053).
    kept: ProgramTypes,
}

impl Recording {
    /// REQ-CG-0053: the records of every owner that was judged.
    pub(crate) fn into_kept(self) -> ProgramTypes {
        self.kept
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
        *self.recording.open.get_mut() = Some(BodyTypes::default());
        let judged = judge(self);
        let body = self.recording.open.get_mut().take().unwrap_or_default();
        judged?;
        self.keep_parameter_values(owner, &body);
        self.recording.kept.keep(owner, body);
        Ok(())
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

    /// REQ-CG-0050, REQ-CG-0051: records that `node` hands over a value of
    /// `type_name`, held the way the type says, or nothing when the type is
    /// `Void`. REQ-CG-0049: a type that names no declaration has no identity
    /// and makes no record, so the node is reported as one without a record.
    pub(in crate::semantic) fn record_value(&self, node: NodeId, type_name: &TypeName) {
        if let Some(handed) = handed_value(type_name) {
            self.record(node, handed);
        }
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
            self.record(expression.id(), handed);
        }
        self.settle_arm_values(expression);
    }

    /// REQ-CG-0051: what `expression` hands to the place it stands in, or, where control leaves
    /// it, the type that its form names. A conditional whose arms all leave names the type that
    /// the place expects (REQ-TYPE-0063), and an operator that computes a number names the type
    /// of its operand.
    fn handed_over(&self, expression: &Expr) -> Option<NodeYield> {
        if !expression.always_leaves() {
            return self.handed_by_form(expression);
        }
        let expected = self.expected_expression_type.as_ref();
        let named = match expected.filter(|_| expression.arms_always_leave()) {
            Some(expected) => handed_value(expected),
            None => match number_operands(expression).as_slice() {
                [] => self.handed_by_form(expression),
                operands => operands.iter().find_map(|operand| self.recorded(operand.id())),
            },
        };
        Some(NodeYield::Leaves { named: named.and_then(NodeYield::named_type) })
    }

    /// REQ-CG-0050 to REQ-CG-0052: what `expression` hands to the place it
    /// stands in, as the analysis has just judged it; `None` when the
    /// analysis has no type with an identity for it. A view hands over what the
    /// expression inside it does (REQ-CG-0054): `ref (if a { 3 } else { 4 })` in a place of the
    /// type `u8` observes the `u8` that the `if` is.
    fn handed_by_form(&self, expression: &Expr) -> Option<NodeYield> {
        match expression {
            Expr::If { .. } | Expr::Case { .. } => self.conditional_yield(expression),
            Expr::Call { .. } => self.call_yield(expression),
            Expr::Borrow { expression: inner, .. } if self.recorded(inner.id()).is_some() => {
                self.recorded(inner.id())
            }
            Expr::Identifier { name, .. } => {
                let constant = || match self.declared_binding(name) {
                    Some(_) => None,
                    None => self.constant_type(name).cloned(),
                };
                handed_value(&self.resolved_type_name(expression).or_else(constant)?)
            }
            _ => handed_value(&self.judged_type(expression)?),
        }
    }

    /// The type that the analysis has for `expression` at this moment, with
    /// the identity of what it names: the one it resolved, or the builtin
    /// type of a value that has no other, like the number of an intrinsic.
    pub(in crate::semantic) fn judged_type(&self, expression: &Expr) -> Option<TypeName> {
        self.resolved_type_name(expression)
            .or_else(|| self.builtin_type_name(expression, expression.span()))
    }

    /// REQ-CG-0051: what the call `call` hands over: a value of the type the
    /// analysis found for it, or nothing when the verb it took declares no
    /// result or the action of the language it names has none.
    fn call_yield(&self, call: &Expr) -> Option<NodeYield> {
        let Expr::Call { callee, arguments, span, .. } = call else { return None };
        if let Some(found) = self.judged_type(call) {
            return handed_value(&found);
        }
        let no_result = match self.call_signature(*span) {
            Some(signature) => !crate::ast::returns_value(signature.return_type_name.as_ref()),
            None => {
                crate::ast::is_flush_call(callee, arguments)
                    || matches!(
                        lookup_call_intrinsic(callee),
                        Some(
                            IntrinsicKind::Print
                                | IntrinsicKind::Eprint
                                | IntrinsicKind::Println
                                | IntrinsicKind::Eprintln
                                | IntrinsicKind::Drop
                        )
                    )
            }
        };
        no_result.then_some(NodeYield::Nothing)
    }

    /// REQ-CG-0051: what the `if` or `case` `conditional` hands over. No
    /// place receives the value of a conditional that a statement drops, and
    /// one whose arms that stay give no value hands over nothing. `None` for
    /// an `if` that is the value of the arm it ends and has no type of its
    /// own (REQ-OWN-0111): it hands over the value of the conditional that
    /// receives it, which makes its record (`settle_arm_values`).
    fn conditional_yield(&self, conditional: &Expr) -> Option<NodeYield> {
        if !self.conditional_is_received(conditional) {
            return Some(NodeYield::Nothing);
        }
        let span = conditional.span();
        let declared = match conditional {
            Expr::If { .. } => self.if_result_types.get(&self.expression_cache_key(span)).cloned(),
            _ => None,
        };
        let resolved = declared.or_else(|| self.resolved_type_name(conditional));
        if let Some(found) = resolved {
            return handed_value(&found);
        }
        // The arms have their records: a value whose type names no declaration that the
        // conditional could be asked for, like the number of an intrinsic, is what an arm holds.
        let arm =
            arm_values(conditional).into_iter().find_map(|arm| match self.recorded(arm.id()) {
                Some(NodeYield::Value(held)) => Some(held.ty),
                _ => None,
            });
        if let Some(ty) = arm {
            return Some(NodeYield::Value(HeldType { ty, holding: Holding::Owned }));
        }
        match self.builtin_type_name(conditional, span) {
            Some(found) => handed_value(&found),
            None if self.valued_if_tails.contains(&(span.start, span.end)) => None,
            None => Some(NodeYield::Nothing),
        }
    }

    /// Whether a place receives the value of `conditional`, as the analysis
    /// judged it: it is an operand, or the value of the arm it ends
    /// (REQ-TYPE-0019, REQ-OWN-0111); an `if` is also received by a place
    /// with a declared type.
    fn conditional_is_received(&self, conditional: &Expr) -> bool {
        let span = (conditional.span().start, conditional.span().end);
        let typed_place =
            matches!(conditional, Expr::If { .. }) && self.expected_expression_type.is_some();
        !self.discarded_expression
            || typed_place
            || self.value_tail_spans.contains(&span)
            || self.valued_if_tails.contains(&span)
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
        if let Some(found) = self.judged_type(&place.to_expr()) {
            self.record_value(place.id(), &found);
        }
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

/// The operands whose type the number has that `operator` computes, without the literals, which
/// take the type of the operand beside them (REQ-CG-0055). Empty for every other expression.
fn number_operands(operator: &Expr) -> Vec<&Expr> {
    let operands = match operator {
        Expr::Unary { operator, expression, .. } if *operator != UnaryOp::LogicalNot => {
            vec![expression.as_ref()]
        }
        Expr::Binary { left, operator, right, .. }
            if !operator.is_comparison()
                && !matches!(operator, BinaryOp::LogicalAnd | BinaryOp::LogicalOr) =>
        {
            vec![left.as_ref(), right.as_ref()]
        }
        _ => Vec::new(),
    };
    operands.into_iter().filter(|operand| !operand.is_plain_numeric_literal()).collect()
}

/// REQ-CG-0052: how a participant of the type `type_name` holds its value in the role `role`.
fn participant_type(role: &Role, type_name: &TypeName) -> Option<HeldType> {
    let held = HeldType::of(type_name).ok()?;
    let scalar = type_name.arguments.is_empty() && crate::ast::names_scalar_type(&type_name.name);
    let holding = match role {
        _ if scalar => Holding::Owned,
        Role::Abs => Holding::Observed,
        _ => held.holding,
    };
    Some(HeldType { ty: held.ty, holding })
}

/// REQ-CG-0050, REQ-CG-0051: a value of `type_name`, held the way the type
/// says; nothing when the type is `Void`; `None` when the type has no
/// identity (REQ-CG-0049).
pub(super) fn handed_value(type_name: &TypeName) -> Option<NodeYield> {
    if !crate::ast::returns_value(Some(type_name)) {
        return Some(NodeYield::Nothing);
    }
    HeldType::of(type_name).ok().map(NodeYield::Value)
}
