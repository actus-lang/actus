//! The native names of the instances of a generic verb (ADR-0108).

use super::instances::Instances;
use super::verbs::specialized_local_name;

/// The symbol bindings `(unit prefix, source name, symbol)` of the instances of
/// the verb `name` that `program` (the unit with symbol prefix `namespace`)
/// declares. An instance belongs to the verb by identity, and its source name is
/// built from the verb's own name and the types it is given, never from the
/// spelling of the call that reached it.
///
/// REQ-CG-0017
pub(crate) fn specialized_symbol_bindings(
    namespace: &str,
    program: &crate::ast::Program,
    name: &str,
    instances: &Instances,
) -> Result<Vec<(String, String, String)>, crate::codegen::SymbolError> {
    let identity = program.declarations.iter().find_map(|declaration| match declaration {
        crate::ast::TopLevelDecl::Verb(verb) if verb.name == name => verb.identity,
        _ => None,
    });
    instances
        .of_verb(identity)
        .iter()
        .map(|given| {
            let source = specialized_local_name(name, &instances.spelled(given));
            let symbol = crate::codegen::SymbolIdentity::new(
                namespace,
                crate::codegen::SymbolKind::Verb,
                &source,
            )?;
            Ok((namespace.to_owned(), source, symbol.as_str().to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Instances;
    use crate::ast::{DeclarationId, DeclarationIdentity, Program, TopLevelDecl};

    /// The bindings of the instances of the verb `wrap` that `program` declares, in a build whose
    /// only call of a generic verb is `wrap(a: 1)`, a call of the standalone `wrap`.
    fn bindings(program: impl FnOnce(&Program) -> Program) -> Vec<(String, String, String)> {
        let source = "verb wrap[T](dat a: T) -> T { return a; } \
                      verb main() -> Int { return wrap(a: 1); }";
        let (tokens, errors) = crate::lexer::scan(source);
        assert!(errors.is_empty());
        let mut calling = crate::parser::parse(tokens).expect("fixture parses");
        crate::modules::DeclarationRegistry::resolve_standalone(&mut calling);
        let calling = crate::codegen::normalize_program(&calling);
        let analysis = crate::semantic::analyze_resolved(&calling).expect("fixture is accepted");
        let bodies = analysis.judged_bodies(&calling);
        let program = program(&calling);
        let instances = Instances::of(&[(calling, bodies)]);
        super::specialized_symbol_bindings("actus_mod_5_alpha", &program, "wrap", &instances)
            .expect("symbols are valid")
    }

    /// REQ-CG-0017
    #[test]
    fn specialized_bindings_are_named_by_the_verb_and_not_by_the_spelling_of_the_call() {
        assert_eq!(
            bindings(Program::clone),
            [(
                "actus_mod_5_alpha".to_owned(),
                "wrap%Int".to_owned(),
                "actus_mod_5_alpha__verb_wrap_25Int".to_owned()
            )]
        );
    }

    /// Two verbs spelled `wrap` in different modules are different verbs: a unit has no instance
    /// of its own `wrap` where another module's is called.
    /// REQ-CG-0017, REQ-CG-0089
    #[test]
    fn instances_match_verbs_by_identity_not_spelling() {
        let another = |calling: &Program| {
            let mut program = calling.clone();
            for declaration in &mut program.declarations {
                if let TopLevelDecl::Verb(verb) = declaration {
                    let name = format!("beta::{}", verb.name);
                    verb.identity =
                        Some(DeclarationId::intern(DeclarationIdentity::Builtin { name }));
                }
            }
            program
        };
        assert_eq!(bindings(another), []);
    }
}
