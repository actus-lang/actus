use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    ExternalVerbDecl, GenericParam, HeldType, NodeId, PerformDecl, Program, TopLevelDecl, TypeName,
    VerbDecl, VerbInstance,
};
use crate::lexer::SourceSpan;
use crate::semantic::{JudgedBodies, JudgedBody, TypeSubstitution, WrittenVerb};

use super::instances::{GenericVerbs, Instances};
use super::type_names::canonical_type_name;
use super::verb_body::{specialize_block, specialize_param, specialize_return_type};
use crate::codegen::BackendEmitError;

/// What the instances that a program holds are made from.
struct Specialization<'a> {
    instances: &'a Instances,
    bodies: &'a JudgedBodies,
    written: &'a [WrittenVerb],
    verbs: GenericVerbs<'a>,
}

/// Puts the instances `instances` of the build in the place of the generic verbs of `program`.
/// The resulting declarations have no generic parameters and can therefore enter a backend
/// declaration pipeline that consumes specialized programs.
/// REQ-CG-0096: `bodies` holds what the bodies of `program` name, as its analysis found it, and each
/// instance calls what its verb calls. REQ-CG-0054: `written` holds which nodes of each generic verb
/// hand over a value of a type parameter; each instance keeps it.
pub(crate) fn specialize_program(
    program: &Program,
    instances: &Instances,
    written: &[WrittenVerb],
    bodies: &JudgedBodies,
) -> Result<Program, BackendEmitError> {
    let made = Specialization { instances, bodies, written, verbs: GenericVerbs::of(program) };
    let mut declarations = Vec::with_capacity(program.declarations.len());
    let mut external_instances = BTreeSet::new();
    for declaration in &program.declarations {
        match declaration {
            // An intrinsic has no body, so the unit that declares it has nothing to specialize.
            TopLevelDecl::ExternalVerb(verb)
                if verb.intrinsic().is_some() && !verb.module_import => {}
            TopLevelDecl::Verb(verb) if !verb.generic_parameters.is_empty() => {
                for given in instances.of_verb(verb.identity) {
                    declarations.push(TopLevelDecl::Verb(made.instance_of(verb, given)?));
                }
            }
            TopLevelDecl::ExternalVerb(verb) if !verb.generic_parameters.is_empty() => {
                for given in instances.of_verb(verb.identity) {
                    let given = instances.spelled(given);
                    let specialized = specialize_external_verb(verb, &given)?;
                    external_instances.insert(specialized.name.clone());
                    declarations.push(TopLevelDecl::ExternalVerb(specialized));
                }
            }
            TopLevelDecl::Verb(verb) => {
                let body = bodies.of_verb(verb);
                declarations.push(TopLevelDecl::Verb(made.with_reached_instances(verb, body)?));
            }
            TopLevelDecl::Perform(perform) if !perform.module_import => {
                let methods = perform.methods.iter().map(|method| {
                    made.with_reached_instances(method, bodies.of_method(perform, &method.name))
                });
                let methods = methods.collect::<Result<_, _>>()?;
                declarations
                    .push(TopLevelDecl::Perform(PerformDecl { methods, ..perform.clone() }));
            }
            other => declarations.push(other.clone()),
        }
    }
    let declarations = super::specializations::unique_instances(declarations, &external_instances);
    let specialized = Program { file_metadata: program.file_metadata.clone(), declarations };
    specialized.assert_node_identities("after generic specialization");
    Ok(specialized)
}

impl Specialization<'_> {
    /// The names of the instances that the calls of `body` reach, where its type parameters are
    /// given `given`.
    /// REQ-CG-0096
    fn reached(&self, body: Option<&JudgedBody>, given: &[HeldType]) -> BTreeMap<NodeId, String> {
        body.map(|body| self.instances.reached_by(body, given, &self.verbs)).unwrap_or_default()
    }

    /// The verb or the performed method `verb`, which has no type parameters, with each call of a
    /// generic verb in its body bound to the instance that it reaches. A performed method, such as
    /// a drop contract, calls an instance like any verb does (BUG-0230).
    fn with_reached_instances(
        &self,
        verb: &VerbDecl,
        body: Option<&JudgedBody>,
    ) -> Result<VerbDecl, BackendEmitError> {
        let reached = self.reached(body, &[]);
        let substitution = substitution_of(&verb.name, &[], &[])?.with_instances(reached);
        Ok(VerbDecl { body: specialize_block(&verb.body, &substitution), ..verb.clone() })
    }

    /// The instance of the generic verb `verb` for the types `given`. REQ-CG-0089: it has the
    /// identity of the verb. REQ-CG-0054, REQ-CG-0057: it keeps the nodes at which the verb hands
    /// over a value of a type parameter that the instance gives `Void`.
    fn instance_of(
        &self,
        verb: &VerbDecl,
        given: &[HeldType],
    ) -> Result<VerbDecl, BackendEmitError> {
        let (parameters, arguments) = (&verb.generic_parameters, self.instances.spelled(given));
        let written = self.written.iter().find(|written| written.verb == verb.identity);
        let void_values = written.map(|written| written.void_values(parameters, &arguments));
        let substitution = substitution_of(&verb.name, parameters, &arguments)?
            .with_instances(self.reached(self.bodies.of_verb(verb), given));
        let params = verb.params.iter().map(|param| specialize_param(param, &substitution));
        let return_type = verb.return_type.as_ref();
        Ok(VerbDecl {
            is_open: verb.is_open,
            doc: verb.doc.clone(),
            contract: verb.contract.clone(),
            metadata: verb.metadata.clone(),
            name: specialized_local_name(&verb.name, &arguments),
            generic_parameters: Vec::new(),
            params: params.collect(),
            return_type: return_type
                .map(|return_type| specialize_return_type(return_type, &substitution)),
            body: specialize_block(&verb.body, &substitution),
            instance: Some(VerbInstance {
                type_arguments: arguments,
                void_values: void_values.unwrap_or_default(),
            }),
            span: verb.span,
            identity: verb.identity,
            node_ids: verb.node_ids.clone(),
        })
    }
}

/// The type parameters of the verb `name`, given `arguments`.
pub(super) fn substitution_of(
    name: &str,
    parameters: &[GenericParam],
    arguments: &[TypeName],
) -> Result<TypeSubstitution, BackendEmitError> {
    TypeSubstitution::for_type(name, parameters, arguments, SourceSpan::new(0, 0)).map_err(
        |error| {
            BackendEmitError(format!(
                "the specialization of `{name}` failed: {}",
                crate::diagnostics::render_unlocated_semantic_error(&error)
            ))
        },
    )
}

/// REQ-CG-0017, REQ-CG-0089: the name and the native name of an imported specialization come from the
/// verb it specializes, as this unit names it: the instance can be one of a call in another unit,
/// whose import binds the name of the call to another module.
pub(super) fn specialize_external_verb(
    verb: &ExternalVerbDecl,
    arguments: &[TypeName],
) -> Result<ExternalVerbDecl, BackendEmitError> {
    let substitution = substitution_of(&verb.name, &verb.generic_parameters, arguments)?;
    let native_symbol = if verb.module_import {
        Some(specialized_local_name(&verb.name, arguments))
    } else {
        Some(verb.native_symbol.clone().unwrap_or_else(|| verb.name.clone()))
    };
    Ok(ExternalVerbDecl {
        is_open: verb.is_open,
        doc: verb.doc.clone(),
        contract: verb.contract.clone(),
        unsafe_boundary: verb.unsafe_boundary,
        module_import: verb.module_import,
        abi: verb.abi,
        metadata: verb.metadata.clone(),
        name: specialized_name(&verb.name, arguments),
        native_symbol,
        provider_namespace: verb.provider_namespace.clone(),
        generic_parameters: Vec::new(),
        params: verb.params.iter().map(|param| specialize_param(param, &substitution)).collect(),
        return_type: verb
            .return_type
            .as_ref()
            .map(|return_type| specialize_return_type(return_type, &substitution)),
        span: verb.span,
        identity: verb.identity,
        instance: Some(VerbInstance {
            type_arguments: arguments.to_vec(),
            void_values: BTreeSet::new(),
        }),
    })
}

/// The name of the instance of the verb `name` for `arguments`. No other instance has it, and no
/// program can write it.
/// REQ-CG-0047
pub(super) fn specialized_name(name: &str, arguments: &[TypeName]) -> String {
    let arguments = arguments.iter().map(canonical_type_name).collect::<Vec<_>>().join(",");
    let encode = |byte: u8| match byte.is_ascii_alphanumeric() {
        true => char::from(byte).to_string(),
        false => format!("%{byte:02x}"),
    };
    format!("{name}%{}", arguments.bytes().map(encode).collect::<String>())
}

pub(super) fn specialized_local_name(name: &str, arguments: &[TypeName]) -> String {
    specialized_name(name.rsplit("::").next().unwrap_or(name), arguments)
}
