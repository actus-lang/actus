//! Ambiguous unqualified names (ADR-0141).
//!
//! A verb, a constant, a struct, an enum or a pack is an action, a value or a type
//! that a module offers. An unqualified spelling that two offers can answer does
//! not say which one it means, so the use is rejected and names both. Declarations
//! written as `extern "C"` are the exception: one C symbol is one declaration.
//! Roles are offers like types (REQ-MOD-0013).

use std::collections::BTreeSet;

use crate::ast::{ImportDecl, Program, TopLevelDecl};

use super::super::types::{ModuleError, OutOfScopeReference, ScopeViolation};
use super::super::unit::ModuleUnit;
use super::super::validation::export_identity;
use super::references::program_references;

/// The name that `declaration` offers: the one of a verb, a constant, a struct, an enum, a pack or a
/// role written in Actus, which an unqualified use of the name could mean.
/// REQ-MOD-0007, REQ-MOD-0012: types are offers like verbs and constants.
fn offered_name(declaration: &TopLevelDecl) -> Option<String> {
    if matches!(declaration, TopLevelDecl::ExternalVerb(verb) if verb.intrinsic().is_none()) {
        return None;
    }
    let (kind, name) = export_identity(declaration)?;
    matches!(kind, "verb" | "const" | "struct" | "enum" | "pack" | "role").then_some(name)
}

/// Whether one of `declarations` offers `name`.
pub(super) fn offers<'a>(
    mut declarations: impl Iterator<Item = &'a TopLevelDecl>,
    name: &str,
) -> bool {
    declarations.any(|declaration| offered_name(declaration).is_some_and(|found| found == name))
}

/// Whether the unit holding `module_path` offers `name` through its exports.
pub(super) fn unit_offers(units: &[ModuleUnit], module_path: &str, name: &str) -> bool {
    units.iter().find(|unit| unit.identity().module_path() == module_path).is_some_and(|unit| {
        unit.exports().symbols.iter().any(|symbol| symbol.name == name)
            && offers(unit.implementation().declarations.iter(), name)
    })
}

/// REQ-MOD-0007: the unqualified spellings of the program that two offers can
/// answer. The program's own verbs and constants and the exports of the units
/// it imports with `open` or a selection are the offers. Reported at the
/// spelling, naming every candidate.
pub(crate) fn validate_root_ambiguity(
    program: &Program,
    units: &[ModuleUnit],
) -> Result<(), ModuleError> {
    let imports = program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Import(import) => Some(import),
            _ => None,
        })
        .collect::<Vec<_>>();
    let own = program.declarations.iter().filter_map(offered_name).collect::<BTreeSet<_>>();
    for reference in program_references(program) {
        if reference.path.contains("::") {
            continue;
        }
        let name = reference.path.as_str();
        let mut candidates = imports
            .iter()
            .filter(|import| supplies(import, name) && unit_offers(units, &import.path, name))
            .map(|import| import.path.clone())
            .collect::<Vec<_>>();
        candidates.dedup();
        if own.contains(name) {
            candidates.insert(0, "<root>".to_owned());
        }
        if candidates.len() > 1 {
            return Err(ModuleError::OutOfScopeReference(Box::new(OutOfScopeReference {
                module: "<root>".to_owned(),
                symbol: reference.path.clone(),
                reason: ScopeViolation::AmbiguousName { candidates },
                path: std::path::PathBuf::new(),
                span: reference.span,
            })));
        }
    }
    Ok(())
}

fn supplies(import: &ImportDecl, name: &str) -> bool {
    import.is_open || import.selected.iter().any(|item| item == name)
}

#[cfg(test)]
mod tests {
    use super::offers;

    fn declarations(source: &str) -> Vec<crate::ast::TopLevelDecl> {
        let (tokens, errors) = crate::lexer::scan(source);
        assert!(errors.is_empty(), "{errors:?}");
        crate::parser::parse(tokens).expect("fixture parses").declarations
    }

    /// REQ-MOD-0007, REQ-MOD-0012
    #[test]
    fn verbs_constants_and_types_written_in_actus_are_offers() {
        let program = declarations(
            "open verb size() -> Int { return 1; } open const LIMIT: Int = 1; \
             open struct Header { length: Int, } open enum Kind { A, } \
             open role Speaker { verb speak(abs self: Self) -> Int; } \
             unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
        );
        assert!(offers(program.iter(), "size"));
        assert!(offers(program.iter(), "LIMIT"));
        assert!(offers(program.iter(), "Header"));
        assert!(offers(program.iter(), "Kind"));
        assert!(offers(program.iter(), "Speaker"));
        assert!(!offers(program.iter(), "shared_bridge"), "one C symbol is one declaration");
        assert!(!offers(program.iter(), "missing"));
    }
}
