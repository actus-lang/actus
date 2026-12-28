//! Unit tests of generic specialization.

use super::instances::Instances;
use super::verbs::{specialize_external_verb, specialize_program};
use crate::ast::{TopLevelDecl, TypeIdentity, TypeName};
use crate::semantic::{CallableId, JudgedBodies};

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
        verb identity[T](dat item: T) -> T { return item; }
    "#;
    let source = format!("{source} verb main() -> Int {{ return identity(item: 1); }}");
    let specialized = instances_of(&source);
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
    let item = [fixture_type("Item", Some(crate::ast::Role::Abs), 4)];

    let identity = TypeIdentity::from_verb_application("Result", &item);

    assert_eq!(identity.verb_key(), "Result[Item]");
    assert_eq!(super::type_names::canonical_type_name(&item[0]), "abs Item");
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
    let given = [fixture_type("Int", None, 0)];

    let specialized = specialize_external_verb(&imported, &given).expect("specialize");

    assert_eq!(specialized.native_symbol.as_deref(), Some("pick%Int"));
    assert_eq!(specialized.provider_namespace.as_deref(), Some("actus_mod_4_math"));
}

/// The instances of `source`, as the build makes them: the program that holds them in place
/// of its generic verbs, analysed as an accepted program.
fn instances_of(source: &str) -> crate::ast::Program {
    judged_instances(source).0
}

/// [`instances_of`] with what the bodies of `source` name.
fn judged_instances(source: &str) -> (crate::ast::Program, JudgedBodies) {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the fixture parses");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    let program = crate::codegen::normalize_program(&program);
    let analysis = crate::semantic::analyze_resolved(&program).expect("the fixture is accepted");
    let units = [(program.clone(), analysis.judged_bodies(&program))];
    let (instances, [(_, bodies)]) = (Instances::of(&units), units);
    let made = specialize_program(&program, &instances, &analysis.model.written_verbs, &bodies);
    (made.expect("specialization"), bodies)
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

/// `Mid.Three(x)` in a verb over `Mid[T] { Three(Void, T) }`
/// stands for the second slot, also in the instance for `Void`, where no slot holds something.
/// REQ-CG-0057, REQ-CG-0096
#[test]
fn an_instance_keeps_the_slot_that_its_verb_writes_for() {
    let made = accepted(&judged_instances(MIDDLE));
    for name in ["again%Void", "again%Int"] {
        let instance = made.program().owners().find(|owner| owner.name == name);
        let instance = instance.expect("the instance exists");
        let recorded = made.resolutions().body(instance.id).expect("the instance was judged");
        let slots = instance.node_ids.given().filter_map(|node| recorded.slots_of(node));
        let mut slots = slots.collect::<Vec<_>>();
        slots.sort();
        // The pattern and the constructor of `Three`, and those of `Nil`.
        assert_eq!(slots, [&[][..], &[], &[1], &[1]], "{name}");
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

/// The analysis of the instances `program`, whose bodies name what `bodies` holds: the gate of
/// the records stops it at a fault (REQ-CG-0054).
fn accepted((program, bodies): &(crate::ast::Program, JudgedBodies)) -> crate::semantic::Analysis {
    crate::semantic::analyze_accepted(program, bodies).expect("the instances are accepted")
}

/// REQ-CG-0054, REQ-CG-0057
#[test]
fn the_listed_nodes_of_an_instance_may_hand_over_nothing() {
    assert_eq!(accepted(&judged_instances(MIDDLE)).type_faults(), []);
}

/// The exemption is decided node by node: the instance for `Void` stops the gate at a node
/// that hands over nothing and that it does not list. So does every other owner.
/// REQ-CG-0054, REQ-CG-0057
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "again%Void: ValueExpected")]
fn a_node_that_an_instance_does_not_list_stops_the_gate() {
    let mut unlisted = judged_instances(MIDDLE);
    for declaration in &mut unlisted.0.declarations {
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
