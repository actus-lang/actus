//! Where the value of a participant lies.

use std::collections::BTreeMap;

use crate::ast::{DeclarationId, HeldType, Program, TopLevelDecl, TypeId, TypeName};
use crate::codegen::{
    BackendContractError, BackendLayoutProvider, BackendValueId, BackendValueType,
};
use crate::lexer::SourceSpan;
use crate::mira::LocalId;

use super::super::errors::unsupported;
use super::super::scalar_types::backend_value_type;
use super::blocks::BodyLowering;
use super::functions::not_lowered;

/// The types of a unit, as its layouts know them.
pub(super) struct UnitTypes<'a> {
    pub(super) layouts: &'a dyn BackendLayoutProvider,
    /// The name that the unit has for each type that it declares or takes from another unit. The
    /// layouts are kept by these names.
    names: BTreeMap<DeclarationId, &'a str>,
}

impl<'a> UnitTypes<'a> {
    pub(super) fn of(program: &'a Program, layouts: &'a dyn BackendLayoutProvider) -> Self {
        let names = program.declarations.iter().filter_map(|declaration| {
            let (identity, name) = match declaration {
                TopLevelDecl::Struct(value) => (value.identity, &value.name),
                TopLevelDecl::Enum(value) => (value.identity, &value.name),
                TopLevelDecl::Pack(value) => (value.identity, &value.name),
                _ => return None,
            };
            Some((identity?, name.as_str()))
        });
        Self { layouts, names: names.collect() }
    }

    /// The type `held` as the unit names it.
    pub(super) fn named(&self, held: HeldType, span: SourceSpan) -> TypeName {
        let mut name = held.type_name(span);
        self.name(&mut name);
        name
    }

    fn name(&self, type_name: &mut TypeName) {
        if let Some(name) = type_name.resolved.and_then(|identity| self.names.get(&identity)) {
            type_name.name = (*name).to_owned();
        }
        type_name.arguments.iter_mut().for_each(|argument| self.name(argument));
    }

    /// What a value of the type `ty` is for the back ends.
    pub(super) fn value_type(&self, ty: TypeId, span: SourceSpan) -> Option<BackendValueType> {
        let owned = HeldType { ty, holding: crate::ast::Holding::Owned };
        backend_value_type(self.layouts, &self.named(owned, span))
    }
}

/// The values of one function, by the place of their number.
#[derive(Default)]
pub(super) struct Values {
    types: Vec<BackendValueType>,
}

impl Values {
    pub(super) fn allocate(&mut self, ty: BackendValueType) -> BackendValueId {
        self.types.push(ty);
        BackendValueId((self.types.len() - 1) as u32)
    }

    pub(super) fn ty(&self, value: BackendValueId) -> BackendValueType {
        self.types[value.0 as usize]
    }
}

impl BodyLowering<'_> {
    /// The type of the word that a scalar or a `String` of the type `ty` is.
    /// REQ-CG-0118
    pub(super) fn word(
        &self,
        ty: TypeId,
        span: SourceSpan,
    ) -> Result<BackendValueType, BackendContractError> {
        if !self.body.is_value(ty) {
            return Err(not_lowered(span, "a participant that is no scalar"));
        }
        self.types
            .value_type(ty, span)
            .filter(|ty| !matches!(ty, BackendValueType::Aggregate { .. }))
            .ok_or_else(|| not_lowered(span, "a value without bytes"))
    }

    /// The type of the word that the participant `local` is.
    pub(super) fn word_of(
        &self,
        local: LocalId,
        span: SourceSpan,
    ) -> Result<BackendValueType, BackendContractError> {
        let declared = self.body.local(local);
        let declared =
            declared.ok_or_else(|| unsupported(span, "internal error: no such local"))?;
        self.word(declared.ty, span)
    }
}
