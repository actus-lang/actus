//! The check of what the calls and the variants of a program name against its nodes, its
//! declarations and the records of what the nodes hand over (ADR-0148, step M1).

use std::collections::BTreeSet;

use crate::ast::{
    Argument, DeclarationIdentity, EnumDef, EnumPayload, Expr, HeldType, Node, NodeId, Owner,
    OwnerBody, Pattern, Program, Role, TopLevelDecl, TypeId, VariantPayload, names_value_type,
};
use crate::semantic::expression_types::{
    BodyTypes, NodeYield, ProgramTypes, handed_value, is_judged,
};
use crate::semantic::node_records::{BodyRecords, ProgramRecords};

use super::model::{Callee, Resolution, ResolvedCall, ResolvedVariant};
use super::signatures::DeclaredCallees;

/// What the calls and the variants of one owner name (REQ-CG-0090, REQ-CG-0092).
pub type BodyResolutions = BodyRecords<Resolution>;

impl BodyResolutions {
    /// What the call `call` names.
    /// REQ-CG-0090
    pub(crate) fn callee_of(&self, call: NodeId) -> Option<&Callee> {
        self.call(call).map(|call| &call.callee)
    }

    /// What the call `call` names, with the parameter that each of its arguments stands for.
    /// REQ-CG-0090
    pub(crate) fn call(&self, call: NodeId) -> Option<&ResolvedCall> {
        match self.of_node(call) {
            Some(Resolution::Call(call)) => Some(call),
            _ => None,
        }
    }

    /// The payload slot that each argument of the constructor `node`, or each sub-pattern of the
    /// pattern `node`, stands for, by its place in the declaration of the variant.
    /// REQ-CG-0092
    pub(crate) fn slots_of(&self, node: NodeId) -> Option<&[usize]> {
        match self.of_node(node) {
            Some(Resolution::Variant(resolved)) => Some(&resolved.slots),
            _ => None,
        }
    }
}

/// What the calls and the variants of one program name (REQ-CG-0090, REQ-CG-0092).
pub type ProgramResolutions = ProgramRecords<Resolution>;

/// A node whose record of what it names breaks REQ-CG-0093 or REQ-CG-0094.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolutionFault {
    /// The name of the owner of the node, as [`Owner`] has it.
    pub owner: String,
    /// `None` when the fault is of all the records kept for the owner.
    pub node: Option<NodeId>,
    pub kind: ResolutionFaultKind,
}

/// How a record of what a node names breaks a rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResolutionFaultKind {
    /// A call, a constructor or a pattern of a variant, of an owner that the analysis judges, has
    /// no record.
    Missing,
    /// A record stands at a node that names nothing, or at one of the other kind: the record of a
    /// variant at a call, or that of a call at a constructor or a pattern.
    Misplaced,
    /// A different second record was offered. The node keeps `recorded`.
    Contradicts { recorded: Resolution, offered: Resolution },
    /// Nothing declares the callee, the enum or the variant.
    Undeclared,
    /// The arguments or the sub-patterns do not stand each for a parameter or a slot of its own.
    Unpaired,
    /// What the callee declares or the enum that is named is not what the node hands over, or what
    /// its form names where control leaves.
    Disagreement { declared: Option<NodeYield>, recorded: Option<NodeYield> },
    /// The argument at the place `argument` is written in the role `written`, and the parameter that
    /// it stands for has another one.
    OtherRole { argument: usize, written: Option<Role> },
    /// An instance of a generic verb names the method of a role that bounds a type parameter.
    BoundInAnInstance,
    /// The records are kept for an owner that the program does not have at this place.
    OtherOwner,
}

/// The enums that a program and the language declare.
struct Declared<'p> {
    enums: Vec<&'p EnumDef>,
    language_enums: Vec<EnumDef>,
}

impl<'p> Declared<'p> {
    fn of(program: &'p Program) -> Self {
        let enums = program.declarations.iter().filter_map(|declaration| match declaration {
            TopLevelDecl::Enum(definition) => Some(definition),
            _ => None,
        });
        Self { enums: enums.collect(), language_enums: crate::ast::builtin_enum_definitions() }
    }

    /// The enum that the type `ty` applies. An enum of the language has no declaration in a program:
    /// its name says it.
    fn enum_of(&self, ty: TypeId) -> Option<&EnumDef> {
        let named = ty.declaration();
        match named.identity() {
            DeclarationIdentity::Builtin { name } => {
                self.language_enums.iter().find(|definition| definition.name == *name)
            }
            _ => self.enums.iter().copied().find(|definition| definition.identity == Some(named)),
        }
    }
}

/// Whether a participant of the type `held` can be a value, which is one in every role.
/// REQ-CG-0094
fn can_be_value(held: HeldType) -> bool {
    held.language_name().is_some_and(names_value_type)
        || held.ty.declaration().identity().is_type_parameter()
}

/// REQ-CG-0093, REQ-CG-0094: the faults of `resolutions` against the nodes of `program`, against
/// what it declares (`callees`) and against `types`, what its nodes hand over. The owners are taken
/// in the order of [`Program::owners`], and the nodes of each in the order they are written.
pub(in crate::semantic) fn resolution_faults(
    program: &Program,
    resolutions: &ProgramResolutions,
    types: &ProgramTypes,
    callees: &DeclaredCallees,
) -> Vec<ResolutionFault> {
    let declared = Declared::of(program);
    let mut faults = Vec::new();
    let mut owners = BTreeSet::new();
    let (no_resolutions, no_types) = (BodyResolutions::default(), BodyTypes::default());
    for owner in program.owners() {
        owners.insert(owner.id);
        let named = |(node, kind)| ResolutionFault { owner: owner.name.to_string(), node, kind };
        let kept = resolutions.body(owner.id);
        if kept.is_some_and(|kept| kept.places() != owner.node_ids.count()) {
            faults.push(named((None, ResolutionFaultKind::OtherOwner)));
            continue;
        }
        let mut check = BodyCheck {
            records: kept.unwrap_or(&no_resolutions),
            types: types.body(owner.id).unwrap_or(&no_types),
            callees,
            declared: &declared,
            is_instance: is_instance(&owner.body),
            naming: BTreeSet::new(),
            found: Vec::new(),
        };
        if is_judged(&owner.body) {
            owner.for_each_node(|node| check.node(node));
        }
        check.placement(&owner);
        faults.extend(check.found.into_iter().map(|(node, kind)| named((Some(node), kind))));
    }
    let ownerless = resolutions.kept_places().filter(|place| !owners.contains(place));
    faults.extend(ownerless.map(|place| ResolutionFault {
        owner: place.to_string(),
        node: None,
        kind: ResolutionFaultKind::OtherOwner,
    }));
    faults
}

fn is_instance(owner: &OwnerBody<'_>) -> bool {
    matches!(owner, OwnerBody::Verb(verb) if verb.instance.is_some())
}

/// The check of what the nodes of one owner name, while the nodes are met.
struct BodyCheck<'a> {
    records: &'a BodyResolutions,
    types: &'a BodyTypes,
    callees: &'a DeclaredCallees,
    declared: &'a Declared<'a>,
    is_instance: bool,
    /// The calls, the constructors and the patterns of a variant that were met.
    naming: BTreeSet<NodeId>,
    found: Vec<(NodeId, ResolutionFaultKind)>,
}

impl BodyCheck<'_> {
    /// REQ-CG-0093: meets one node. A call, a constructor and a pattern of a variant have a record
    /// of what they name.
    fn node(&mut self, node: Node<'_>) {
        let fault = match node {
            Node::Expression(Expr::Call { arguments, id, .. }) => {
                self.naming.insert(*id);
                match self.records.of_node(*id) {
                    None => Some(ResolutionFaultKind::Missing),
                    Some(Resolution::Variant(_)) => Some(ResolutionFaultKind::Misplaced),
                    Some(Resolution::Call(call)) => self.call_fault(*id, call, arguments),
                }
            }
            Node::Expression(Expr::Constructor { arguments, id, .. }) => {
                self.variant(*id, arguments.len(), self.types.recorded(*id))
            }
            Node::Expression(Expr::Case { subject, branches, .. }) => {
                let subject = self.types.recorded(subject.id());
                for branch in branches {
                    if let Pattern::Variant { payload, id, .. } = &branch.pattern
                        && let Some(fault) = self.variant(*id, sub_patterns(payload), subject)
                    {
                        self.found.push((*id, fault));
                    }
                }
                None
            }
            _ => None,
        };
        self.found.extend(fault.map(|fault| (node.id(), fault)));
    }

    /// REQ-CG-0093, REQ-CG-0094: the fault of `call`, what the call `node` with the arguments
    /// `arguments` names.
    fn call_fault(
        &self,
        node: NodeId,
        call: &ResolvedCall,
        arguments: &[Argument],
    ) -> Option<ResolutionFaultKind> {
        if self.is_instance && matches!(call.callee, Callee::Bound { .. }) {
            return Some(ResolutionFaultKind::BoundInAnInstance);
        }
        let signature = self.callees.signature_of(&call.callee);
        let roles = match (&call.callee, &signature) {
            (Callee::Language(action), _) => action.roles().to_vec(),
            (_, Some(signature)) => {
                signature.params.iter().map(|(_, role, _)| Some(role.clone())).collect()
            }
            (_, None) => return Some(ResolutionFaultKind::Undeclared),
        };
        if !are_paired(&call.parameters, arguments.len(), roles.len())
            || roles.len() != arguments.len()
        {
            return Some(ResolutionFaultKind::Unpaired);
        }
        for (place, (argument, parameter)) in arguments.iter().zip(&call.parameters).enumerate() {
            if !self.role_fits(argument, roles[*parameter].as_ref()) {
                let written = argument.role.clone();
                return Some(ResolutionFaultKind::OtherRole { argument: place, written });
            }
        }
        let result = signature.map(|signature| match &signature.return_type_name {
            Some(result) => handed_value(&signature.held_result(result.clone())),
            None => Some(NodeYield::Nothing),
        });
        result.and_then(|declared| self.disagreement(declared, self.types.recorded(node)))
    }

    /// REQ-CG-0094: whether `argument` is written in the role `declared` of its parameter. An
    /// argument without a role is a value or is handed over, never lent: a lent one has its role
    /// also when the analysis inferred it. A scalar is a value, which `abs`, `erg` and `dat` read
    /// alike.
    fn role_fits(&self, argument: &Argument, declared: Option<&Role>) -> bool {
        let lent = declared == Some(&Role::Ins);
        let Some(written) = &argument.role else { return !lent };
        let held = self.types.recorded(argument.expression.id()).and_then(NodeYield::named_type);
        let reads = || !lent && *written != Role::Ins;
        Some(written) == declared
            || reads() && (declared.is_none() || held.is_none_or(can_be_value))
    }

    /// REQ-CG-0093: notes that `node` names a variant and gives its fault: `written` is the number
    /// of its arguments or sub-patterns, and `handed` what the constructor hands over or what the
    /// `case` of the pattern asks.
    fn variant(
        &mut self,
        node: NodeId,
        written: usize,
        handed: Option<NodeYield>,
    ) -> Option<ResolutionFaultKind> {
        self.naming.insert(node);
        let ResolvedVariant { enum_type, variant, slots } = match self.records.of_node(node) {
            None => return Some(ResolutionFaultKind::Missing),
            Some(Resolution::Call(_)) => return Some(ResolutionFaultKind::Misplaced),
            Some(Resolution::Variant(variant)) => variant,
        };
        let definition = self.declared.enum_of(*enum_type);
        let Some(named) = definition.and_then(|definition| definition.variants.get(*variant))
        else {
            return Some(ResolutionFaultKind::Undeclared);
        };
        let declared = match &named.payload {
            EnumPayload::Unit => 0,
            EnumPayload::Tuple(types) => types.len(),
            EnumPayload::Struct(fields) => fields.len(),
        };
        if !are_paired(slots, written, declared) {
            return Some(ResolutionFaultKind::Unpaired);
        }
        let held = handed.and_then(NodeYield::named_type)?;
        let owned = NodeYield::Value(HeldType { ty: *enum_type, holding: held.holding });
        self.disagreement(Some(owned), Some(NodeYield::Value(held)))
    }

    /// The fault of a node that hands over `recorded` where what it names says `declared`. A node
    /// that control leaves hands over nothing and is held to the type that its form names.
    /// REQ-CG-0093
    fn disagreement(
        &self,
        declared: Option<NodeYield>,
        recorded: Option<NodeYield>,
    ) -> Option<ResolutionFaultKind> {
        let agrees = match recorded {
            Some(NodeYield::Leaves { named: None }) => true,
            Some(NodeYield::Leaves { named }) => declared.and_then(NodeYield::named_type) == named,
            recorded => declared == recorded,
        };
        (!agrees).then_some(ResolutionFaultKind::Disagreement { declared, recorded })
    }

    /// REQ-CG-0093: a record that stands at a node of `owner` that names nothing, and the records
    /// that were refused.
    fn placement(&mut self, owner: &Owner<'_>) {
        for node in owner.node_ids.given() {
            if self.records.of_node(node).is_some() && !self.naming.contains(&node) {
                self.found.push((node, ResolutionFaultKind::Misplaced));
            }
        }
        for refused in self.records.contradictions() {
            let (recorded, offered) = (refused.recorded.clone(), refused.offered.clone());
            self.found.push((refused.node, ResolutionFaultKind::Contradicts { recorded, offered }));
        }
    }
}

/// The number of the sub-patterns that `payload` writes.
fn sub_patterns(payload: &VariantPayload) -> usize {
    match payload {
        VariantPayload::Unit => 0,
        VariantPayload::Positional(bindings) => bindings.len(),
        VariantPayload::Named(items) => items.len(),
    }
}

/// Whether `places` has one place for each of `written` arguments, all of them different and among
/// `declared` places.
fn are_paired(places: &[usize], written: usize, declared: usize) -> bool {
    places.len() == written
        && places.iter().all(|place| *place < declared)
        && places.iter().collect::<BTreeSet<_>>().len() == written
}
