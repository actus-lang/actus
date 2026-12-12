//! The places of a program that name a declaration: the type positions of its
//! declarations, and the verb calls and type uses of its bodies.

use std::collections::BTreeMap;

use crate::ast::{
    DeclarationId, DeclarationIdentity, EnumPayload, GenericParam, PackStorage, Param, Program,
    ReturnType, TopLevelDecl, TypeName,
};
use crate::lexer::SourceSpan;

/// Collects `(span, declaration)` pairs: a span of a program, with the
/// declaration its text names.
pub(super) struct UseCollector {
    pub(super) uses: Vec<(SourceSpan, DeclarationId)>,
    /// The verbs a program can call by the name it writes: its own and the aliases
    /// of the verbs it imports, each with the identity of the declaration.
    pub(super) callees: BTreeMap<String, DeclarationId>,
}

/// The uses of every type position and every verb call of `program`.
///
/// REQ-DIAG-0018
pub(super) fn collect_uses(program: &Program) -> Vec<(SourceSpan, DeclarationId)> {
    let mut collector = UseCollector { uses: Vec::new(), callees: callees_of(program) };
    for declaration in &program.declarations {
        collector.declaration(declaration);
    }
    collector.uses
}

fn callees_of(program: &Program) -> BTreeMap<String, DeclarationId> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) => Some((verb.name.clone(), verb.identity?)),
            TopLevelDecl::ExternalVerb(verb) => Some((verb.name.clone(), verb.identity?)),
            _ => None,
        })
        .collect()
}

impl UseCollector {
    /// A type position: the declaration it resolved to, and the types it applies.
    pub(super) fn type_name(&mut self, type_name: &TypeName) {
        if let Some(id) = type_name.resolved
            && matches!(id.identity(), DeclarationIdentity::Declaration(_))
        {
            self.uses.push((type_name.span, id));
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

    fn declaration(&mut self, declaration: &TopLevelDecl) {
        match declaration {
            TopLevelDecl::Verb(verb) => {
                self.generics(&verb.generic_parameters);
                self.parameters(&verb.params, verb.return_type.as_ref());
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
            TopLevelDecl::Perform(value) => self.perform(value),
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

    fn perform(&mut self, value: &crate::ast::PerformDecl) {
        self.optional_type(value.role_type.as_ref());
        self.type_name(&value.target);
        for method in &value.methods {
            self.generics(&method.generic_parameters);
            self.parameters(&method.params, method.return_type.as_ref());
            self.block(&method.body);
        }
    }
}
