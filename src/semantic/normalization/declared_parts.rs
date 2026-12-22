//! What the declarations of a program say about the parts of an expression
//! before it is analysed: what a field or a payload takes, what a parameter
//! is expected at, and what a call gives (`evaluation_steps`).

use std::collections::BTreeMap;

use crate::ast::{
    Argument, EnumPayload, Expr, Param, Program, ReturnAccess, ReturnType, Role, StructFieldRole,
    TopLevelDecl, TypeName, lookup_call_intrinsic, primitive_type,
};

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

/// The fields of the structs and packs, the payloads of the enums and the
/// verbs of a program, by name.
pub(super) struct DeclaredParts {
    fields: BTreeMap<String, BTreeMap<String, PartUse>>,
    payloads: BTreeMap<(String, String), Vec<(String, PartUse)>>,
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
                    self.payloads.insert(key, payload_parts(&variant.payload));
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

    pub(super) fn payload_uses(
        &self,
        enum_type: &TypeName,
        variant: &str,
        arguments: &[Argument],
    ) -> Vec<PartUse> {
        let holds_view = enum_type.arguments.iter().any(|part| part.reference_role.is_some());
        let payload = self.payloads.get(&(enum_type.name.clone(), variant.to_owned()));
        arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                let part = payload.and_then(|parts| {
                    parts.iter().find(|(name, _)| argument.fills_payload(index, name))
                });
                match part {
                    Some((_, PartUse::Owned(None))) | None if holds_view => PartUse::Participant,
                    Some((_, part)) => part.clone(),
                    None => PartUse::Owned(None),
                }
            })
            .collect()
    }

    /// An argument that an action observes or borrows names its participant;
    /// one that it takes over may make it.
    pub(super) fn argument_uses(&self, callee: &str, arguments: &[Argument]) -> Vec<PartUse> {
        let parameters = self.verb(callee).map_or(&[][..], |verb| &verb.parameters);
        arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| match argument.role {
                Some(Role::Abs) => PartUse::Observed,
                Some(Role::Ins) => PartUse::Participant,
                Some(Role::Erg | Role::Dat) | None => {
                    let label = argument.name.as_ref();
                    let parameter = label
                        .and_then(|label| parameters.iter().find(|(name, _)| name == label))
                        .or_else(|| parameters.get(index));
                    PartUse::Argument(parameter.and_then(|(_, ty)| ty.clone()))
                }
            })
            .collect()
    }
}

fn payload_parts(payload: &EnumPayload) -> Vec<(String, PartUse)> {
    match payload {
        EnumPayload::Unit => Vec::new(),
        EnumPayload::Tuple(types) => types
            .iter()
            .enumerate()
            .map(|(index, ty)| (index.to_string(), part_use(ty, false)))
            .collect(),
        EnumPayload::Struct(fields) => {
            fields.iter().map(|field| (field.name.clone(), part_use(&field.ty, false))).collect()
        }
    }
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
