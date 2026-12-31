//! The instances of the generic verbs of a build and the instance that each call reaches
//! (ADR-0068, ADR-0148).
//!
//! The analysis judges a generic verb once, as it is written. A call in its body gives types that
//! name the parameters of the verb, so an instance of the verb makes the call for the types that it
//! is given itself: the same call reaches one instance of its callee for each instance of its caller.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::ast::{
    DeclarationId, GenericParam, HeldType, IntrinsicVerb, NodeId, Program, TopLevelDecl,
    TypeIdentity, TypeName,
};
use crate::lexer::SourceSpan;
use crate::semantic::{
    CallableId, Callee, DeclaredTypes, JudgedBodies, JudgedBody, LanguageAction, Resolution,
    ResolvedCall, TypeSubstitution,
};

use super::verbs::specialized_name;

/// A generic verb with the types that a call gives it.
/// REQ-CG-0089
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Instance {
    pub(super) verb: DeclarationId,
    pub(super) given: Vec<HeldType>,
}

impl Instance {
    /// This instance where `given` is what the type parameters of the caller are given.
    fn with(&self, given: &TypeSubstitution) -> Self {
        let accepted = "a type that the analysis judged names its declaration";
        let types = self.given.iter().map(|held| given.apply_held(*held).expect(accepted));
        Self { verb: self.verb, given: types.collect() }
    }
}

/// The instances of generic verbs that a build has: those that the bodies without type parameters
/// call, and from each of them those that its body calls.
/// REQ-CG-0035, REQ-CG-0096
#[derive(Default)]
pub(crate) struct Instances {
    /// The types that the instances of each verb are given, in the order in which the calls reach
    /// the instances.
    given: BTreeMap<DeclarationId, Vec<Vec<HeldType>>>,
    types: DeclaredTypes,
}

impl Instances {
    /// The instances of `units`: each program of the build with what its bodies name.
    pub(crate) fn of(units: &[(Program, JudgedBodies)]) -> Self {
        let mut instances = Self { types: declared_types(units), ..Self::default() };
        let units = units.iter().map(|(program, bodies)| (GenericVerbs::of(program), bodies));
        let units = units.collect::<Vec<_>>();
        let mut pending = VecDeque::new();
        for (verbs, bodies) in &units {
            let whole = bodies.iter().filter(|body| !body.is_generic());
            pending.extend(instances.in_order(verbs, whole));
        }
        let mut reached = BTreeSet::new();
        while let Some(instance) = pending.pop_front() {
            if !reached.insert(instance.clone()) {
                continue;
            }
            let judged = units
                .iter()
                .find_map(|(verbs, bodies)| Some((verbs, bodies.of_declared(instance.verb)?)));
            // A verb without a body, of the language or of C, calls nothing.
            if let Some((verbs, body)) = judged {
                let given = body.given(&instance.given).expect(ARITY);
                let calls = instances.in_order(verbs, [body].into_iter());
                pending.extend(calls.iter().map(|call| call.with(&given)));
            }
            instances.given.entry(instance.verb).or_default().push(instance.given);
        }
        instances
    }

    /// The generic verbs that `bodies` call, each with the types that its call writes: by the name
    /// of the verb and then by the types, so that a build has one order.
    fn in_order<'a>(
        &self,
        verbs: &GenericVerbs<'_>,
        bodies: impl Iterator<Item = &'a JudgedBody>,
    ) -> Vec<Instance> {
        let called =
            bodies.flat_map(JudgedBody::named).filter_map(|(_, named)| verbs.called(named));
        let ordered = called.map(|call| {
            let name = verbs.name(call.verb);
            (TypeIdentity::from_verb_application(name, &self.spelled(&call.given)), call)
        });
        ordered.collect::<BTreeSet<_>>().into_iter().map(|(_, call)| call).collect()
    }

    /// The types `given` as the build spells them, for the text of a program and for a symbol.
    pub(super) fn spelled(&self, given: &[HeldType]) -> Vec<TypeName> {
        let spelled = given.iter().map(|held| {
            let mut written = held.type_name(SourceSpan::new(0, 0));
            self.types.spell(&mut written);
            written
        });
        spelled.collect()
    }

    /// The types that each instance of the verb `verb` is given.
    pub(super) fn of_verb(&self, verb: Option<DeclarationId>) -> &[Vec<HeldType>] {
        verb.and_then(|verb| self.given.get(&verb)).map_or(&[], Vec::as_slice)
    }

    /// The name of the instance that each call of a generic verb in `body` reaches in the program
    /// that names its verbs as `verbs`. `given` is what the type parameters of the body are given.
    /// REQ-CG-0096
    pub(super) fn reached_by(
        &self,
        body: &JudgedBody,
        given: &[HeldType],
        verbs: &GenericVerbs<'_>,
    ) -> BTreeMap<NodeId, String> {
        let given = body.given(given).expect(ARITY);
        let calls = body.named().filter_map(|(node, named)| Some((node, verbs.called(named)?)));
        let named = calls.map(|(node, call)| {
            let reached = self.spelled(&call.with(&given).given);
            (node, specialized_name(verbs.name(call.verb), &reached))
        });
        named.collect()
    }
}

const ARITY: &str = "an accepted call gives each type parameter of its verb one type";

/// How the build spells the types that `units` declare.
fn declared_types(units: &[(Program, JudgedBodies)]) -> DeclaredTypes {
    let mut types = DeclaredTypes::default();
    for declaration in units.iter().flat_map(|(program, _)| &program.declarations) {
        match declaration {
            TopLevelDecl::Struct(declared) => types.declare(declared.identity, &declared.name),
            TopLevelDecl::Enum(declared) => types.declare(declared.identity, &declared.name),
            TopLevelDecl::Pack(declared) => types.declare(declared.identity, &declared.name),
            TopLevelDecl::Role(declared) => types.declare(declared.identity, &declared.name),
            _ => {}
        }
    }
    types
}

/// The generic verbs that a program declares or imports, with the names that it gives them.
pub(super) struct GenericVerbs<'p> {
    names: BTreeMap<DeclarationId, &'p str>,
    /// The verb that makes a box, when the program has it.
    boxing: Option<DeclarationId>,
}

impl<'p> GenericVerbs<'p> {
    pub(super) fn of(program: &'p Program) -> Self {
        let mut verbs = Self { names: BTreeMap::new(), boxing: None };
        for declaration in &program.declarations {
            let (identity, name, parameters): (_, _, &[GenericParam]) = match declaration {
                TopLevelDecl::Verb(verb) => (verb.identity, &verb.name, &verb.generic_parameters),
                TopLevelDecl::ExternalVerb(verb) => {
                    if verb.intrinsic() == Some(IntrinsicVerb::Box) {
                        verbs.boxing = verb.identity;
                    }
                    (verb.identity, &verb.name, &verb.generic_parameters)
                }
                _ => continue,
            };
            // The program's own verb has its name before a binding that imports it.
            if let Some(identity) = identity.filter(|_| !parameters.is_empty()) {
                let own = matches!(declaration, TopLevelDecl::Verb(_));
                let kept = verbs.names.entry(identity).or_insert(name);
                if own {
                    *kept = name;
                }
            }
        }
        verbs
    }

    /// The name of the generic verb `verb`, which a body of the program calls.
    fn name(&self, verb: DeclarationId) -> &'p str {
        self.names.get(&verb).expect("a program declares or imports each verb that it calls")
    }

    /// The generic verb that `named` is a call of, with the types that the call writes for it;
    /// `None` for any other call and for a variant.
    fn called(&self, named: &Resolution) -> Option<Instance> {
        let Resolution::Call(ResolvedCall { callee, .. }) = named else { return None };
        match callee {
            Callee::Callable(CallableId::Verb { verb, type_arguments })
                if !type_arguments.is_empty() =>
            {
                Some(Instance { verb: *verb, given: type_arguments.clone() })
            }
            Callee::Language(LanguageAction::Box(held)) => {
                let verb = self.boxing.expect("a program that makes a box imports its verb");
                Some(Instance { verb, given: vec![*held] })
            }
            _ => None,
        }
    }
}
