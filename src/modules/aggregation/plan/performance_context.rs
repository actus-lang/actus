use std::collections::BTreeSet;

use crate::ast::{Program, TopLevelDecl};

/// The program of a unit together with the declarations of the root that the unit's
/// analysis needs. A root verb whose name the unit holds as well is another verb: the
/// unit's one answers the name, so the root's verb is left out, and so is every root
/// declaration that calls a name left out, because it would bind to the unit's verb
/// (BUG-0195, REQ-MOD-0008).
pub(crate) fn program_with_performance_context(program: &Program, context: &Program) -> Program {
    let mut declarations = program.declarations.clone();
    declarations.extend(
        context
            .declarations
            .iter()
            .filter(|declaration| matches!(declaration, TopLevelDecl::Import(_)))
            .cloned(),
    );
    let mut known: BTreeSet<String> =
        declarations.iter().filter_map(context_declaration_identity).collect();
    let mut left_out = BTreeSet::new();
    let mut added = Vec::new();
    for declaration in &context.declarations {
        let Some(identity) = context_declaration_identity(declaration) else { continue };
        if known.insert(identity) {
            added.push(declaration);
        } else if let TopLevelDecl::Verb(verb) = declaration {
            left_out.insert(verb.name.clone());
        }
    }
    drop_callers_of(&mut added, &mut left_out);
    declarations.extend(added.into_iter().cloned());
    Program { file_metadata: program.file_metadata.clone(), declarations }
}

/// Removes from `added` every verb and performance that calls a name of `left_out`,
/// and adds the name of a removed verb, until no more is removed.
fn drop_callers_of(added: &mut Vec<&TopLevelDecl>, left_out: &mut BTreeSet<String>) {
    while !left_out.is_empty() {
        let before = added.len();
        added.retain(|declaration| {
            let calls = matches!(declaration, TopLevelDecl::Verb(_) | TopLevelDecl::Perform(_))
                && calls_any(declaration, left_out);
            if calls && let TopLevelDecl::Verb(verb) = declaration {
                left_out.insert(verb.name.clone());
            }
            !calls
        });
        if added.len() == before {
            return;
        }
    }
}

/// Whether the body of `declaration` calls one of `names`, by the call walk of the
/// recursion checks.
fn calls_any(declaration: &TopLevelDecl, names: &BTreeSet<String>) -> bool {
    let alone = Program { file_metadata: Vec::new(), declarations: vec![declaration.clone()] };
    crate::semantic::called_names(&alone).iter().any(|callee| names.contains(callee))
}

fn context_declaration_identity(declaration: &TopLevelDecl) -> Option<String> {
    let (kind, name) = match declaration {
        TopLevelDecl::Constant(value) => ("constant", value.name.clone()),
        TopLevelDecl::Verb(value) => ("verb", value.name.clone()),
        TopLevelDecl::ExternalVerb(value) => ("verb", value.name.clone()),
        TopLevelDecl::Struct(value) => ("struct", value.name.clone()),
        TopLevelDecl::Pack(value) => ("pack", value.name.clone()),
        TopLevelDecl::Serialize(value) => ("serialize", value.name.clone()),
        TopLevelDecl::Enum(value) => ("enum", value.name.clone()),
        TopLevelDecl::Role(value) => ("role", value.name.clone()),
        TopLevelDecl::Perform(value) => {
            return Some(format!("perform:{}:{}", value.role_name, value.target.spelling_key()));
        }
        TopLevelDecl::OpenSibling(_) | TopLevelDecl::Import(_) => return None,
    };
    Some(format!("{kind}:{name}"))
}

#[cfg(test)]
mod tests {
    use super::program_with_performance_context;
    use crate::lexer::scan;
    use crate::parser::parse;

    /// BUG-0195, REQ-MOD-0008
    ///
    /// A root verb whose name the unit holds is left out, and so is the root verb
    /// that calls it, which would otherwise be analyzed against the unit's verb.
    #[test]
    fn root_verbs_that_need_a_name_the_unit_holds_are_left_out() {
        let unit = parse(scan("verb make() -> Int { return 7; }\n").0).expect("unit parses");
        let root = parse(
            scan("verb make() -> Int { return 3; }\nverb main() -> Int { return make(); }\nstruct Root { value: Int, }\n").0,
        )
        .expect("root parses");

        let contextual = program_with_performance_context(&unit, &root);

        assert_eq!(contextual.declarations.len(), 2);
        assert_eq!(contextual.declarations[0], unit.declarations[0]);
        assert_eq!(contextual.declarations[1], root.declarations[2]);
    }

    #[test]
    fn contextual_program_matches_two_unit_plan_context() {
        let unit = parse(scan("verb unit() -> Int { return 1; }\n").0).expect("unit parses");
        let root = parse(scan("struct Root { value: Int, }\n").0).expect("root parses");

        let contextual = program_with_performance_context(&unit, &root);

        assert_eq!(contextual.declarations.len(), unit.declarations.len() + 1);
        assert_eq!(contextual.declarations[0], unit.declarations[0]);
        assert_eq!(contextual.declarations[1], root.declarations[0]);
    }
}
