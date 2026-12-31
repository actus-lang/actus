//! What the first judgement of a body found that its calls, its constructors and its patterns
//! name, for every judgement of the body after it.
//!
//! A body is judged again with more in view: the unit of a module beside the types of every unit,
//! a unit when it is lowered, and an instance of a generic verb with the types that it is given.
//! What the body says does not change with that.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ast::{
    DeclarationId, GenericParam, HeldType, NodeId, Owner, OwnerBody, PerformDecl, Program, RoleId,
    VerbDecl,
};
use crate::lexer::SourceSpan;
use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::{Analysis, Analyzer};

use super::callable::CallableId;
use super::faults::BodyResolutions;
use super::model::{Callee, LanguageAction, Resolution, ResolvedCall, ResolvedVariant};

/// What the calls and the variants of one body name, by the node.
#[derive(Debug, Default)]
pub(crate) struct JudgedBody {
    /// The type parameters of a generic verb; none for another body.
    parameters: Vec<GenericParam>,
    named: BTreeMap<NodeId, Resolution>,
}

/// What the calls and the variants of the bodies of one unit name, by the identity that each body
/// has as it is written: that of a generic verb has no type arguments. The place of a body in its
/// program does not name it here, because the program that holds the instances has other places.
/// REQ-CG-0096
#[derive(Clone, Debug, Default)]
pub(crate) struct JudgedBodies {
    bodies: BTreeMap<CallableId, Arc<JudgedBody>>,
}

impl JudgedBody {
    /// What the calls and the variants name, in the order of the identities of their nodes.
    pub(crate) fn named(&self) -> impl Iterator<Item = (NodeId, &Resolution)> {
        self.named.iter().map(|(node, named)| (*node, named))
    }

    /// What the call `call` names; `None` for a node that is no call.
    /// REQ-CG-0091
    pub(crate) fn callee_of(&self, call: NodeId) -> Option<&Callee> {
        match self.named.get(&call)? {
            Resolution::Call(call) => Some(&call.callee),
            Resolution::Variant(_) => None,
        }
    }

    /// Whether the call `call` names a verb.
    pub(crate) fn calls_verb(&self, call: NodeId) -> bool {
        self.named.get(&call).is_some_and(Resolution::names_verb)
    }

    /// Whether the body is that of a generic verb, which only its instances build.
    pub(crate) fn is_generic(&self) -> bool {
        !self.parameters.is_empty()
    }

    /// What the instance of the body that is given the types `given` puts in the place of its type
    /// parameters; `None` for another number of types.
    /// REQ-CG-0035
    pub(crate) fn given(&self, given: &[HeldType]) -> Option<TypeSubstitution> {
        let place = SourceSpan::new(0, 0);
        let given = given.iter().map(|held| held.type_name(place)).collect::<Vec<_>>();
        TypeSubstitution::for_type("", &self.parameters, &given, place).ok()
    }
}

impl JudgedBodies {
    /// What the body of `verb` names; `None` for a verb that was not judged.
    pub(crate) fn of_verb(&self, verb: &VerbDecl) -> Option<&JudgedBody> {
        self.bodies.get(&CallableId::of_verb(verb.identity, None)?).map(Arc::as_ref)
    }

    /// What the body of the generic verb that is declared as `verb` names.
    pub(crate) fn of_declared(&self, verb: DeclarationId) -> Option<&JudgedBody> {
        let written = CallableId::Verb { verb, type_arguments: Vec::new() };
        self.bodies.get(&written).map(Arc::as_ref)
    }

    /// What the body of `method`, which `perform` performs, names.
    pub(crate) fn of_method(&self, perform: &PerformDecl, method: &str) -> Option<&JudgedBody> {
        let id = CallableId::of_method(perform, method)?;
        self.bodies.get(&id).map(Arc::as_ref)
    }

    /// Every body.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &JudgedBody> {
        self.bodies.values().map(Arc::as_ref)
    }
}

impl CallableId {
    /// The identity of the body as it is written: that of the generic verb for an instance of it.
    fn as_written(&self) -> Self {
        match self {
            Self::Verb { verb, .. } => Self::Verb { verb: *verb, type_arguments: Vec::new() },
            Self::Performed { .. } => self.clone(),
        }
    }
}

impl Analysis {
    /// What the calls and the variants of each body name, for the judgements of the same bodies
    /// after this one. `written` is the program that was given to the analysis: a node that the
    /// analysis made is not handed over, because the next judgement makes nodes of its own.
    /// REQ-CG-0096
    pub(crate) fn judged_bodies(&self, written: &Program) -> JudgedBodies {
        let judged = written.owners().filter_map(|owner| {
            let id = self.bodies.get(&owner.id)?;
            let named = named_nodes(&owner, self.resolutions.body(owner.id)?);
            let parameters = match owner.body {
                OwnerBody::Verb(verb) => verb.generic_parameters.clone(),
                _ => Vec::new(),
            };
            Some((id.as_written(), Arc::new(JudgedBody { parameters, named })))
        });
        JudgedBodies { bodies: judged.collect() }
    }
}

/// The records of `resolutions` of the nodes that `owner` has.
fn named_nodes(owner: &Owner<'_>, resolutions: &BodyResolutions) -> BTreeMap<NodeId, Resolution> {
    let nodes = owner.node_ids.given();
    nodes.filter_map(|node| Some((node, resolutions.of_node(node)?.clone()))).collect()
}

impl Analyzer {
    /// Takes, for the body that is judged now, what its first judgement found.
    /// REQ-CG-0096
    pub(in crate::semantic) fn open_judged_body(&mut self) {
        let written = self.current_callable.as_ref().map(CallableId::as_written);
        self.judged_before =
            written.and_then(|written| self.judged_bodies.bodies.get(&written).cloned());
    }

    /// What the first judgement of the body that is judged now found that `node` names; `None` in
    /// the first judgement, and for a node that this judgement made.
    /// REQ-CG-0096
    pub(in crate::semantic) fn named_before(&self, node: NodeId) -> Option<&Resolution> {
        self.judged_before.as_ref()?.named.get(&node)
    }

    /// REQ-CG-0096: stops a build with debug assertions where the body that was judged now names
    /// another thing than its first judgement found. `resolutions` are the records of now.
    pub(in crate::semantic) fn assert_names_what_was_judged(&self, resolutions: &BodyResolutions) {
        let Some(before) = self.judged_before.as_ref().filter(|_| cfg!(debug_assertions)) else {
            return;
        };
        let given = match &self.current_callable {
            Some(CallableId::Verb { type_arguments, .. }) => type_arguments.as_slice(),
            _ => &[],
        };
        // A generic verb that is judged again as it is written keeps its type parameters.
        let given = match given.is_empty() {
            true => TypeSubstitution::for_type("", &[], &[], SourceSpan::new(0, 0)).ok(),
            false => before.given(given),
        };
        let given = given.expect("an instance gives each type parameter of its verb a type");
        for (node, first) in before.named() {
            let now = resolutions.of_node(node);
            assert!(
                now.is_some_and(|now| now.is_what(first, &given)),
                "the first judgement of {:?} found that {node:?} names {first:?}, and this one {now:?}",
                self.current_callable
            );
        }
    }
}

impl Resolution {
    /// The role whose method a call names; `None` for a call of a verb or of an action.
    pub(in crate::semantic) fn role(&self) -> Option<RoleId> {
        match self {
            Self::Call(ResolvedCall { callee, .. }) => match callee {
                Callee::Callable(CallableId::Performed { method, .. })
                | Callee::Bound { method, .. }
                | Callee::Dynamic { method } => Some(method.role),
                Callee::Callable(CallableId::Verb { .. }) | Callee::Language(_) => None,
            },
            Self::Variant(_) => None,
        }
    }

    /// Whether a call names a verb.
    pub(in crate::semantic) fn names_verb(&self) -> bool {
        let callee = match self {
            Self::Call(call) => &call.callee,
            Self::Variant(_) => return false,
        };
        matches!(callee, Callee::Callable(CallableId::Verb { .. }))
    }

    /// Whether this record says what `first`, the record of the same node in the first judgement,
    /// says, with the types that `given` gives the type parameters.
    /// REQ-CG-0096
    fn is_what(&self, first: &Self, given: &TypeSubstitution) -> bool {
        match (self, first) {
            (Self::Call(now), Self::Call(first)) => {
                let ResolvedCall { callee, parameters } = first;
                now.parameters == *parameters && now.callee.is_what(callee, given)
            }
            (Self::Variant(now), Self::Variant(first)) => {
                let enum_type = given.apply_type(first.enum_type);
                let given = enum_type.map(|enum_type| {
                    let (variant, slots) = (first.variant, first.slots.clone());
                    ResolvedVariant { enum_type, variant, slots }
                });
                given.as_ref() == Some(now)
            }
            _ => false,
        }
    }
}

impl Callee {
    /// Whether this callee is `first` with the types that `given` gives the type parameters. The
    /// method of a bound is the one that the given type performs.
    fn is_what(&self, first: &Self, given: &TypeSubstitution) -> bool {
        let action = |action: LanguageAction| match action {
            LanguageAction::SizeOf(held) => given.apply_held(held).map(LanguageAction::SizeOf),
            LanguageAction::AlignOf(held) => given.apply_held(held).map(LanguageAction::AlignOf),
            LanguageAction::Box(held) => given.apply_held(held).map(LanguageAction::Box),
            other => Some(other),
        };
        match (self, first) {
            (
                Self::Callable(CallableId::Performed { method, .. }),
                Self::Bound { method: bound, .. },
            ) => method == bound,
            (Self::Callable(now), Self::Callable(first)) => first.with(given).as_ref() == Some(now),
            (Self::Language(now), Self::Language(first)) => action(*first) == Some(*now),
            _ => self == first,
        }
    }
}

impl CallableId {
    /// This callee with the types that `given` gives the type parameters that it names.
    /// REQ-CG-0096
    pub(crate) fn with(&self, given: &TypeSubstitution) -> Option<Self> {
        Some(match self {
            Self::Verb { verb, type_arguments } => {
                let given = type_arguments.iter().map(|held| given.apply_held(*held));
                Self::Verb { verb: *verb, type_arguments: given.collect::<Option<_>>()? }
            }
            Self::Performed { method, target } => {
                let target = given.apply_type(*target)?;
                Self::Performed { method: method.clone(), target }
            }
        })
    }
}
