//! Unit tests of generic specialization.

use super::verbs::{specialize_external_verb, specialize_program};
use crate::ast::{TopLevelDecl, TypeIdentity, TypeName};
use crate::semantic::CallableId;
use crate::semantic::GenericInstance;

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
    let mut program = crate::parser::parse(tokens).expect("generic contract should parse");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    let TopLevelDecl::Verb(generic) = &program.declarations[0] else {
        panic!("expected the generic verb")
    };
    let instance = GenericInstance {
        name: "identity".to_owned(),
        arguments: vec![fixture_type("Int", None, 0)],
        identity: TypeIdentity::from_verb_application("identity", &[fixture_type("Int", None, 0)]),
        canonical_key: "identity[Int]".to_owned(),
        caller: None,
        call_span: crate::lexer::SourceSpan::new(0, 0),
        verb: generic.identity,
        caller_verb: None,
    };
    let specialized = specialize_program(&program, &[instance], &[]).expect("specialization");
    let TopLevelDecl::Verb(verb) = &specialized.declarations[0] else {
        panic!("expected specialized verb")
    };
    assert_eq!(verb.name, "identity%Int");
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

    let specialized = specialize_external_verb(&imported, &instance).expect("specialize");

    assert_eq!(specialized.native_symbol.as_deref(), Some("pick%Int"));
    assert_eq!(specialized.provider_namespace.as_deref(), Some("actus_mod_4_math"));
}

/// The instances of `source`, as the build makes them: the program that holds them in place
/// of its generic verbs, analysed as an accepted program.
fn instances_of(source: &str) -> crate::ast::Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the fixture parses");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    let program = crate::codegen::normalize_program(&program);
    let model = crate::semantic::analyze_resolved(&program).expect("the fixture is accepted").model;
    let instances = super::instances::expand_generic_instances(&program, &model.generic_instances)
        .expect("the instances expand");
    specialize_program(&program, &instances, &model.written_verbs).expect("specialization")
}

fn instance<'a>(program: &'a crate::ast::Program, name: &str) -> &'a crate::ast::VerbDecl {
    let verbs = program.declarations.iter().filter_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) => Some(verb),
        _ => None,
    });
    verbs.into_iter().find(|verb| verb.name == name).expect("the instance exists")
}

const MIDDLE: &str = "
enum Mid[T] { Three(Void, T), Nil, }
verb again[T](dat m: Mid[T]) -> Mid[T] {
    return case dat m { Mid.Three(x) => Mid[T].Three(x), Mid.Nil => Mid[T].Nil, };
}
verb main() -> Int {
    erg a = again[Void](m: dat Mid[Void].Three());
    erg b = again[Int](m: dat Mid[Int].Three(4));
    return 0;
}
";

/// The names that the constructors and the patterns of `verb` write for their slots.
fn written_names(verb: &crate::ast::VerbDecl) -> Vec<String> {
    let mut names = Vec::new();
    let owner = crate::ast::Program {
        file_metadata: Vec::new(),
        declarations: vec![TopLevelDecl::Verb(verb.clone())],
    };
    for owner in owner.owners() {
        owner.for_each_node(|node| match node {
            crate::ast::Node::Expression(crate::ast::Expr::Constructor { arguments, .. }) => {
                names.extend(arguments.iter().map(|argument| format!("{:?}", argument.name)));
            }
            crate::ast::Node::Pattern(crate::ast::Pattern::Variant { payload, .. }) => {
                names.push(match payload {
                    crate::ast::VariantPayload::Named(items) => {
                        format!("named {:?}", items.iter().map(|i| &i.name).collect::<Vec<_>>())
                    }
                    other => format!("{other:?}"),
                });
            }
            _ => {}
        });
    }
    names
}

/// `Mid.Three(x)` in a verb over `Mid[T] { Three(Void, T) }`
/// stands for the second slot, also in the instance for `Void`, where no slot holds something.
/// REQ-CG-0057
#[test]
fn an_instance_names_the_slot_that_its_verb_writes_for() {
    let program = instances_of(MIDDLE);
    for name in ["again%Void", "again%Int"] {
        let names = written_names(instance(&program, name));
        assert_eq!(names, ["named [\"1\"]", "Some(\"1\")", "Unit"], "{name}");
    }
}

/// REQ-CG-0054, REQ-CG-0057
#[test]
fn an_instance_keeps_the_nodes_of_a_type_parameter_that_it_gives_void() {
    let program = instances_of(MIDDLE);
    let void = instance(&program, "again%Void").instance.as_ref().expect("an instance");
    let int = instance(&program, "again%Int").instance.as_ref().expect("an instance");
    // The binding `x` of the pattern and the read of `x` in the constructor.
    assert_eq!(void.void_values.len(), 2);
    assert!(int.void_values.is_empty());
    assert!(instance(&program, "main").instance.is_none());
}

/// The records of `program`, analysed as an accepted program: the gate of the records stops
/// the analysis at a fault (REQ-CG-0054).
fn accepted(program: &crate::ast::Program) -> Vec<crate::semantic::TypeFault> {
    let decisions = crate::semantic::ReceiverDecisions::default();
    crate::semantic::analyze_accepted(program, &decisions)
        .expect("the instances are accepted")
        .type_faults()
}

/// REQ-CG-0054, REQ-CG-0057
#[test]
fn the_listed_nodes_of_an_instance_may_hand_over_nothing() {
    assert_eq!(accepted(&instances_of(MIDDLE)), []);
}

/// The exemption is decided node by node: the instance for `Void` stops the gate at a node
/// that hands over nothing and that it does not list. So does every other owner.
/// REQ-CG-0054, REQ-CG-0057
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "again%Void: ValueExpected")]
fn a_node_that_an_instance_does_not_list_stops_the_gate() {
    let mut unlisted = instances_of(MIDDLE);
    for declaration in &mut unlisted.declarations {
        if let TopLevelDecl::Verb(verb) = declaration {
            verb.instance.iter_mut().for_each(|instance| instance.void_values.clear());
        }
    }
    accepted(&unlisted);
}

/// An instance is the verb that it is made from, with its type arguments.
/// REQ-CG-0089
#[test]
fn an_instance_is_its_verb_with_its_type_arguments() {
    let made = instances_of(
        "verb pick[T](dat a: T, dat b: T) -> T { return b; } \
         verb main() -> Int { erg a = pick(a: Buffer[0], b: Buffer[0]); \
         return pick(a: 1, b: 2) + pick(a: 3, b: 4); }",
    );
    let given = |verb: &crate::ast::VerbDecl| {
        let id = CallableId::of_verb(verb.identity, verb.instance.as_ref());
        let Some(CallableId::Verb { verb, type_arguments }) = id else { panic!("a verb") };
        let (_, _, name) = verb.declaration_parts().expect("a verb is a declaration");
        let given = type_arguments.iter().map(|held| held.ty.canonical_key().to_string());
        (name.to_owned(), given.collect::<Vec<_>>())
    };
    let verbs = made.declarations.iter().filter_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) => Some(given(verb)),
        _ => None,
    });
    let mut verbs = verbs.collect::<Vec<_>>();
    verbs.sort();
    let named = |name: &str, given: &[&str]| {
        (name.to_owned(), given.iter().map(|&given| given.to_owned()).collect::<Vec<_>>())
    };
    let expected =
        [named("main", &[]), named("pick", &["builtin::Buffer"]), named("pick", &["builtin::Int"])];
    assert_eq!(verbs, expected);
}
