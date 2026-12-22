//! Signature help of a call written after a module: `left::make(` shows the
//! signature of the verb that the import `left` offers.

use serde_json::Value;

use crate::ast::{Program, TopLevelDecl, TypeName, VerbDecl};
use crate::lexer::scan;
use crate::modules::ModuleResolver;
use crate::parser::parse;
use crate::project::check::OpenSources;

use super::lookup::callable_signature;
use crate::lsp::editor::definition::PackageKnowledge;
use crate::lsp::editor::hover::contract_documentation;
use crate::lsp::editor::uri::file_uri_to_path;

/// The signature of the verb `name` that the import bound as `namespace` exports,
/// written with the module when another declaration of the package has the same
/// name. The imports are read from the text, or from the program the document
/// last parsed to while the call is being typed. `None` when `namespace` is no
/// import or the module has no such verb.
///
/// REQ-DIAG-0021
pub(super) fn imported_signature(
    uri: &str,
    source: &str,
    namespace: &str,
    name: &str,
    overlays: &OpenSources,
    knowledge: &PackageKnowledge,
) -> Option<Vec<Value>> {
    let parsed = parse(scan(source).0).ok();
    let program = parsed.as_ref().or(knowledge.last_valid.as_ref())?;
    let module_path = bound_module(program, namespace)?;
    let configuration = overlays.configuration_of(&file_uri_to_path(uri)?).ok()?;
    let resolver = ModuleResolver::with_dependencies_and_runtime(
        configuration.source_root(),
        configuration.dependency_roots(),
        configuration.runtime_source_root(),
        configuration.runtime_module_roots(),
    )
    .with_canonical_packages(configuration.canonical_packages(), configuration.package_name());
    let exports =
        crate::modules::exports_module_with_overlays(&resolver, &module_path, overlays).ok()?;
    let unit =
        crate::modules::load_module_unit_with_overlays(&resolver, &module_path, overlays).ok()?;
    let index = knowledge.analysis.as_ref().and_then(|analysis| analysis.declarations());
    let twin = |name: &str| index.is_some_and(|index| index.has_twin_named(&module_path, name));
    let label = if twin(name) { format!("{module_path}::{name}") } else { name.to_owned() };
    let qualified = |ty: &TypeName| qualify_type(ty, &module_path, &twin);
    unit.sources()
        .iter()
        .filter(|module| {
            exports
                .symbols
                .iter()
                .any(|symbol| symbol.name == name && symbol.source == module.path())
        })
        .flat_map(|module| module.program().declarations.iter())
        .find_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if verb.name == name => {
                Some(verb_signature(verb, &label, &qualified))
            }
            _ => None,
        })
        .map(|signature| vec![signature])
}

/// The signature of `verb` written as `label`, with its types spelled by `qualified`.
fn verb_signature(
    verb: &VerbDecl,
    label: &str,
    qualified: &dyn Fn(&TypeName) -> TypeName,
) -> Value {
    let mut params = verb.params.clone();
    for param in &mut params {
        param.ty = qualified(&param.ty);
    }
    let mut return_type = verb.return_type.clone();
    if let Some(returned) = &mut return_type {
        returned.ty = qualified(&returned.ty);
    }
    callable_signature(
        label,
        &verb.generic_parameters,
        &params,
        return_type.as_ref(),
        contract_documentation(verb.doc.as_deref(), verb.contract.as_ref()).as_deref(),
    )
}

/// `ty` with the types of `module_path` that have a twin written with the module,
/// as the hover of the declaration writes them.
fn qualify_type(ty: &TypeName, module_path: &str, twin: &dyn Fn(&str) -> bool) -> TypeName {
    let mut qualified = ty.clone();
    if twin(&ty.name) {
        qualified.name = format!("{module_path}::{}", ty.name);
    }
    qualified.arguments =
        ty.arguments.iter().map(|argument| qualify_type(argument, module_path, twin)).collect();
    qualified
}

/// The module path of the import that `namespace` names in the program.
fn bound_module(program: &Program, namespace: &str) -> Option<String> {
    program.declarations.iter().find_map(|declaration| {
        let TopLevelDecl::Import(import) = declaration else { return None };
        let binding = import.alias.as_deref().or_else(|| import.path.rsplit("::").next());
        (binding == Some(namespace)).then(|| import.path.clone())
    })
}
