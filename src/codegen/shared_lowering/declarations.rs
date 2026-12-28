use std::collections::BTreeMap;

use crate::ast::{
    ExternalVerbDecl, IntrinsicVerb, PerformDecl, Program, Role, TopLevelDecl, TypeName, VerbDecl,
};

use super::dynamic_dispatch::DynamicDispatch;
use super::errors::unsupported;
use super::{
    BackendContractError, BackendExternal, BackendLayoutProvider, BackendParameter,
    BackendPassingMode, BackendSignature, BackendSymbolBindings, BackendValueType, SymbolIdentity,
    SymbolKind, lower_parameter, lower_return,
};
use crate::codegen::{is_one_address, lower_verb_signature};

/// The verbs and the performed methods that a unit declares, each with its signature.
pub(crate) struct SharedDeclarations<'program> {
    pub(crate) verbs: Vec<(&'program VerbDecl, BackendSignature)>,
    /// The verbs that a function performs, in C or in another unit.
    pub(crate) externals: Vec<(&'program ExternalVerbDecl, BackendSignature)>,
    /// REQ-TYPE-0043: the instances of `box`, which the language performs.
    pub(crate) boxing: Vec<(&'program ExternalVerbDecl, BackendSignature)>,
    pub(crate) performances: Vec<(&'program PerformDecl, &'program VerbDecl, BackendSignature)>,
    pub(crate) performance_externals: Vec<BackendExternal>,
    /// The vtables of the program (REQ-CG-0012).
    pub(crate) dynamic: DynamicDispatch,
}

impl<'program> SharedDeclarations<'program> {
    pub(crate) fn new(
        namespace: &str,
        program: &'program Program,
        layouts: &impl BackendLayoutProvider,
    ) -> Result<Self, BackendContractError> {
        let (mut verbs, mut externals, mut boxing) = (Vec::new(), Vec::new(), Vec::new());
        let mut performances = Vec::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => {
                    verbs.push((verb, lower_verb_signature(namespace, verb, layouts)?));
                }
                TopLevelDecl::ExternalVerb(external) => {
                    let performed = match external.intrinsic() {
                        Some(IntrinsicVerb::Box) => &mut boxing,
                        None => &mut externals,
                    };
                    performed.push((external, lower_external_signature(external, layouts)?));
                }
                TopLevelDecl::Perform(perform) => {
                    for method in &perform.methods {
                        let signature =
                            lower_performance_signature(namespace, perform, method, layouts)?;
                        performances.push((perform, method, signature));
                    }
                }
                _ => {}
            }
        }
        let performance_externals = performance_externals(&performances)?;
        let dynamic = DynamicDispatch::new(namespace, program, &performances, layouts);
        Ok(Self { verbs, externals, boxing, performances, performance_externals, dynamic })
    }
}

/// The methods that types of other units perform, without those that the unit performs itself.
fn performance_externals(
    performances: &[(&PerformDecl, &VerbDecl, BackendSignature)],
) -> Result<Vec<BackendExternal>, BackendContractError> {
    let (imported, own) =
        performances.iter().partition::<Vec<_>, _>(|(perform, _, _)| perform.module_import);
    let own = own.iter().map(|(_, _, signature)| signature.symbol.as_str());
    let own = own.collect::<std::collections::BTreeSet<_>>();
    let imported = imported.iter().map(|(_, _, signature)| signature);
    imported
        .filter(|signature| !own.contains(signature.symbol.as_str()))
        .map(performance_external)
        .collect()
}

pub(crate) fn build_backend_externals(
    externals: Vec<(&ExternalVerbDecl, BackendSignature)>,
    symbols: Vec<SymbolIdentity>,
) -> Result<Vec<BackendExternal>, BackendContractError> {
    let mut unique: BTreeMap<SymbolIdentity, BackendExternal> = BTreeMap::new();
    for ((_, signature), symbol) in externals.into_iter().zip(symbols) {
        let BackendSignature { parameters, return_value, .. } = signature;
        let lowered = BackendExternal { symbol, parameters, return_value };
        if let Some(existing) = unique.get(&lowered.symbol) {
            if !compatible_external_signature(existing, &lowered)
                || existing.return_value != lowered.return_value
            {
                return Err(BackendContractError::InvalidExternalSymbol);
            }
            continue;
        }
        unique.insert(lowered.symbol.clone(), lowered);
    }
    Ok(unique.into_values().collect())
}

fn compatible_external_signature(left: &BackendExternal, right: &BackendExternal) -> bool {
    left.parameters.len() == right.parameters.len()
        && left.parameters.iter().zip(&right.parameters).all(|(left, right)| {
            left.role == right.role && left.ty == right.ty && left.passing == right.passing
        })
}

fn performance_external(
    signature: &BackendSignature,
) -> Result<BackendExternal, BackendContractError> {
    Ok(BackendExternal {
        symbol: SymbolIdentity::external_raw(signature.symbol.as_str())
            .map_err(|_| BackendContractError::InvalidExternalSymbol)?,
        parameters: signature.parameters.clone(),
        return_value: signature.return_value.clone(),
    })
}

fn lower_performance_signature(
    namespace: &str,
    perform: &PerformDecl,
    method: &VerbDecl,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendSignature, BackendContractError> {
    let target = perform.target.stable_symbol_name();
    let role = perform.role_symbol_name();
    let symbol_namespace = perform.module_import_namespace.as_deref().unwrap_or(namespace);
    let symbol = SymbolIdentity::specialized(
        symbol_namespace,
        SymbolKind::Performance,
        &method.name,
        &[&role, &target],
    )
    .map_err(|error| unsupported(method.span, error.to_string()))?;
    let parameters = method
        .params
        .iter()
        .map(|parameter| lower_parameter(parameter, layouts))
        .collect::<Result<Vec<_>, _>>()?;
    let return_value = lower_return(method.return_type.as_ref(), layouts)?;
    Ok(BackendSignature { symbol, parameters, return_value })
}

/// The native symbol of each of `externals`, the verbs that a unit declares without a body. An imported verb
/// names the unit that defines it (`provider_namespace`), and its symbol is the
/// one that unit gave it; a source name that two units share never decides
/// which one a call means.
///
/// REQ-CG-0016
pub(crate) fn scalar_external_symbols(
    namespace: &str,
    externals: &[&ExternalVerbDecl],
    bindings: Option<&BackendSymbolBindings>,
) -> Result<Vec<SymbolIdentity>, BackendContractError> {
    externals
        .iter()
        .map(|external| {
            let source = external.native_symbol.as_deref().unwrap_or(&external.name);
            // A declaration that is not an import and names its native symbol
            // names exactly that C symbol; the import bindings, which map the
            // names of module verbs, must not rename it.
            let named_directly = !external.module_import && external.native_symbol.is_some();
            let symbol = match (&external.provider_namespace, bindings) {
                (Some(provider), Some(bindings)) if !named_directly => {
                    bindings.provider_symbol(provider, source).ok_or_else(|| {
                        unsupported(
                            external.span,
                            format!("verb `{source}` has no symbol in unit `{provider}`"),
                        )
                    })?
                }
                _ => bindings
                    .filter(|_| !named_directly)
                    .map(|bindings| bindings.external_symbol(namespace, source))
                    .unwrap_or(source),
            };
            SymbolIdentity::external_raw(symbol)
                .map_err(|error| unsupported(external.span, error.to_string()))
        })
        .collect()
}

/// An external declaration's signature. A C function returns a view directly
/// (REQ-CG-0021) and a handle such as `Region` directly. An enum, `Option`,
/// `Result`, array, pack or struct it returns is a participant handed to the
/// caller: the caller lends a slot of the REQ-CG-0022 layout as the hidden
/// first argument, the C function writes the value there and returns nothing,
/// so no enum value is held in a block that no owner names.
///
/// REQ-CG-0021, REQ-CG-0032, REQ-FFI-0001
pub(super) fn lower_external_signature(
    external: &ExternalVerbDecl,
    layouts: &impl BackendLayoutProvider,
) -> Result<BackendSignature, BackendContractError> {
    let symbol = SymbolIdentity::external_raw(&external.name)
        .map_err(|error| unsupported(external.span, error.to_string()))?;
    let mut parameters = external
        .params
        .iter()
        .map(|parameter| lower_parameter(parameter, layouts))
        .collect::<Result<Vec<_>, _>>()?;
    if is_c_function(external) {
        for (declared, parameter) in external.params.iter().zip(&mut parameters) {
            if passes_itself_to_c(&declared.ty, parameter) {
                parameter.passing = BackendPassingMode::Direct;
            }
        }
    }
    let mut return_value = lower_return(external.return_type.as_ref(), layouts)?;
    // A C function that returns `-> abs Buffer` returns the handle itself; only a verb of an
    // Actus unit fills the header slot of its caller.
    if is_c_function(external)
        && return_value.role == Some(Role::Abs)
        && return_value.ty == BackendValueType::Pointer
    {
        return_value.passing = crate::codegen::BackendReturnMode::Direct;
    }
    Ok(BackendSignature { symbol, parameters, return_value })
}

/// Whether a C function takes the value of a parameter that a verb takes at its place: an observed
/// enum that carries nothing is its number, and a lent `String` or address of device memory is
/// the address itself, whose target the function works on.
/// REQ-CG-0086
fn passes_itself_to_c(declared: &TypeName, parameter: &BackendParameter) -> bool {
    let at_place = parameter.passing.lent_word(parameter.ty).is_some();
    let is_address = is_one_address(declared) && declared.boxed_contents().is_none();
    at_place && (parameter.role == Role::Abs || is_address)
}

/// Whether `external` is a C function, not a verb of another unit. A declaration written as
/// `extern "C"` names no provider unit, also where another module imports it.
pub(super) fn is_c_function(external: &ExternalVerbDecl) -> bool {
    !external.module_import || external.provider_namespace.is_none()
}
