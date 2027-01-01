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

/// The text of the MIRA body of each callable of `source` that `names` names, with the instances in
/// place of the generic verbs.
fn bodies_of_instances(names: &[&str], source: &str) -> String {
    let made = accepted(&judged_instances(source));
    crate::mira::assert_bodies_hold(&made);
    let bodies = crate::mira::bodies_of(&made).into_iter().map(|(_, body)| body.expect("a body"));
    let named = bodies.filter(|body| names.contains(&body.name.as_str()));
    named.map(|body| body.to_string()).collect()
}

/// A participant of the type `Void` is a value without bytes: an instance binds it and hands it on,
/// reads nothing of the subject for it, stores nothing of it, and the caller makes the value that
/// the callee hands over.
/// REQ-CG-0057, REQ-CG-0105, REQ-CG-0114
#[test]
fn an_instance_has_a_value_without_bytes_for_each_participant_of_void() {
    let source = r#"
verb same[T](dat x: T) -> T { return x; }
verb kept[T](dat o: Option[T]) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = same[T](x: dat v); Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb told(erg o: Option[Void]) -> Int { return case o { Option.Some() => 1, Option.None => 0, }; }
verb main() -> Int { return told(o: kept[Void](o: dat Option[Void].Some())); }
"#;
    assert_eq!(
        bodies_of_instances(&["same%Void", "kept%Void"], source),
        r#"
body same%Void
    _0: parameter x, Void
    _1: temporary, Void
block 0:
    storage _1
    _1 = _0
    no storage _1    # of the end of a scope
    return
body kept%Void
    _0: result, erg Option[Void]
    _1: parameter o, dat Option[Void]
    _2: binding v, Void
    _3: binding w, Void
block 0:
    case _1, variant 0 go to block 1, variant 1 go to block 2    # of a choice
block 1:
    storage _2
    _2 = nothing: Void
    storage _3
    call <root>::same[Void](_2), go to block 3
block 2:
    _0 = Option[Void] variant 1()
    return
block 3:
    _3 = nothing: Void
    _0 = Option[Void] variant 0()
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#
        .trim_start()
    );
}

/// A `?` that takes a value without bytes out of an outcome reads nothing of it.
/// REQ-CG-0057, REQ-CG-0111
#[test]
fn a_try_in_an_instance_makes_the_value_without_bytes() {
    let source = r#"
verb tried[T](dat r: Result[T, Int], erg n: Int) -> Result[T, Int] {
    erg x = r?;
    return Result[T, Int].Ok(if n == 1 { x } else { x });
}
verb told(erg r: Result[Void, Int]) -> Int { return case r { Result.Ok() => 1, Result.Err(n) => n, }; }
verb main() -> Int { return told(r: tried[Void](r: dat Result[Void, Int].Ok(), n: 1)); }
"#;
    assert_eq!(
        bodies_of_instances(&["tried%Void"], source),
        r#"
body tried%Void
    _0: result, erg Result[Void, Int]
    _1: parameter r, dat Result[Void, Int]
    _2: parameter n, Int
    _3: binding x, Void
    _4: temporary, erg Result[Void, Int]
    _5: temporary, Void
    _6: temporary, Void
    _7: temporary, Bool
block 0:
    storage _3
    storage _4
    _4 = hand over _1
    case _4, variant 0 go to block 1, variant 1 go to block 2    # of `?`
block 1:
    storage _5
    _5 = nothing: Void
    _3 = _5
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    storage _6
    storage _7
    _7 = _2 == 1: Int
    if _7 go to block 3, otherwise block 4    # of a choice
block 2:
    _0 = Result[Void, Int] variant 1(0: _4.(variant 1, slot 0))    # of `?`
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    return    # of `?`
block 3:
    _6 = _3
    go to block 5    # of a choice
block 4:
    _6 = _3
    go to block 5    # of a choice
block 5:
    no storage _7    # of the end of a scope
    _0 = Result[Void, Int] variant 0()
    no storage _6    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#
        .trim_start()
    );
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
