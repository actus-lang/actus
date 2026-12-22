//! Unit tests of the identity of the builtin types (ADR-0148, step M1): a
//! name of the one list of the builtin names is builtin where a program
//! writes it, and the type that a loop binding declares is resolved like
//! every other written type.

use super::DeclarationRegistry;
use crate::ast::{DeclarationIdentity, HeldType, Stmt, TopLevelDecl, TypeName};
use crate::lexer::SourceSpan;

/// The root module `source` of a program of one module, annotated by its registry.
fn annotated_program(source: &str) -> crate::ast::Program {
    let mut program =
        crate::session::parse_source(None, std::path::Path::new("fixture.act"), source)
            .program()
            .expect("the source parses");
    let mut registry = DeclarationRegistry::default();
    registry.register_program("app", super::ROOT_MODULE_PATH, &program);
    registry.annotate_program_headers(super::ROOT_MODULE_PATH, &mut program);
    program
}

/// The type `spelling` as the root module of an empty program resolves it.
fn written(spelling: &str) -> TypeName {
    let mut type_name =
        crate::ast::parse_type_name_key(spelling, SourceSpan::new(3, 9)).expect("a type spelling");
    DeclarationRegistry::default().resolve_type_name(super::ROOT_MODULE_PATH, &mut type_name);
    type_name
}

/// The type of the loop binding of the first statement of the first verb.
fn loop_binding_type(program: &crate::ast::Program) -> &TypeName {
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected a verb") };
    let (Stmt::ForRange { binding, .. } | Stmt::ForArray { binding, .. }) =
        &verb.body.statements[0]
    else {
        panic!("expected a loop")
    };
    binding.written_type.as_ref().expect("the binding declares a type")
}

/// REQ-CG-0049
#[test]
fn a_builtin_name_is_the_same_type_where_it_is_written_and_where_it_is_made() {
    for name in [
        "f32",
        "f64",
        "Void",
        "Map",
        "VolatileWriteAddress",
        "SerializationError",
        "u7",
        "i128",
        "Usize",
        "Int",
        "Buffer",
    ] {
        let made = TypeName::builtin(name, Vec::new(), None, SourceSpan::new(40, 41));
        let written = written(name);

        assert_eq!(
            written.resolved_identity(),
            Some(&DeclarationIdentity::Builtin { name: name.to_owned() }),
            "{name}"
        );
        assert_eq!(written, made, "{name}");
        assert_eq!(HeldType::of(&written), HeldType::of(&made), "{name}");
    }
}

/// REQ-CG-0049
#[test]
fn a_builtin_name_with_type_arguments_is_the_same_type_where_it_is_written() {
    let element = || TypeName::builtin("u8", Vec::new(), None, SourceSpan::new(0, 2));
    for (spelling, name) in [("Region[u8]", "Region"), ("VolatileAddress[u8]", "VolatileAddress")] {
        let made = TypeName::builtin(name, vec![element()], None, SourceSpan::new(40, 41));

        assert_eq!(HeldType::of(&written(spelling)), HeldType::of(&made), "{spelling}");
    }
}

/// REQ-CG-0049
#[test]
fn a_name_that_is_not_in_the_list_and_has_no_declaration_is_unknown() {
    for name in ["Mystery", "u0", "u129", "f16", "Float", "void"] {
        assert_eq!(
            written(name).resolved_identity(),
            Some(&DeclarationIdentity::Unknown { spelling: name.to_owned() }),
            "{name}"
        );
    }
}

/// REQ-CG-0049
#[test]
fn a_declaration_of_the_program_takes_the_name_before_the_list() {
    let program = annotated_program(
        "struct Map { erg size: Int, } verb main(abs table: Map) -> Int { return 0; }",
    );
    let TopLevelDecl::Verb(verb) = &program.declarations[1] else { panic!("expected a verb") };

    assert!(matches!(
        verb.params[0].ty.resolved_identity(),
        Some(DeclarationIdentity::Declaration(_))
    ));
}

/// REQ-CG-0049
#[test]
fn the_type_of_a_loop_binding_is_resolved_to_its_declaration() {
    let range =
        annotated_program("verb main() -> Int { for erg index: u32 in 0u32..3u32 { } return 0; }");
    let array = annotated_program(
        "verb main(abs items: Array[u8, 4]) -> Int { for erg index: u16 in items { } return 0; }",
    );

    assert_eq!(*loop_binding_type(&range), written("u32"));
    assert_eq!(loop_binding_type(&range).span, SourceSpan::new(36, 39));
    assert_eq!(*loop_binding_type(&array), written("u16"));
}

/// REQ-CG-0049
#[test]
fn the_type_of_a_loop_binding_that_no_declaration_has_is_unknown() {
    let program =
        annotated_program("verb main() -> Int { for erg index: Mystery in 0..3 { } return 0; }");

    assert_eq!(
        loop_binding_type(&program).resolved_identity(),
        Some(&DeclarationIdentity::Unknown { spelling: "Mystery".to_owned() })
    );
}
