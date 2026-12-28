//! The units of a program read together: the bodies, the calls between them
//! and the types they know, found by identity in whichever unit has them.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DeclarationId, GenericParam, HeldType, Holding, TypeId, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::TypeSubstitution;
use crate::semantic::errors::SemanticError;
use crate::semantic::resolutions::{CallableId, Callee, MethodId, performer_of};

use super::unit_facts::{Body, Call, TypeShape, UnitFacts, identity_key};

/// Runs the checks that read the `units` of a program together.
/// REQ-TYPE-0037, REQ-TYPE-0038, REQ-TYPE-0048, REQ-TYPE-0083, REQ-VIEW-0016,
/// REQ-VIEW-0116, REQ-CLEAN-0086, REQ-EFF-0006, REQ-EFF-0013
pub(crate) fn check_program<'a>(
    units: impl IntoIterator<Item = &'a UnitFacts>,
) -> Result<(), SemanticError> {
    let units = units.into_iter().collect::<Vec<_>>();
    let program = ProgramFacts::of(&units);
    program.reject_endless_instances()?;
    program.reject_scalar_views()?;
    program.reject_handed_views()?;
    program.reject_handed_capacities()?;
    program.reject_unsized_elements()?;
    program.reject_oversized_values()?;
    program.reject_reentered_drop_contracts()?;
    program.reject_foreign_views()?;
    program.reject_recursive_paths()?;
    program.reject_releases_beyond_contracts()
}

/// A body of the program, by the unit that defines it and its place there.
#[derive(Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct BodyPlace {
    pub(super) unit: usize,
    pub(super) body: usize,
}

/// The facts of every unit of a program, found by identity.
pub(super) struct ProgramFacts<'a> {
    pub(super) units: &'a [&'a UnitFacts],
    bodies: BTreeMap<&'a CallableId, BodyPlace>,
    /// The drop contract of each type that has one, by identity key.
    pub(super) contracts: BTreeMap<&'a str, BodyPlace>,
    /// The methods that types perform, each with the types that perform it.
    methods: BTreeMap<&'a MethodId, Vec<(TypeId, BodyPlace)>>,
    /// The declared types, by declaration key.
    pub(super) types: BTreeMap<&'a str, &'a TypeShape>,
}

/// A body the search enters, and for a generic verb the instance that the call which entered it
/// makes.
pub(super) struct Frame {
    pub(super) place: BodyPlace,
    instance: Option<Instance>,
}

/// A generic verb, as its caller spells it, with the type arguments of a call and their
/// substitution.
struct Instance {
    verb: String,
    arguments: Vec<TypeName>,
    substitution: TypeSubstitution,
}

impl Frame {
    pub(super) fn plain(place: BodyPlace) -> Self {
        Self { place, instance: None }
    }

    /// The body with its type arguments: a generic verb entered with other
    /// arguments is another body to search.
    pub(super) fn key(&self) -> (BodyPlace, String) {
        let arguments = self.instance.iter().flat_map(|instance| &instance.arguments);
        let arguments = arguments.map(identity_key).collect::<Vec<_>>();
        (self.place, arguments.join(","))
    }

    /// The generic verb that the body is an instance of, as a message names it.
    pub(super) fn verb(&self) -> Option<&str> {
        self.instance.as_ref().map(|instance| instance.verb.as_str())
    }

    pub(super) fn read(&self, type_name: &TypeName) -> TypeName {
        match &self.instance {
            Some(instance) => instance.substitution.apply(type_name),
            None => type_name.clone(),
        }
    }
}

/// A step from one body into another and how a message names it.
pub(super) struct Step {
    pub(super) frame: Frame,
    pub(super) name: String,
    pub(super) span: SourceSpan,
}

/// The bodies that a search has entered, each with its type arguments.
pub(super) type Entered = BTreeSet<(BodyPlace, String)>;

/// A generic verb that makes a type of its type parameters.
#[derive(Clone, Copy)]
pub(super) struct Maker<'a> {
    /// The verb whose call leads to the type, as a message names it.
    pub(super) name: &'a str,
    /// The verb that writes the type, as a message names it: `name` or one that it leads to.
    pub(super) writer: &'a str,
    /// The type as `writer` writes it.
    pub(super) written: &'a TypeName,
}

impl Maker<'_> {
    /// The verb as the maker of the type argument at `place`; `None` for a part of a type that
    /// the call gives the verb.
    pub(super) fn argument(self, place: usize) -> Option<Self> {
        let written = self.written.arguments.get(place)?;
        Some(Self { written, ..self })
    }
}

/// A check of a type of the program, at a place, with the generic verb that makes it, if one does.
pub(super) type TypeCheck<'a> =
    dyn FnMut(&TypeName, SourceSpan, Option<Maker<'_>>) -> Result<(), SemanticError> + 'a;

/// What a search sees in a body.
pub(super) enum Seen<T> {
    /// What it looks for.
    Found(T),
    /// The steps to go on with.
    Next(Vec<Step>),
}

/// Takes `step` and then every step that `look` sees in the body it leads to, until `look` finds
/// what it looks for: what it found, and the steps that lead there. Each body is entered once
/// with the same type arguments. They are finite, because a program whose generic verbs have
/// instances without end was rejected before (REQ-TYPE-0037).
pub(super) fn search<T>(
    step: Step,
    entered: &mut Entered,
    look: &mut dyn FnMut(&Frame) -> Seen<T>,
) -> Option<(Vec<Step>, T)> {
    if !entered.insert(step.frame.key()) {
        return None;
    }
    let next = match look(&step.frame) {
        Seen::Found(found) => return Some((vec![step], found)),
        Seen::Next(next) => next,
    };
    let (mut way, found) = next.into_iter().find_map(|next| search(next, entered, look))?;
    way.insert(0, step);
    Some((way, found))
}

impl<'a> ProgramFacts<'a> {
    pub(super) fn of(units: &'a [&'a UnitFacts]) -> Self {
        let mut program = Self {
            units,
            bodies: BTreeMap::new(),
            contracts: BTreeMap::new(),
            methods: BTreeMap::new(),
            types: BTreeMap::new(),
        };
        for (unit, facts) in units.iter().enumerate() {
            for (body, found) in facts.bodies.iter().enumerate() {
                program.add_body(BodyPlace { unit, body }, found);
            }
            for shape in &facts.types {
                program.types.entry(&shape.declaration).or_insert(shape);
            }
        }
        for contract in units.iter().flat_map(|facts| &facts.contracts) {
            let place = program.bodies[&contract.body];
            program.contracts.insert(&contract.target, place);
        }
        program
    }

    fn add_body(&mut self, place: BodyPlace, body: &'a Body) {
        if let CallableId::Performed { method, target } = &body.id {
            self.methods.entry(method).or_default().push((*target, place));
        }
        self.bodies.insert(&body.id, place);
    }

    /// Runs `check` for every type that a unit declares or writes, at its place, and for every
    /// type that a generic verb makes of its type parameters, at the call that gives them, with
    /// the verb.
    pub(super) fn check_types(&self, check: &mut TypeCheck<'_>) -> Result<(), SemanticError> {
        for unit in self.units {
            for (declared, span) in &unit.declared {
                check(declared, *span, None)?;
            }
            for held in &unit.held {
                check(held, held.span, None)?;
            }
        }
        let mut entered = Entered::new();
        self.plain_bodies().try_for_each(|place| self.check_instances(place, &mut entered, check))
    }

    /// [`ProgramFacts::check_types`] of the generic verbs that the body at `place` calls, directly
    /// or through other generic verbs.
    fn check_instances(
        &self,
        place: BodyPlace,
        entered: &mut Entered,
        check: &mut TypeCheck<'_>,
    ) -> Result<(), SemanticError> {
        for step in self.calls(&Frame::plain(place)) {
            let (name, span) = (step.name.clone(), step.span);
            let mut look = |frame: &Frame| {
                let body = self.body(frame.place);
                let writer = frame.instance.as_ref().map_or(&name, |instance| &instance.verb);
                let mut rejected = body.held.iter().filter_map(|written| {
                    let maker = Maker { name: &name, writer, written };
                    check(&frame.read(written), span, Some(maker)).err()
                });
                match rejected.next() {
                    Some(error) => Seen::Found(error),
                    None if body.parameters.is_empty() => Seen::Next(Vec::new()),
                    None => Seen::Next(self.calls(frame)),
                }
            };
            if let Some((_, error)) = search(step, entered, &mut look) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// The bodies without type parameters, which every other body is reached from.
    pub(super) fn plain_bodies(&self) -> impl Iterator<Item = BodyPlace> {
        self.units.iter().enumerate().flat_map(|(unit, facts)| {
            let plain = |(_, body): &(usize, &Body)| body.parameters.is_empty();
            let bodies = facts.bodies.iter().enumerate().filter(plain);
            bodies.map(move |(body, _)| BodyPlace { unit, body })
        })
    }

    /// The body that `callee` names: its own, or for an instance that no unit has yet the body of
    /// its generic verb.
    /// REQ-CG-0089
    pub(super) fn body_of(&self, callee: &CallableId) -> Option<BodyPlace> {
        let written = match callee {
            CallableId::Verb { verb, .. } => {
                CallableId::Verb { verb: *verb, type_arguments: Vec::new() }
            }
            CallableId::Performed { .. } => callee.clone(),
        };
        self.bodies.get(callee).or_else(|| self.bodies.get(&written)).copied()
    }

    pub(super) fn body(&self, place: BodyPlace) -> &'a Body {
        &self.units[place.unit].bodies[place.body]
    }

    /// Every body of the program, in the order of its units.
    pub(super) fn places(&self) -> impl Iterator<Item = BodyPlace> {
        self.units.iter().enumerate().flat_map(|(unit, facts)| {
            (0..facts.bodies.len()).map(move |body| BodyPlace { unit, body })
        })
    }

    /// The bodies that `frame` calls. A method of a role is every performance
    /// of it the call can take: that of one type, or that of every type.
    pub(super) fn calls(&self, frame: &Frame) -> Vec<Step> {
        let calls = &self.body(frame.place).calls;
        calls.iter().flat_map(|call| self.call_steps(frame, call)).collect()
    }

    pub(super) fn call_steps(&self, frame: &Frame, call: &Call) -> Vec<Step> {
        let places = match &call.callee {
            Callee::Callable(id) => self.body_of(id).into_iter().collect(),
            Callee::Bound { method, parameter } => {
                let bounded = type_parameter(*parameter, call.span);
                self.performances(method, Some(&frame.read(&bounded)))
            }
            Callee::Dynamic { method } => self.performances(method, None),
            Callee::Language(_) => Vec::new(),
        };
        places.into_iter().map(|place| self.call_step(frame, call, place)).collect()
    }

    /// The performances of `method` that a call can take: the one of the type `target`,
    /// or, when only a run of the program tells the type, the one of every type.
    fn performances(&self, method: &MethodId, target: Option<&TypeName>) -> Vec<BodyPlace> {
        let performed = self.methods.get(method).into_iter().flatten();
        let Some(target) = target.filter(|target| !target.names_type_parameter()) else {
            return performed.map(|(_, place)| *place).collect();
        };
        let named = performer_of(target);
        let found = performed.filter(|(performer, _)| Some(*performer) == named);
        let found = found.map(|(_, place)| *place).collect::<Vec<_>>();
        match target.boxed_contents() {
            // The contents of a box perform the role for it (ADR-0147).
            Some(contents) if found.is_empty() => self.performances(method, Some(contents)),
            _ => found,
        }
    }

    fn call_step(&self, frame: &Frame, call: &Call, place: BodyPlace) -> Step {
        let performed = self.body(place).spelling.clone();
        let name = performed.unwrap_or_else(|| format!("`{}`", call.spelling));
        Step { frame: self.entered(frame, call, place), name, span: call.span }
    }

    /// REQ-CLEAN-0052, BUG-0229: the body at `place`, entered by `call` from
    /// `frame`. A generic verb, also one called with its type arguments written
    /// (`consume[Node](...)`), is entered with the type arguments of the call,
    /// read in the substitution of `frame`, so that a `dat` parameter of type
    /// `T` called with `T` as the contract's type ends an owner of that type;
    /// any other body is entered as it is.
    fn entered(&self, frame: &Frame, call: &Call, place: BodyPlace) -> Frame {
        let parameters = &self.body(place).parameters;
        if parameters.is_empty() || call.arguments.is_empty() {
            return Frame::plain(place);
        }
        let arguments = call.arguments.iter().map(|one| frame.read(one)).collect::<Vec<_>>();
        let substitution =
            TypeSubstitution::for_type(&call.spelling, parameters, &arguments, call.span)
                .expect("a call that was accepted gives every type parameter its argument");
        let verb = format!("`{}`", call.spelling);
        Frame { place, instance: Some(Instance { verb, arguments, substitution }) }
    }
}

/// The type parameter that is declared as `parameter`, as a type at `span`.
fn type_parameter(parameter: DeclarationId, span: SourceSpan) -> TypeName {
    HeldType { ty: TypeId::intern(parameter, &[]), holding: Holding::Owned }.type_name(span)
}

/// The type arguments of `type_name` for the `parameters` of its declaration.
pub(super) fn substitution_of(
    type_name: &TypeName,
    parameters: &[GenericParam],
) -> TypeSubstitution {
    TypeSubstitution::for_type(&type_name.name, parameters, &type_name.arguments, type_name.span)
        .expect("a type that was accepted gives every type parameter its argument")
}
