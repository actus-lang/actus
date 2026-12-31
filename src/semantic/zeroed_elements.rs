//! An array constructor zeroes its elements. A zeroed view would observe
//! nothing (REQ-VIEW-0108), and a zeroed box would be an owner without a block
//! (REQ-STD-0021).
//!
//! An element whose type holds one is rejected where the array is made. In a
//! generic verb the element may be a type parameter, and only a call says what
//! it is, so the analysis records which parameters each generic verb zeroes and
//! what each call gives for them. The two are joined over the calls of a
//! program and, in a plan, over the calls of every module (ADR-0147).

use std::collections::BTreeSet;

use crate::ast::{
    DeclarationId, DeclarationIdentity, EnumPayload, GenericParam, GenericParamKind, LanguageEnum,
    Role, StructFieldRole, TypeName,
};
use crate::lexer::SourceSpan;

use super::TypeSubstitution;
use super::analyzer::Analyzer;
use super::calls::VerbSignature;
use super::errors::{SemanticError, SemanticErrorKind, ZeroedElementsError, ZeroedPart};
use super::model::SemanticModel;
use crate::semantic::types::canonical_type_name;

/// What a program zeroes inside its generic verbs. A verb is named by its
/// identity, or by its name when it has none.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ZeroedParameters {
    /// The type parameters whose values an array constructor in the body of a
    /// generic verb zeroes, as `(verb, parameter)`.
    zeroed: BTreeSet<(String, String)>,
    /// What each call of a generic verb gives for each of its type parameters.
    arguments: Vec<TypeArgument>,
}

/// The type that a call gives for a type parameter, and what a zeroed value of it holds.
#[derive(Clone, Debug, Eq, PartialEq)]
struct TypeArgument {
    given: GivenType,
    value: ZeroedValue,
}

/// The type that the call at `span` gives for the parameter `parameter` of `callee`. The arguments
/// of the call are not judged yet when the call is, so the type may be one that is rejected: what
/// a zeroed value of it holds is asked once the program was accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::semantic) struct GivenType {
    /// The generic verb whose body makes the call.
    caller: Option<String>,
    callee: String,
    /// The verb as the call spells it.
    spelling: String,
    parameter: String,
    ty: TypeName,
    /// The type parameters in scope where the call stands.
    in_scope: BTreeSet<String>,
    span: SourceSpan,
}

/// What a zeroed value of a type holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct ZeroedValue {
    /// The part that a zeroed value cannot have.
    part: Option<ZeroedPart>,
    /// The type parameters of the verb around it whose values it holds.
    parameters: BTreeSet<String>,
}

impl Analyzer {
    /// REQ-VIEW-0108, REQ-STD-0021: rejects, with `E1166`, an array
    /// constructor whose zeroed elements hold a view or a box, and records the
    /// type parameters it zeroes.
    pub(in crate::semantic) fn validate_zeroed_elements(
        &mut self,
        array: &TypeName,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(element) = array.arguments.first() else {
            unreachable!("an array constructor names the type of its elements")
        };
        let value = self.zeroed_value(element, &|name| self.is_generic_parameter(name));
        if let Some(part) = value.part {
            let error =
                ZeroedElementsError { array: None, element: canonical_type_name(element), part };
            return Err(SemanticError { kind: SemanticErrorKind::ZeroedElements(error), span });
        }
        if let Some(owner) = &self.current_generic_owner {
            let verb = verb_key(self.current_generic_owner_verb, owner);
            let zeroed = value.parameters.into_iter().map(|parameter| (verb.clone(), parameter));
            self.model.zeroed_parameters.zeroed.extend(zeroed);
        }
        Ok(())
    }

    /// Keeps what the call at `span` of the generic verb `name`, whose signature is `signature`,
    /// gives for its type parameters: the types `given`, in the order of the parameters.
    /// REQ-VIEW-0108, REQ-STD-0021
    pub(in crate::semantic) fn keep_given_types(
        &mut self,
        name: &str,
        signature: &VerbSignature,
        given: &[TypeName],
        span: SourceSpan,
    ) {
        if given.len() != signature.generic_parameters.len() {
            return;
        }
        let owner = self.current_generic_owner.as_deref();
        let caller = owner.map(|owner| verb_key(self.current_generic_owner_verb, owner));
        let in_scope = self.generic_scopes.iter().flatten().cloned().collect::<BTreeSet<_>>();
        let given = signature.generic_parameters.iter().zip(given);
        let given = given.filter(|(parameter, _)| is_type_parameter(parameter));
        self.given_types.extend(given.map(|(parameter, given)| GivenType {
            caller: caller.clone(),
            callee: verb_key(signature.identity, name),
            spelling: name.to_owned(),
            parameter: parameter.name.clone(),
            ty: given.clone(),
            in_scope: in_scope.clone(),
            span: place_of(given, span),
        }));
    }

    /// Records what a zeroed value of each type that a call gives holds, now that every body was
    /// accepted: only the types of an accepted program have parts to walk.
    /// REQ-VIEW-0108, REQ-STD-0021
    pub(in crate::semantic) fn record_zeroed_arguments(&mut self) {
        let given = std::mem::take(&mut self.given_types).into_iter();
        let arguments = given.map(|given| TypeArgument {
            value: self.zeroed_value(&given.ty, &|name| given.in_scope.contains(name)),
            given,
        });
        self.model.zeroed_parameters.arguments = arguments.collect();
    }

    /// What a zeroed value of `type_name` holds, where `is_parameter` tells the names of the
    /// type parameters in scope. An `Option` is `None` and holds nothing (REQ-TYPE-0033).
    fn zeroed_value(
        &self,
        type_name: &TypeName,
        is_parameter: &dyn Fn(&str) -> bool,
    ) -> ZeroedValue {
        let mut value = ZeroedValue::default();
        let mut entered = BTreeSet::new();
        let mut pending = vec![type_name.clone()];
        while let Some(part) = pending.pop() {
            if !entered.insert(part.clone()) {
                continue;
            }
            if part.reference_role.is_some() {
                value.part = Some(ZeroedPart::View);
            } else if part.boxed_contents().is_some() {
                value.part = Some(ZeroedPart::Box);
            } else if part.is_language_type("Arena") {
                value.part = Some(ZeroedPart::Arena);
            } else if !is_declared(&part) && is_parameter(&part.name) {
                value.parameters.insert(part.name);
            } else {
                pending.extend(self.zeroed_parts(&part));
            }
        }
        value
    }

    /// The types of the values that a zeroed value of `type_name` holds in place: its elements,
    /// its fields, or the payload of the first variant. A struct with a field that is a view
    /// holds one of it.
    fn zeroed_parts(&self, type_name: &TypeName) -> Vec<TypeName> {
        let name = type_name.name.as_str();
        let language_enum = type_name.language_enum();
        if language_enum == Some(LanguageEnum::Option) {
            return Vec::new();
        }
        if language_enum == Some(LanguageEnum::Result) || type_name.is_language_type("Array") {
            return type_name.arguments.first().cloned().into_iter().collect();
        }
        let (parameters, held): (&[GenericParam], Vec<&TypeName>) =
            if let Some(definition) = self.struct_types.get(name) {
                if definition
                    .fields
                    .iter()
                    .any(|field| matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins))
                {
                    return vec![TypeName { reference_role: Some(Role::Abs), ..type_name.clone() }];
                }
                let fields = definition.fields.iter().map(|field| &field.ty);
                (&definition.generic_parameters, fields.collect())
            } else if let Some(definition) = self.enum_types.get(name) {
                let held = match definition.variants.first().map(|variant| &variant.payload) {
                    Some(EnumPayload::Tuple(types)) => types.iter().collect(),
                    Some(EnumPayload::Struct(fields)) => fields.iter().map(|f| &f.ty).collect(),
                    Some(EnumPayload::Unit) | None => Vec::new(),
                };
                (&definition.generic_parameters, held)
            } else {
                return Vec::new();
            };
        let arguments = &type_name.arguments;
        let substitution = TypeSubstitution::for_type(name, parameters, arguments, type_name.span)
            .expect("the arguments of a type that was accepted fit its parameters");
        held.into_iter().map(|held| substitution.apply(held)).collect()
    }
}

/// REQ-VIEW-0108, REQ-STD-0021: rejects, with `E1166`, a call that gives a generic verb a type
/// whose zeroed value holds a view or a box for a parameter that the verb zeroes, itself or
/// through the generic verbs it calls. `models` are the programs of one plan, or one program.
pub(crate) fn reject_zeroed_instances<'a>(
    models: impl Iterator<Item = &'a SemanticModel>,
) -> Result<(), SemanticError> {
    let facts = models.map(|model| &model.zeroed_parameters).collect::<Vec<_>>();
    let mut zeroed =
        facts.iter().flat_map(|facts| facts.zeroed.iter().cloned()).collect::<BTreeSet<_>>();
    let arguments = || facts.iter().flat_map(|facts| &facts.arguments);
    let is_zeroed = |zeroed: &BTreeSet<(String, String)>, argument: &TypeArgument| {
        zeroed.contains(&(argument.given.callee.clone(), argument.given.parameter.clone()))
    };
    loop {
        let known = zeroed.len();
        for argument in arguments() {
            if let Some(caller) =
                argument.given.caller.as_ref().filter(|_| is_zeroed(&zeroed, argument))
            {
                let parameters = argument.value.parameters.iter();
                zeroed.extend(parameters.map(|parameter| (caller.clone(), parameter.clone())));
            }
        }
        if zeroed.len() == known {
            break;
        }
    }
    let rejected = facts.iter().find_map(|facts| {
        facts
            .arguments
            .iter()
            .filter(|argument| argument.value.part.is_some() && is_zeroed(&zeroed, argument))
            .min_by_key(|argument| (argument.given.span.start, argument.given.span.end))
    });
    let Some((argument, part)) =
        rejected.and_then(|argument| argument.value.part.map(|part| (&argument.given, part)))
    else {
        return Ok(());
    };
    let error = ZeroedElementsError {
        array: Some((argument.spelling.clone(), argument.parameter.clone())),
        element: canonical_type_name(&argument.ty),
        part,
    };
    Err(SemanticError { kind: SemanticErrorKind::ZeroedElements(error), span: argument.span })
}

fn is_type_parameter(parameter: &GenericParam) -> bool {
    matches!(parameter.kind, GenericParamKind::Type)
}

/// Whether `type_name` names a declaration, which a type parameter of the same name never is.
fn is_declared(type_name: &TypeName) -> bool {
    type_name.resolved_identity().and_then(DeclarationIdentity::declared_package).is_some()
}

fn verb_key(identity: Option<DeclarationId>, name: &str) -> String {
    identity.map_or_else(|| name.to_owned(), DeclarationId::key)
}

/// Where the call at `call` gives `argument`: the type it writes, or the call when it writes none.
fn place_of(argument: &TypeName, call: SourceSpan) -> SourceSpan {
    let written = call.start <= argument.span.start && argument.span.end <= call.end;
    if written { argument.span } else { call }
}
