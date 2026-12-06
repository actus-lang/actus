//! Unit tests of generic specialization.

use super::verbs::{specialize_external_verb, specialize_program};
use crate::ast::{TopLevelDecl, TypeIdentity, TypeName};
use crate::semantic::GenericInstance;
use std::collections::HashMap;

fn fixture_type(name: &str, role: Option<crate::ast::Role>, end: usize) -> TypeName {
    TypeName::unresolved(name, Vec::new(), role, crate::lexer::SourceSpan::new(0, end))
}

#[test]
fn generic_specialization_preserves_structured_contracts() {
    let source = r#"
        """
        contract:
        purpose:
            Preserve this description after specialization.
        ownership:
            The caller keeps the input owner.
        """
        verb identity[T](abs item: T) -> T { return item; }
    "#;
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = crate::parser::parse(tokens).expect("generic contract should parse");
    let instance = GenericInstance {
        name: "identity".to_owned(),
        arguments: vec![fixture_type("Int", None, 0)],
        identity: TypeIdentity::from_verb_application("identity", &[fixture_type("Int", None, 0)]),
        canonical_key: "identity[Int]".to_owned(),
        caller: None,
        call_span: crate::lexer::SourceSpan::new(0, 0),
        verb: None,
        caller_verb: None,
    };
    let specialized = specialize_program(&program, &[instance]).expect("specialization");
    let TopLevelDecl::Verb(verb) = &specialized.declarations[0] else {
        panic!("expected specialized verb")
    };
    assert_eq!(verb.name, "identity__Int");
    assert_eq!(
        verb.contract
            .as_ref()
            .and_then(|contract| contract.sections.first())
            .map(|section| section.text.as_str()),
        Some("Preserve this description after specialization.")
    );
}

#[test]
fn specialization_trace_separates_structural_and_abi_identity() {
    let instance = GenericInstance {
        name: "Result".to_owned(),
        arguments: vec![fixture_type("Item", Some(crate::ast::Role::Abs), 4)],
        identity: TypeIdentity::from_verb_application(
            "Result",
            &[fixture_type("Item", Some(crate::ast::Role::Abs), 4)],
        ),
        canonical_key: "Result[abs Item]".to_owned(),
        caller: None,
        call_span: crate::lexer::SourceSpan::new(0, 4),
        verb: None,
        caller_verb: None,
    };

    assert_eq!(instance.identity().verb_key(), "Result[Item]");
    assert_eq!(instance.canonical_key, "Result[abs Item]");
}

/// REQ-CG-0017
#[test]
fn an_imported_specialization_is_named_by_its_verb_not_by_the_call_spelling() {
    let (tokens, errors) =
        crate::lexer::scan("unsafe extern \"C\" verb pick[T](abs item: T) -> T;");
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = crate::parser::parse(tokens).expect("generic extern should parse");
    let TopLevelDecl::ExternalVerb(declared) = &program.declarations[0] else {
        panic!("expected an external verb")
    };
    let mut imported = declared.clone();
    imported.module_import = true;
    imported.name = "math::pick".to_owned();
    imported.provider_namespace = Some("actus_mod_4_math".to_owned());
    let instance = GenericInstance {
        name: "other_alias::renamed".to_owned(),
        arguments: vec![fixture_type("Int", None, 0)],
        identity: TypeIdentity::from_verb_application("renamed", &[fixture_type("Int", None, 0)]),
        canonical_key: "renamed[Int]".to_owned(),
        caller: None,
        call_span: crate::lexer::SourceSpan::new(0, 0),
        verb: None,
        caller_verb: None,
    };

    let specialized =
        specialize_external_verb(&imported, &instance, &[], &HashMap::new()).expect("specialize");

    assert_eq!(specialized.native_symbol.as_deref(), Some("pick__Int"));
    assert_eq!(specialized.provider_namespace.as_deref(), Some("actus_mod_4_math"));
}
