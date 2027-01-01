//! What the lowering of a call needs of the verb or the method that it names: one table, by the
//! identity that the record of the call has (ADR-0148).

use std::collections::BTreeMap;

use crate::ast::{
    DispatchMode, ExternalVerbDecl, HeldType, LanguageEnum, Param, ReturnAccess, ReturnType, Role,
    RoleId, TypeId, TypeName,
};
use crate::semantic::{CallableId, MethodId};

use super::declarations::{SharedDeclarations, is_c_function};
use super::scalar_types::backend_value_type;
use super::{
    BackendLayoutProvider, BackendPassingMode, BackendReturnMode, BackendSignature,
    BackendValueType, SymbolIdentity,
};

/// What a call gives back.
pub(crate) struct GivenBack {
    /// `None` when the callee gives nothing back.
    pub(crate) ty: Option<BackendValueType>,
    /// How the callee hands it over.
    pub(crate) passing: BackendReturnMode,
    /// The type as it is declared; that of a view (`-> abs T`) has its role.
    pub(crate) type_name: Option<TypeName>,
    /// The types of the payloads of a `Result`, by the tag of the variant.
    pub(crate) payloads: [Option<BackendValueType>; 2],
}

/// A parameter of a callee, as a call hands an argument over to it.
pub(crate) struct LoweredParameter {
    pub(crate) ty: BackendValueType,
    pub(crate) mode: BackendPassingMode,
    /// Whether an argument that is not lent is a value, which is read where it is written.
    /// REQ-CG-0038, REQ-COPY-0034
    pub(crate) takes_value: bool,
    /// The role of the dynamic object that the parameter takes, when it takes one.
    /// REQ-CG-0012
    pub(crate) dynamic_role: Option<String>,
}

/// A verb of the unit, a verb that it takes from another unit, a C function, or a method that a
/// type performs.
pub(crate) struct LoweredCallee {
    /// The name that a message gives it.
    pub(crate) name: String,
    pub(crate) symbol: SymbolIdentity,
    /// Whether it is a C function, which knows no heap block of a value that it takes over.
    pub(crate) in_c: bool,
    pub(crate) gives: GivenBack,
    /// In the order in which they are declared.
    pub(crate) parameters: Vec<LoweredParameter>,
}

/// Every callee of a unit that has a body or a C function.
/// REQ-CG-0095
#[derive(Default)]
pub(crate) struct LoweredCallees {
    callables: BTreeMap<CallableId, LoweredCallee>,
    /// What a call of `box` gives back, by the type of the contents. The language performs it.
    boxes: BTreeMap<HeldType, GivenBack>,
}

impl LoweredCallees {
    /// The callees that `declarations` declare. `verb_symbols` and `external_symbols` hold the
    /// symbol of each of their verbs and of each verb that they declare without a body.
    pub(super) fn of_declarations(
        declarations: &SharedDeclarations<'_>,
        verb_symbols: &[SymbolIdentity],
        external_symbols: &[SymbolIdentity],
        layouts: &impl BackendLayoutProvider,
    ) -> Self {
        let mut callees = Self::default();
        for ((verb, signature), symbol) in declarations.verbs.iter().zip(verb_symbols) {
            let id = CallableId::of_verb(verb.identity, verb.instance.as_ref());
            let callee = LoweredCallee {
                name: verb.name.clone(),
                symbol: symbol.clone(),
                in_c: false,
                gives: gives(verb.return_type.as_ref(), signature, layouts),
                parameters: parameters(&verb.params, signature, false),
            };
            callees.callables.extend(id.map(|id| (id, callee)));
        }
        for ((external, signature), symbol) in declarations.externals.iter().zip(external_symbols) {
            let in_c = is_c_function(external);
            let callee = LoweredCallee {
                name: external.name.clone(),
                symbol: symbol.clone(),
                in_c,
                gives: gives(external.return_type.as_ref(), signature, layouts),
                parameters: parameters(&external.params, signature, in_c),
            };
            callees.callables.extend(external_id(external).map(|id| (id, callee)));
        }
        for (perform, method, signature) in &declarations.performances {
            let callee = LoweredCallee {
                name: method.name.clone(),
                symbol: signature.symbol.clone(),
                in_c: false,
                gives: gives(method.return_type.as_ref(), signature, layouts),
                parameters: parameters(&method.params, signature, false),
            };
            let id = CallableId::of_method(perform, &method.name);
            callees.callables.extend(id.map(|id| (id, callee)));
        }
        for (boxing, signature) in &declarations.boxing {
            let Some(CallableId::Verb { type_arguments, .. }) = external_id(boxing) else {
                continue;
            };
            let given = gives(boxing.return_type.as_ref(), signature, layouts);
            callees.boxes.extend(type_arguments.first().map(|contents| (*contents, given)));
        }
        callees
    }

    /// The callee `id`; `None` when the unit does not declare it.
    pub(crate) fn of(&self, id: &CallableId) -> Option<&LoweredCallee> {
        self.callables.get(id)
    }

    /// The drop contract that is performed for the type `ty`.
    /// REQ-CLEAN-0102
    pub(crate) fn drop_contract(&self, ty: TypeId) -> Option<&LoweredCallee> {
        let method = MethodId { role: RoleId::Drop, name: "drop".to_owned() };
        self.callables.get(&CallableId::Performed { method, target: ty })
    }

    /// What `box` gives back for contents of the type `contents`.
    pub(crate) fn of_box(&self, contents: &HeldType) -> Option<&GivenBack> {
        self.boxes.get(contents)
    }
}

fn external_id(external: &ExternalVerbDecl) -> Option<CallableId> {
    CallableId::of_verb(external.identity, external.instance.as_ref())
}

fn gives(
    declared: Option<&ReturnType>,
    signature: &BackendSignature,
    layouts: &impl BackendLayoutProvider,
) -> GivenBack {
    let ty = signature.return_value.ty;
    let type_name = declared.map(|ReturnType { ty, access, .. }| {
        let role = (*access == ReturnAccess::Abs).then_some(Role::Abs);
        TypeName { reference_role: role.or_else(|| ty.reference_role.clone()), ..ty.clone() }
    });
    let result = type_name.as_ref().filter(|ty| ty.language_enum() == Some(LanguageEnum::Result));
    let payload = |place: usize| backend_value_type(layouts, &result?.arguments[place]);
    let payloads = [payload(0), payload(1)];
    let passing = signature.return_value.passing.clone();
    GivenBack { ty: (ty != BackendValueType::Unit).then_some(ty), passing, type_name, payloads }
}

/// The parameters `declared` as a caller hands arguments over to them. What an `erg` parameter of a
/// verb takes goes over to the verb like what a `dat` one takes; a C function (`in_c`) has the modes
/// of its signature.
/// REQ-CG-0027
fn parameters(
    declared: &[Param],
    signature: &BackendSignature,
    in_c: bool,
) -> Vec<LoweredParameter> {
    let lowered = declared.iter().zip(&signature.parameters).map(|(parameter, lowered)| {
        let mode = match &lowered.passing {
            BackendPassingMode::Indirect { layout } if !in_c => {
                BackendPassingMode::OwnershipTransfer { layout: *layout }
            }
            mode => mode.clone(),
        };
        let dynamic = parameter.dispatch == DispatchMode::Dynamic;
        let dynamic_role = dynamic.then(|| parameter.ty.name.clone());
        let takes_value = parameter.ty.names_value()
            || matches!(
                lowered.ty,
                BackendValueType::Bool
                    | BackendValueType::Integer { .. }
                    | BackendValueType::Float { .. }
            );
        LoweredParameter { ty: lowered.ty, mode, takes_value, dynamic_role }
    });
    lowered.collect()
}
