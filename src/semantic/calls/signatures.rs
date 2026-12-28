use crate::ast::{
    Argument, Capability, DispatchMode, Effect, ExternalVerbDecl, GenericParam, IntrinsicVerb,
    ReturnAccess, Role, TypeName, VerbDecl, VerbInstance,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VerbSignature {
    pub(crate) params: Vec<(String, Role, crate::ast::TypeName)>,
    pub(crate) dynamic_params: Vec<DispatchMode>,
    pub(crate) return_type_name: Option<crate::ast::TypeName>,
    pub(crate) return_access: Option<ReturnAccess>,
    pub(crate) generic_parameters: Vec<GenericParam>,
    pub(crate) external: bool,
    pub(crate) must_use: Option<String>,
    pub(crate) effects: Vec<Effect>,
    pub(crate) capabilities: Vec<Capability>,
    pub(crate) deterministic: bool,
    pub(crate) realtime: bool,
    pub(crate) bounded: Option<crate::ast::BoundedContract>,
    /// The verb this signature belongs to (ADR-0108), when annotated.
    pub(crate) identity: Option<crate::ast::DeclarationId>,
    /// REQ-CG-0089: the types that an instance gives the type parameters of the verb it is made
    /// from; none for a verb as a program writes it.
    pub(crate) type_arguments: Vec<TypeName>,
    /// REQ-TYPE-0043: the action of the language that the verb declares.
    pub(crate) intrinsic: Option<IntrinsicVerb>,
}

impl VerbSignature {
    /// Whether the declared result is a value that the caller owns, without `abs`.
    /// REQ-OWN-0038
    pub(in crate::semantic) fn returns_owned(&self) -> bool {
        self.return_access == Some(ReturnAccess::Owned)
    }

    /// The type `result`, which a call of this signature gives, with the role that the caller holds
    /// it in: a result declared `abs` is observed.
    /// REQ-CG-0085
    pub(in crate::semantic) fn held_result(&self, result: TypeName) -> TypeName {
        match self.return_access {
            Some(ReturnAccess::Abs) => result.observed(),
            _ => result,
        }
    }

    /// The parameter that `argument`, at `position` of a call, is given to: the one that its
    /// label names.
    /// REQ-CG-0037
    pub(in crate::semantic) fn parameter_of(
        &self,
        position: usize,
        argument: &Argument,
    ) -> Option<&(String, Role, crate::ast::TypeName)> {
        match &argument.name {
            Some(label) => self.params.iter().find(|(name, _, _)| name == label),
            None => self.params.get(position),
        }
    }

    /// The arguments that a generic verb takes for parameters whose types its type parameters
    /// settle, each with its role.
    pub(in crate::semantic) fn generic_participants<'a>(
        &'a self,
        arguments: &'a [Argument],
    ) -> Vec<(&'a Role, &'a Argument)> {
        let is_parameter =
            |name: &str| self.generic_parameters.iter().any(|parameter| parameter.name == name);
        let generic = arguments.iter().enumerate().filter_map(|(position, argument)| {
            let (_, role, ty) = self.parameter_of(position, argument)?;
            ty.names_any(&is_parameter).then_some((role, argument))
        });
        generic.collect()
    }

    /// The signature of an action of the language that has the parameters
    /// `params` and no declaration.
    pub(in crate::semantic) fn of_action(
        params: Vec<(String, Role, crate::ast::TypeName)>,
    ) -> Self {
        Self {
            dynamic_params: vec![DispatchMode::Static; params.len()],
            params,
            return_type_name: None,
            return_access: None,
            generic_parameters: Vec::new(),
            external: false,
            must_use: None,
            effects: Vec::new(),
            capabilities: Vec::new(),
            deterministic: false,
            realtime: false,
            bounded: None,
            identity: None,
            type_arguments: Vec::new(),
            intrinsic: None,
        }
    }
}

pub(super) fn has_matching_named_signature(
    signature: Option<&VerbSignature>,
    arguments: &[Argument],
) -> bool {
    let Some(signature) = signature else { return false };
    arguments.len() == signature.params.len()
        && arguments.iter().all(|argument| {
            argument.name.as_ref().is_some_and(|name| {
                signature.params.iter().any(|(parameter, _, _)| parameter == name)
            })
        })
}

impl VerbDecl {
    pub(crate) fn signature(&self) -> VerbSignature {
        VerbSignature {
            params: self
                .params
                .iter()
                .map(|parameter| {
                    (parameter.name.clone(), parameter.role.clone(), parameter.ty.clone())
                })
                .collect(),
            dynamic_params: self.params.iter().map(|parameter| parameter.dispatch).collect(),
            return_type_name: self.return_type.as_ref().map(|return_type| return_type.ty.clone()),
            return_access: self.return_type.as_ref().map(|return_type| return_type.access),
            generic_parameters: self.generic_parameters.clone(),
            external: false,
            must_use: self.metadata.iter().find_map(|attribute| match attribute {
                crate::ast::MetaAttribute::MustUse(reason) => Some(reason.clone()),
                _ => None,
            }),
            effects: metadata_effects(&self.metadata),
            capabilities: metadata_capabilities(&self.metadata),
            deterministic: metadata_is_deterministic(&self.metadata),
            realtime: metadata_is_realtime(&self.metadata),
            bounded: metadata_bounded(&self.metadata),
            identity: self.identity,
            type_arguments: given_types(self.instance.as_ref()),
            intrinsic: None,
        }
    }
}

impl ExternalVerbDecl {
    pub(crate) fn signature(&self) -> VerbSignature {
        VerbSignature {
            params: self
                .params
                .iter()
                .map(|parameter| {
                    (parameter.name.clone(), parameter.role.clone(), parameter.ty.clone())
                })
                .collect(),
            dynamic_params: self.params.iter().map(|parameter| parameter.dispatch).collect(),
            return_type_name: self.return_type.as_ref().map(|return_type| return_type.ty.clone()),
            return_access: self.return_type.as_ref().map(|return_type| return_type.access),
            generic_parameters: self.generic_parameters.clone(),
            external: true,
            must_use: self.metadata.iter().find_map(|attribute| match attribute {
                crate::ast::MetaAttribute::MustUse(reason) => Some(reason.clone()),
                _ => None,
            }),
            effects: metadata_effects(&self.metadata),
            capabilities: metadata_capabilities(&self.metadata),
            deterministic: metadata_is_deterministic(&self.metadata),
            realtime: metadata_is_realtime(&self.metadata),
            bounded: metadata_bounded(&self.metadata),
            identity: self.identity,
            type_arguments: given_types(self.instance.as_ref()),
            intrinsic: self.intrinsic(),
        }
    }
}

fn given_types(instance: Option<&VerbInstance>) -> Vec<TypeName> {
    instance.map_or_else(Vec::new, |instance| instance.type_arguments.clone())
}

fn metadata_effects(metadata: &[crate::ast::MetaAttribute]) -> Vec<Effect> {
    metadata
        .iter()
        .filter_map(|attribute| match attribute {
            crate::ast::MetaAttribute::Effect(effect) => Some(*effect),
            _ => None,
        })
        .collect()
}

fn metadata_capabilities(metadata: &[crate::ast::MetaAttribute]) -> Vec<Capability> {
    metadata
        .iter()
        .filter_map(|attribute| match attribute {
            crate::ast::MetaAttribute::Capability(capability) => Some(*capability),
            _ => None,
        })
        .collect()
}

fn metadata_is_deterministic(metadata: &[crate::ast::MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Deterministic))
}

fn metadata_is_realtime(metadata: &[crate::ast::MetaAttribute]) -> bool {
    metadata.iter().any(|attribute| matches!(attribute, crate::ast::MetaAttribute::Realtime))
}

fn metadata_bounded(metadata: &[crate::ast::MetaAttribute]) -> Option<crate::ast::BoundedContract> {
    metadata.iter().find_map(|attribute| match attribute {
        crate::ast::MetaAttribute::Bounded(contract) => Some(contract.clone()),
        _ => None,
    })
}
