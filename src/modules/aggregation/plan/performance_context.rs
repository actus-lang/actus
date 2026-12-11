use std::collections::BTreeSet;

use crate::ast::{Program, TopLevelDecl};

/// The program of a unit together with what the root declares that the unit's
/// own verbs can meet, in a generic verb that the root gives one of its types:
/// the types of the root, its roles and the methods that its types perform.
/// The bodies of the root are not the unit's: its verbs are left out and its
/// methods are declared as ones of another module, so every call is resolved
/// in the module that writes it (REQ-MOD-0026).
pub(crate) fn program_with_performance_context(program: &Program, context: &Program) -> Program {
    let mut declarations = program.declarations.clone();
    let imports = context.declarations.iter().filter(|one| matches!(one, TopLevelDecl::Import(_)));
    declarations.extend(imports.cloned());
    let mut known: BTreeSet<String> =
        declarations.iter().filter_map(context_declaration_identity).collect();
    for declaration in &context.declarations {
        let Some(identity) = context_declaration_identity(declaration) else { continue };
        if !known.insert(identity) {
            continue;
        }
        let mut declaration = declaration.clone();
        if let TopLevelDecl::Perform(perform) = &mut declaration {
            perform.module_import = true;
        }
        declarations.push(declaration);
    }
    Program { file_metadata: program.file_metadata.clone(), declarations }
}

/// The name under which the program of a unit knows `declaration`; `None` for one that only its
/// own module uses.
fn context_declaration_identity(declaration: &TopLevelDecl) -> Option<String> {
    let (kind, name) = match declaration {
        TopLevelDecl::Constant(value) => ("constant", value.name.clone()),
        TopLevelDecl::Struct(value) => ("struct", value.name.clone()),
        TopLevelDecl::Pack(value) => ("pack", value.name.clone()),
        TopLevelDecl::Serialize(value) => ("serialize", value.name.clone()),
        TopLevelDecl::Enum(value) => ("enum", value.name.clone()),
        TopLevelDecl::Role(value) => ("role", value.name.clone()),
        TopLevelDecl::Perform(value) => {
            return Some(format!("perform:{}:{}", value.role_name, value.target.spelling_key()));
        }
        TopLevelDecl::Verb(_)
        | TopLevelDecl::ExternalVerb(_)
        | TopLevelDecl::OpenSibling(_)
        | TopLevelDecl::Import(_) => return None,
    };
    Some(format!("{kind}:{name}"))
}

#[cfg(test)]
mod tests {
    use super::program_with_performance_context;
    use crate::ast::TopLevelDecl;
    use crate::lexer::scan;
    use crate::parser::parse;

    /// The verbs of the root are not the unit's, whether the unit has one of the same name or
    /// not, and a method that a type of the root performs is declared without its body.
    ///
    /// REQ-MOD-0026, BUG-0195, REQ-MOD-0008
    #[test]
    fn the_verbs_of_the_root_are_left_out() {
        let unit = parse(scan("verb make() -> Int { return 7; }\n").0).expect("unit parses");
        let root = parse(
            scan("verb make() -> Int { return 3; }\nverb main() -> Int { return make(); }\nstruct Root { value: Int, }\nperform Run for Root { verb run(abs self: Root) -> Int { return make(); } }\n").0,
        )
        .expect("root parses");

        let contextual = program_with_performance_context(&unit, &root);

        assert_eq!(contextual.declarations.len(), 3);
        assert_eq!(contextual.declarations[0], unit.declarations[0]);
        assert_eq!(contextual.declarations[1], root.declarations[2]);
        let TopLevelDecl::Perform(perform) = &contextual.declarations[2] else {
            panic!("{:?}", contextual.declarations[2])
        };
        assert!(perform.module_import);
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
