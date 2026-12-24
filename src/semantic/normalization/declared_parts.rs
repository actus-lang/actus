//! What the declarations of a program say about the parts of an expression
//! before it is analysed: what a field or a payload takes, what a parameter
//! is expected at, and what a call gives (`evaluation_steps`).

use std::collections::BTreeMap;

use crate::ast::{
    Argument, EnumPayload, Expr, GenericParam, Param, Program, ReturnAccess, ReturnType, Role,
    StructFieldRole, TopLevelDecl, TypeName, lookup_call_intrinsic, primitive_type,
};
use crate::semantic::TypeSubstitution;
use crate::semantic::enums::payload_slots;

use super::evaluation_steps::PartUse;

/// What a call gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Gives {
    Scalar,
    View,
    /// An owner, or a value whose type the declarations do not settle.
    Owner,
}

/// The parameters of a verb with their types, where they depend on no type
/// parameter, and what it gives. Role methods of one name may give different
/// things.
struct DeclaredVerb {
    parameters: Vec<(String, Option<TypeName>)>,
    gives: Vec<Gives>,
}

/// The payload of a variant: the type parameters of its enum, and its slots in declaration
/// order, each with its name (a field name, or its place), its declared type and what it takes.
struct DeclaredPayload {
    parameters: Vec<GenericParam>,
    slots: Vec<(String, TypeName, PartUse)>,
}

/// The fields of the structs and packs, the payloads of the enums and the
/// verbs of a program, by name.
pub(super) struct DeclaredParts {
    fields: BTreeMap<String, BTreeMap<String, PartUse>>,
    payloads: BTreeMap<(String, String), DeclaredPayload>,
    verbs: BTreeMap<String, DeclaredVerb>,
}

impl DeclaredParts {
    pub(in crate::semantic) fn of(program: &Program) -> Self {
        let mut declared =
            Self { fields: BTreeMap::new(), payloads: BTreeMap::new(), verbs: BTreeMap::new() };
        for declaration in &program.declarations {
            declared.add(declaration);
        }
        declared
    }

    fn add(&mut self, declaration: &TopLevelDecl) {
        match declaration {
            TopLevelDecl::Struct(structure) => {
                let uses = structure.fields.iter().map(|field| {
                    let views = matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins);
                    (field.name.clone(), part_use(&field.ty, views))
                });
                self.fields.insert(structure.name.clone(), uses.collect());
            }
            TopLevelDecl::Pack(pack) => {
                let fields = pack.fields.iter();
                let uses = fields.map(|field| (field.name.clone(), PartUse::Scalar(None)));
                self.fields.insert(pack.name.clone(), uses.collect());
            }
            TopLevelDecl::Enum(definition) => {
                for variant in &definition.variants {
                    let key = (definition.name.clone(), variant.name.clone());
                    let parameters = definition.generic_parameters.clone();
                    let slots = payload_parts(&variant.payload);
                    self.payloads.insert(key, DeclaredPayload { parameters, slots });
                }
            }
            TopLevelDecl::Verb(verb) => {
                self.add_verb(&verb.name, &verb.params, verb.return_type.as_ref());
            }
            TopLevelDecl::ExternalVerb(verb) => {
                self.add_verb(&verb.name, &verb.params, verb.return_type.as_ref());
            }
            TopLevelDecl::Perform(perform) => {
                for method in &perform.methods {
                    self.add_verb(&method.name, &method.params, method.return_type.as_ref());
                }
            }
            TopLevelDecl::Role(role) => {
                for method in &role.methods {
                    self.add_verb(&method.name, &method.params, method.return_type.as_ref());
                }
            }
            _ => {}
        }
    }

    /// Adds a verb or a role method.
    fn add_verb(&mut self, name: &str, parameters: &[Param], returned: Option<&ReturnType>) {
        let gives = returned.map_or(Gives::Scalar, |returned| match returned.access {
            ReturnAccess::Abs => Gives::View,
            ReturnAccess::Owned if is_scalar(&returned.ty) => Gives::Scalar,
            ReturnAccess::Owned => Gives::Owner,
        });
        match self.verbs.get_mut(name) {
            Some(known) => {
                if !known.gives.contains(&gives) {
                    known.gives.push(gives);
                }
                known.parameters.clear();
            }
            None => {
                let parameters = parameters
                    .iter()
                    .map(|parameter| (parameter.name.clone(), settled(&parameter.ty)));
                let verb = DeclaredVerb { parameters: parameters.collect(), gives: vec![gives] };
                self.verbs.insert(name.to_owned(), verb);
            }
        }
    }

    fn verb(&self, callee: &str) -> Option<&DeclaredVerb> {
        let name = callee.split_once('[').map_or(callee, |(verb, _)| verb);
        self.verbs.get(name)
    }

    /// What `value` can give when it is a call; any other value may be an owner.
    fn gives(&self, value: &Expr) -> &[Gives] {
        let Expr::Call { callee, .. } = value.ungrouped() else { return &[Gives::Owner] };
        match self.verb(callee) {
            Some(verb) => &verb.gives,
            None if lookup_call_intrinsic(callee).is_some() => &[Gives::Scalar],
            None => &[Gives::Owner],
        }
    }

    /// Whether `value`, which takes part as `part_use` says, is a view: what observes a
    /// participant or reads a part of it takes no scalar, and what takes a value takes no view.
    pub(in crate::semantic) fn gives_view(&self, value: &Expr, part_use: &PartUse) -> bool {
        match self.gives(value) {
            [only] => *only == Gives::View,
            several => {
                let observed =
                    matches!(part_use, PartUse::Participant | PartUse::Observed | PartUse::Base);
                observed && several.contains(&Gives::View)
            }
        }
    }

    /// Whether evaluating `part` makes a value that nothing holds yet, which
    /// may be an owner.
    pub(super) fn makes_owner(&self, part: &Expr) -> bool {
        match part {
            Expr::Call { .. } => self.gives(part).contains(&Gives::Owner),
            Expr::Constructor { .. } | Expr::StructLit { .. } | Expr::BufferLiteral { .. } => true,
            Expr::FieldAccess { object, .. } | Expr::Index { target: object, .. } => {
                part.place_root().is_none() && self.makes_owner(object.ungrouped())
            }
            _ => false,
        }
    }

    pub(super) fn field_use(&self, type_name: &str, field: &str) -> PartUse {
        let fields = self.fields.get(type_name);
        fields.and_then(|fields| fields.get(field)).cloned().unwrap_or(PartUse::Owned(None))
    }

    /// How the payload slot that each of `arguments` of a constructor fills takes its value.
    /// REQ-TYPE-0057: a slot of the type `Void` takes no argument, so the arguments fill the
    /// other slots.
    pub(super) fn payload_uses(
        &self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
    ) -> Vec<PartUse> {
        let holds_view = enum_type.arguments.iter().any(|part| part.reference_role.is_some());
        let payload = self.payloads.get(&(enum_type.name.clone(), variant.to_owned()));
        let slots = payload.map_or(&[][..], |payload| &payload.slots);
        let parameters = payload.map_or(&[][..], |payload| &payload.parameters);
        let given = TypeSubstitution::for_type(
            &enum_type.name,
            parameters,
            &enum_type.arguments,
            enum_type.span,
        );
        let holds = |slot: &TypeName| match &given {
            Ok(given) => !given.apply(slot).holds_nothing(),
            Err(_) => !slot.holds_nothing(),
        };
        let named = slots.iter().map(|(name, slot, _)| (name.as_str(), holds(slot)));
        let names = payload_slots::argument_names(arguments);
        payload_slots::slots_stood_for(names, &named.collect::<Vec<_>>())
            .into_iter()
            .map(|filled| match filled.map(|place| &slots[place].2) {
                Some(PartUse::Owned(None)) | None if holds_view => PartUse::Participant,
                Some(part) => part.clone(),
                None => PartUse::Owned(None),
            })
            .collect()
    }

    /// How the parameter that each of `arguments` of a call is given to takes it. An argument that
    /// an action observes or borrows names its participant, and one that it takes over may make
    /// it. A scalar is a value and no participant, whatever role its parameter has, unless it is
    /// lent.
    /// REQ-CG-0038, REQ-CG-0039
    pub(super) fn argument_uses(&self, callee: &str, arguments: &[Argument]) -> Vec<PartUse> {
        let Some(verb) = self.verb(callee) else {
            return arguments.iter().map(|argument| argument_use(argument, None)).collect();
        };
        let parameter = |(index, argument): (usize, &Argument)| {
            let label = argument.name.as_ref();
            let named =
                label.and_then(|label| verb.parameters.iter().find(|(name, _)| name == label));
            named.or_else(|| verb.parameters.get(index)).and_then(|(_, ty)| ty.as_ref())
        };
        let takes = |(index, argument)| match parameter((index, argument)) {
            Some(ty) if is_scalar(ty) && argument.role != Some(Role::Ins) => {
                PartUse::Scalar(Some(ty.clone()))
            }
            // Only a scalar is given to a verb without a role word (ADR-0126).
            None if argument.role.is_none() => PartUse::Scalar(None),
            ty => argument_use(argument, ty),
        };
        arguments.iter().enumerate().map(takes).collect()
    }
}

/// How a parameter of the type `ty`, which takes a participant, takes `argument`.
fn argument_use(argument: &Argument, ty: Option<&TypeName>) -> PartUse {
    match argument.role {
        Some(Role::Abs) => PartUse::Observed,
        Some(Role::Ins) => PartUse::Participant,
        Some(Role::Erg | Role::Dat) | None => PartUse::Argument(ty.cloned()),
    }
}

fn payload_parts(payload: &EnumPayload) -> Vec<(String, TypeName, PartUse)> {
    let slots = payload_slots::declared_slots(payload);
    slots.into_iter().map(|(name, ty)| (name, ty.clone(), part_use(ty, false))).collect()
}

/// How a field or a payload of type `ty` takes its value.
fn part_use(ty: &TypeName, views: bool) -> PartUse {
    if views || ty.reference_role.is_some() {
        PartUse::Participant
    } else if is_scalar(ty) {
        PartUse::Scalar(Some(ty.clone()))
    } else {
        PartUse::Owned(settled(ty))
    }
}

/// `ty`, unless it depends on a type parameter.
fn settled(ty: &TypeName) -> Option<TypeName> {
    (!ty.names_type_parameter()).then(|| ty.clone())
}

fn is_scalar(ty: &TypeName) -> bool {
    matches!(ty.name.as_str(), "Int" | "Bool") || primitive_type(&ty.name).is_some()
}
