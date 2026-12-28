//! The places of a program that name a declaration: the type positions of its
//! declarations, and the verb calls and type uses of its bodies.

use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, DeclarationIdentity, EnumPayload, GenericParam, PackStorage, Param, Program,
    ReturnType, RoleId, TopLevelDecl, TypeName,
};
use crate::lexer::SourceSpan;
use crate::semantic::{JudgedBodies, JudgedBody};

use super::index::NamedDeclaration;

/// Collects `(span, declaration)` pairs: a span of a program, with the
/// declaration its text names.
pub(super) struct UseCollector<'a> {
    pub(super) uses: Vec<(SourceSpan, NamedDeclaration)>,
    /// What the calls of the body name that the collector is in; `None` for a body that the
    /// analysis did not judge, as one of another target.
    pub(super) body: Option<&'a JudgedBody>,
    /// The actions of the language that the program can call, each with its declaration in the
    /// standard library under the name that the program writes. The record of a call says which
    /// action it names; an action has one declaration.
    pub(super) actions: BTreeMap<&'a str, DeclarationId>,
}

/// The uses of every type position and every verb call of `program`, whose bodies are `bodies`.
///
/// REQ-DIAG-0018, REQ-DIAG-0036
pub(super) fn collect_uses(
    program: &Program,
    bodies: &JudgedBodies,
) -> Vec<(SourceSpan, NamedDeclaration)> {
    let actions = actions_of(program);
    let mut collector = UseCollector { uses: Vec::new(), body: None, actions };
    for declaration in &program.declarations {
        collector.declaration(declaration, bodies);
    }
    collector.uses
}

fn actions_of(program: &Program) -> BTreeMap<&str, DeclarationId> {
    let actions = program.declarations.iter().filter_map(|declaration| match declaration {
        TopLevelDecl::ExternalVerb(verb) if verb.intrinsic().is_some() => {
            Some((verb.name.as_str(), verb.identity?))
        }
        _ => None,
    });
    actions.collect()
}

impl<'a> UseCollector<'a> {
    /// A type position: the declaration it resolved to, and the types it applies.
    pub(super) fn type_name(&mut self, type_name: &TypeName) {
        if let Some(id) = type_name.resolved
            && matches!(id.identity(), DeclarationIdentity::Declaration(_))
        {
            self.uses.push((type_name.span, NamedDeclaration::Declaration(id)));
        }
        for argument in &type_name.arguments {
            self.type_name(argument);
        }
    }

    pub(super) fn optional_type(&mut self, type_name: Option<&TypeName>) {
        if let Some(type_name) = type_name {
            self.type_name(type_name);
        }
    }

    fn parameters(&mut self, params: &[Param], return_type: Option<&ReturnType>) {
        for param in params {
            self.type_name(&param.ty);
        }
        self.optional_type(return_type.map(|returned| &returned.ty));
    }

    fn generics(&mut self, generics: &[GenericParam]) {
        for parameter in generics {
            self.optional_type(parameter.bound.as_ref());
            for bound in &parameter.bounds {
                self.type_name(bound);
            }
        }
    }

    fn declaration(&mut self, declaration: &TopLevelDecl, bodies: &'a JudgedBodies) {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                self.generics(&verb.generic_parameters);
                self.parameters(&verb.params, verb.return_type.as_ref());
                self.body = bodies.of_verb(verb);
                self.block(&verb.body);
            }
            TopLevelDecl::ExternalVerb(verb) => {
                self.generics(&verb.generic_parameters);
                self.parameters(&verb.params, verb.return_type.as_ref());
            }
            TopLevelDecl::Struct(value) => {
                self.generics(&value.generic_parameters);
                for field in &value.fields {
                    self.type_name(&field.ty);
                }
            }
            TopLevelDecl::Enum(value) => self.enum_payloads(value),
            TopLevelDecl::Pack(value) => self.pack(value),
            TopLevelDecl::Role(value) => {
                for method in &value.methods {
                    self.parameters(&method.params, method.return_type.as_ref());
                }
            }
            TopLevelDecl::Perform(value) => self.perform(value, bodies),
            TopLevelDecl::Constant(value) => self.type_name(&value.ty),
            TopLevelDecl::Serialize(value) => self.type_name(&value.source_type),
            TopLevelDecl::Import(_) | TopLevelDecl::OpenSibling(_) => {}
        }
    }

    fn enum_payloads(&mut self, value: &crate::ast::EnumDef) {
        self.generics(&value.generic_parameters);
        for variant in &value.variants {
            match &variant.payload {
                EnumPayload::Unit => {}
                EnumPayload::Tuple(types) => types.iter().for_each(|ty| self.type_name(ty)),
                EnumPayload::Struct(fields) => fields.iter().for_each(|f| self.type_name(&f.ty)),
            }
        }
    }

    fn pack(&mut self, value: &crate::ast::PackDecl) {
        match &value.storage {
            PackStorage::Scalar(type_name) => self.type_name(type_name),
            PackStorage::ByteArray { type_name, element, .. } => {
                self.type_name(type_name);
                self.type_name(element);
            }
        }
        for field in &value.fields {
            self.type_name(&field.ty);
        }
    }

    fn perform(&mut self, value: &crate::ast::PerformDecl, bodies: &'a JudgedBodies) {
        let role = value.role.and_then(RoleId::declaration).map(NamedDeclaration::Declaration);
        self.uses.extend(role.map(|role| (value.span, role)));
        self.type_name(&value.target);
        for method in &value.methods {
            self.parameters(&method.params, method.return_type.as_ref());
            self.body = bodies.of_method(value, &method.name);
            self.block(&method.body);
        }
    }
}
