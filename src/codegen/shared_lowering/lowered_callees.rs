//! What the lowering of a call needs of the verb or the method that it names: one table, by the
//! identity that the record of the call has (ADR-0148).

use std::collections::BTreeMap;

use crate::ast::{ExternalVerbDecl, ReturnAccess, ReturnType, Role, RoleId, TypeId, TypeName};
use crate::semantic::{CallableId, MethodId};

use super::declarations::SharedDeclarations;
use super::{
    BackendPassingMode, BackendReturnMode, BackendSignature, BackendValueType, SymbolIdentity,
};

/// What a call gives back.
pub(crate) struct GivenBack {
    /// `None` when the callee gives nothing back.
    pub(crate) ty: Option<BackendValueType>,
    /// How the callee hands it over.
    pub(crate) passing: BackendReturnMode,
    /// The type as it is declared; that of a view (`-> abs T`) has its role.
    pub(crate) type_name: Option<TypeName>,
}

/// A parameter of a callee, as a call hands an argument over to it.
pub(crate) struct LoweredParameter {
    pub(crate) ty: BackendValueType,
    pub(crate) mode: BackendPassingMode,
}

/// A verb of the unit, a verb that it takes from another unit, a C function, or a method that a
/// type performs.
pub(crate) struct LoweredCallee {
    pub(crate) symbol: SymbolIdentity,
    pub(crate) gives: GivenBack,
    /// In the order in which they are declared.
    pub(crate) parameters: Vec<LoweredParameter>,
}

/// Every callee of a unit that has a body or a C function.
/// REQ-CG-0095
#[derive(Default)]
pub(crate) struct LoweredCallees {
    callables: BTreeMap<CallableId, LoweredCallee>,
}

impl LoweredCallees {
    /// The callees that `declarations` declare. `verb_symbols` and `external_symbols` hold the
    /// symbol of each of their verbs and of each verb that they declare without a body.
    pub(super) fn of_declarations(
        declarations: &SharedDeclarations<'_>,
        verb_symbols: &[SymbolIdentity],
        external_symbols: &[SymbolIdentity],
    ) -> Self {
        let mut callees = Self::default();
        for ((verb, signature), symbol) in declarations.verbs.iter().zip(verb_symbols) {
            let id = CallableId::of_verb(verb.identity, verb.instance.as_ref());
            let callee = LoweredCallee {
                symbol: symbol.clone(),
                gives: gives(verb.return_type.as_ref(), signature),
                parameters: parameters(signature),
            };
            callees.callables.extend(id.map(|id| (id, callee)));
        }
        for ((external, signature), symbol) in declarations.externals.iter().zip(external_symbols) {
            let callee = LoweredCallee {
                symbol: symbol.clone(),
                gives: gives(external.return_type.as_ref(), signature),
                parameters: parameters(signature),
            };
            callees.callables.extend(external_id(external).map(|id| (id, callee)));
        }
        for (perform, method, signature) in &declarations.performances {
            let callee = LoweredCallee {
                symbol: signature.symbol.clone(),
                gives: gives(method.return_type.as_ref(), signature),
                parameters: parameters(signature),
            };
            let id = CallableId::of_method(perform, &method.name);
            callees.callables.extend(id.map(|id| (id, callee)));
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
}

fn external_id(external: &ExternalVerbDecl) -> Option<CallableId> {
    CallableId::of_verb(external.identity, external.instance.as_ref())
}

fn gives(declared: Option<&ReturnType>, signature: &BackendSignature) -> GivenBack {
    let ty = signature.return_value.ty;
    let type_name = declared.map(|ReturnType { ty, access, .. }| {
        let role = (*access == ReturnAccess::Abs).then_some(Role::Abs);
        TypeName { reference_role: role.or_else(|| ty.reference_role.clone()), ..ty.clone() }
    });
    let passing = signature.return_value.passing.clone();
    GivenBack { ty: (ty != BackendValueType::Unit).then_some(ty), passing, type_name }
}

/// The parameters of `signature` as a caller hands arguments over to them.
fn parameters(signature: &BackendSignature) -> Vec<LoweredParameter> {
    let lowered = signature.parameters.iter();
    lowered
        .map(|lowered| LoweredParameter { ty: lowered.ty, mode: lowered.passing.clone() })
        .collect()
}
