//! What every unit of a plan knows of the performances of all of them (REQ-MOD-0027) and of the
//! types that an instance of its generic verbs is made for (REQ-MOD-0028).

use std::collections::BTreeSet;

use crate::ast::{
    DeclarationId, DeclarationIdentity, PerformDecl, Program, TopLevelDecl, TypeName,
};

use super::super::identity::ModuleNamespace;
use super::super::registry::declared_identity;
use super::compilation::ModuleCompilationPlan;

/// Every performance that the program and the modules of `plan` make, as a unit that did not
/// write it holds it: its methods are the ones of the module that declares it, so their bodies
/// are not analyzed and not built again.
pub(in crate::modules::aggregation) fn declared_performances(
    plan: &ModuleCompilationPlan,
) -> Vec<PerformDecl> {
    let root = ModuleNamespace::root();
    let own = plan.caller.declarations.iter().filter_map(own_performance);
    let mut performances = own.map(|perform| provided(perform, &root)).collect::<Vec<_>>();
    for unit in &plan.units {
        let declarations = unit.implementation().declarations.iter();
        let made = declarations.filter_map(own_performance);
        performances.extend(made.map(|perform| provided(perform, unit.identity().namespace())));
    }
    performances
}

fn own_performance(declaration: &TopLevelDecl) -> Option<&PerformDecl> {
    match declaration {
        TopLevelDecl::Perform(perform) if !perform.module_import => Some(perform),
        _ => None,
    }
}

fn provided(perform: &PerformDecl, namespace: &ModuleNamespace) -> PerformDecl {
    PerformDecl {
        module_import: true,
        module_import_namespace: Some(namespace.symbol_prefix().to_owned()),
        provider_module: Some(namespace.module_path().to_owned()),
        ..perform.clone()
    }
}

/// REQ-MOD-0027, REQ-CLEAN-0087: a performance is an action of its participant, so a program
/// that knows the role and the type knows that the one performs the other, whichever module
/// wrote it, with `open` or without. `program` gets every performance of `performances` that it
/// does not hold yet and whose role and type it knows.
pub(in crate::modules::aggregation) fn append_known_performances(
    program: &mut Program,
    performances: &[PerformDecl],
) {
    let types = program.declarations.iter().filter_map(declared_identity).collect::<BTreeSet<_>>();
    let mut held = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Perform(perform) => Some(performance_key(perform)),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    for perform in performances {
        let mut named = perform.role_type.iter().chain([&perform.target]);
        if named.all(|name| is_known(name, &types)) && held.insert(performance_key(perform)) {
            program.declarations.push(TopLevelDecl::Perform(perform.clone()));
        }
    }
}

/// Whether a program that declares `types` knows the type or the role `name`.
fn is_known(name: &TypeName, types: &BTreeSet<DeclarationId>) -> bool {
    let declared = name
        .resolved
        .filter(|identity| matches!(identity.identity(), DeclarationIdentity::Declaration(_)));
    declared.is_none_or(|identity| types.contains(&identity))
        && name.arguments.iter().all(|argument| is_known(argument, types))
}

/// A performance by what it is: the module and the place that write it, its role and its type.
fn performance_key(perform: &PerformDecl) -> (String, String, usize) {
    let role =
        perform.role_type.as_ref().map_or_else(|| "Drop".to_owned(), TypeName::canonical_key);
    (role, perform.target.canonical_key(), perform.span.start)
}
