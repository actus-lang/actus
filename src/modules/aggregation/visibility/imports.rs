use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use crate::ast::{EnumPayload, GenericParam, Param, Program, ReturnType, TopLevelDecl, TypeName};
use crate::lexer::SourceSpan;

use super::super::super::resolver::ModuleResolver;
use super::super::registry::names_a_language_type;
use super::super::types::ModuleError;
use super::super::unit::{ModuleUnit, load_module_unit_with_overlays};
use super::expression_checks;

pub(in crate::modules::aggregation) fn validate_import_visibility(
    program: &Program,
    module_path: &str,
    namespace: Option<&str>,
    unit: &ModuleUnit,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
) -> Result<(), ModuleError> {
    if program
        .declarations
        .iter()
        .any(|declaration| matches!(declaration, TopLevelDecl::OpenSibling(_)))
    {
        return Ok(());
    }
    let private_verbs = private_names(unit, &["verb"]);
    // A role names a contract, not a value type, yet it appears wherever a type
    // name does (`dynamic R` parameters, bounds, `perform R for T`).
    let private_types = private_names(unit, &["struct", "pack", "enum", "role"]);
    let private_constants = private_names(unit, &["const"]);
    let own_verbs = own_names(program, &["verb"]);
    let mut own_types = own_names(program, &["struct", "pack", "enum", "role"]);
    // A name that the language gives a type is a name of every program.
    own_types.extend(private_types.iter().filter(|name| names_a_language_type(name)).cloned());
    let own_constants = own_names(program, &["const"]);
    let offers = |name: &str| offers_name(program, module_path, name, resolver, overlays);
    let context = expression_checks::VisibilityContext {
        private_verbs: &private_verbs,
        private_types: &private_types,
        private_constants: &private_constants,
        module_path,
        namespace,
        own_verbs: &own_verbs,
        offers: &offers,
        own_types: &own_types,
        own_constants: &own_constants,
        unit,
        bindings: RefCell::default(),
        parameters: RefCell::default(),
    };
    for declaration in &program.declarations {
        let verbs = match declaration {
            TopLevelDecl::Verb(verb) => std::slice::from_ref(verb),
            TopLevelDecl::Perform(perform) => perform.methods.as_slice(),
            _ => &[],
        };
        verbs.iter().try_for_each(|verb| expression_checks::check_verb_body(verb, &context))?;
        check_signatures(declaration, &context)?;
    }
    Ok(())
}

/// Rejects private types and roles of the imported unit in the importer's
/// declaration signatures: parameters, returns, fields, generic bounds and
/// `perform` headers. A type written through the importer's namespace,
/// `m::Secret`, is the type `Secret` of the unit (BUG-0247); an unqualified
/// name of a type the importer declares itself is that type (BUG-0254).
/// REQ-MOD-0020, REQ-MOD-0021
fn check_signatures(
    declaration: &TopLevelDecl,
    context: &expression_checks::VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    let check = |ty: &TypeName| check_type_tree(ty, context);
    let check_callable = |generics: &[GenericParam], params: &[Param], ret: Option<&ReturnType>| {
        context.with_parameters(generics, || {
            generics.iter().try_for_each(|generic| check_generic(generic, &check))?;
            params.iter().try_for_each(|param| check(&param.ty))?;
            ret.map_or(Ok(()), |ret| check(&ret.ty))
        })
    };
    match declaration {
        TopLevelDecl::Verb(verb) => {
            check_callable(&verb.generic_parameters, &verb.params, verb.return_type.as_ref())
        }
        TopLevelDecl::Struct(structure) => {
            let generics = &structure.generic_parameters;
            context.with_parameters(generics, || {
                generics.iter().try_for_each(|generic| check_generic(generic, &check))?;
                structure.fields.iter().try_for_each(|field| check(&field.ty))
            })
        }
        TopLevelDecl::Enum(value) => {
            let generics = &value.generic_parameters;
            context.with_parameters(generics, || {
                generics.iter().try_for_each(|generic| check_generic(generic, &check))?;
                value.variants.iter().try_for_each(|variant| match &variant.payload {
                    EnumPayload::Unit => Ok(()),
                    EnumPayload::Tuple(types) => types.iter().try_for_each(&check),
                    EnumPayload::Struct(fields) => {
                        fields.iter().try_for_each(|field| check(&field.ty))
                    }
                })
            })
        }
        TopLevelDecl::Perform(perform) => {
            check_imported_type(&perform.role_name, context, perform.span)?;
            check(&perform.target)?;
            perform.methods.iter().try_for_each(|method| {
                check_callable(
                    &method.generic_parameters,
                    &method.params,
                    method.return_type.as_ref(),
                )
            })
        }
        _ => Ok(()),
    }
}

fn check_generic(
    generic: &GenericParam,
    check: &dyn Fn(&TypeName) -> Result<(), ModuleError>,
) -> Result<(), ModuleError> {
    generic.bound.iter().chain(&generic.bounds).try_for_each(check)
}

fn check_type_tree(
    ty: &TypeName,
    context: &expression_checks::VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    check_imported_type(&ty.name, context, ty.span)?;
    ty.arguments.iter().try_for_each(|argument| check_type_tree(argument, context))
}

fn check_imported_type(
    name: &str,
    context: &expression_checks::VisibilityContext<'_>,
    span: SourceSpan,
) -> Result<(), ModuleError> {
    let own = |name: &str| context.is_own(name, context.own_types, context.private_types);
    match imported_spelling(name, context.namespace, own) {
        Some(name) => {
            reject_private(name, context.private_types, context.module_path, context.unit, span)
        }
        None => Ok(()),
    }
}

/// The name of a declaration of the imported unit that `name` may spell: the
/// member of `namespace::member`, or `name` itself unless it is unqualified
/// and `own` says the importer has it. A declaration of the importer, or one
/// that it opens from another module, wins over a private one of the imported
/// unit with the same name, so it is never reported as private (BUG-0254).
/// REQ-MOD-0020, REQ-MOD-0021
pub(super) fn imported_spelling<'a>(
    name: &'a str,
    namespace: Option<&str>,
    own: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    match name.rsplit_once("::") {
        Some((qualifier, member)) if namespace == Some(qualifier) => Some(member),
        None if own(name) => None,
        _ => Some(name),
    }
}

/// Whether a module other than `module_path` that `program` opens, or selects `name` from, exports
/// `name`.
fn offers_name(
    program: &Program,
    module_path: &str,
    name: &str,
    resolver: &ModuleResolver,
    overlays: &HashMap<PathBuf, String>,
) -> bool {
    program.declarations.iter().any(|declaration| {
        let TopLevelDecl::Import(import) = declaration else { return false };
        let brings = import.is_open || import.selected.iter().any(|selected| selected == name);
        brings
            && import.path != module_path
            && load_module_unit_with_overlays(resolver, &import.path, overlays)
                .is_ok_and(|unit| unit.exports().symbols.iter().any(|symbol| symbol.name == name))
    })
}

/// The names of the importer's own declarations of the given kinds.
fn own_names(program: &Program, kinds: &[&str]) -> BTreeSet<String> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| super::super::validation::export_identity(declaration))
        .filter(|(declaration_kind, _)| kinds.contains(declaration_kind))
        .map(|(_, name)| name)
        .collect()
}

/// Strips the importer's own namespace from `namespace::member`, so that a
/// qualified name is checked like the unqualified one and a private member
/// is reported as private (E1109), with the same message (BUG-0247); any
/// other qualifier is left for name resolution to report.
/// REQ-MOD-0020
pub(super) fn unqualified<'a>(name: &'a str, namespace: Option<&str>) -> &'a str {
    match name.rsplit_once("::") {
        Some((qualifier, member)) if namespace == Some(qualifier) => member,
        _ => name,
    }
}

fn private_names(unit: &ModuleUnit, kinds: &[&str]) -> BTreeSet<String> {
    unit.implementation()
        .declarations
        .iter()
        // Internal import aliases (ADR-0110) name the unit's own verbs.
        .filter(|declaration| {
            !matches!(declaration, TopLevelDecl::ExternalVerb(verb) if verb.module_import)
        })
        .filter_map(|declaration| super::super::validation::export_identity(declaration))
        .filter(|(declaration_kind, name)| {
            kinds.contains(declaration_kind) && !unit.exports().contains(declaration_kind, name)
        })
        .map(|(_, name)| name)
        .collect()
}

pub(super) fn check_type_name(
    name: &str,
    private_types: &BTreeSet<String>,
    module_path: &str,
    unit: &ModuleUnit,
    span: SourceSpan,
) -> Result<(), ModuleError> {
    reject_private(name, private_types, module_path, unit, span)
}

pub(super) fn reject_private(
    name: &str,
    private_names: &BTreeSet<String>,
    module_path: &str,
    unit: &ModuleUnit,
    span: SourceSpan,
) -> Result<(), ModuleError> {
    if private_names.contains(name) {
        return Err(super::cause::private_access(unit, module_path, name, span));
    }
    Ok(())
}
