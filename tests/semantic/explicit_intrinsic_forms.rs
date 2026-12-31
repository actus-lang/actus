//! The explicit forms of the arena and buffer-view intrinsics (ADR-0134,
//! REQ-OWN-0081): `place(arena: ins a, value: v)` and
//! `raw_slice(buffer: abs b, start: s, length: n)`.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

use crate::explicit_receiver_parity::assert_outcome;

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

const NODE: &str = "struct Node { value: Int, } ";

fn with_node(rest: &str) -> String {
    format!("{NODE}{rest}")
}

/// REQ-OWN-0081
#[test]
fn accepts_the_explicit_place_on_a_local_arena() {
    analyze_source(&with_node(
        "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 7, }); return node.value; }",
    ))
    .expect("the explicit place must be accepted");
}

/// REQ-OWN-0081
#[test]
fn the_explicit_place_gives_its_value_the_provenance_of_the_arena() {
    let explicit = analyze_source(&with_node(
        "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; return view.value; }",
    ))
    .expect("explicit place");
    let provenance = |model: &actus::semantic::SemanticModel| {
        let node = model.bindings.iter().position(|binding| binding.name == "node").unwrap();
        let view = model.bindings.iter().position(|binding| binding.name == "view").unwrap();
        (model.arena_provenance.get(&node).copied(), model.arena_provenance.get(&view).copied())
    };
    let (explicit_node, explicit_view) = provenance(&explicit);
    assert!(explicit_node.is_some());
    assert_eq!(explicit_node, explicit_view);
}

/// REQ-OWN-0081
#[test]
fn accepts_the_explicit_place_through_a_holder_field() {
    analyze_source(&with_node(
        "struct Pool { erg slots: Arena[64], } verb main() -> Int { erg pool = Pool { slots: Arena[64](), }; erg node = place(arena: ins pool.slots, value: Node { value: 7, }); return node.value; }",
    ))
    .expect("the explicit place through a holder field must be accepted");
}

/// REQ-OWN-0081
#[test]
fn accepts_the_explicit_place_on_an_ins_arena_parameter() {
    analyze_source(&with_node(
        "verb fill(ins arena: Arena[64]) -> Int { erg node = place(arena: ins arena, value: Node { value: 7, }); return node.value; }",
    ))
    .expect("the explicit place on an ins arena parameter must be accepted");
}

/// REQ-OWN-0081
#[test]
fn rejects_the_explicit_place_without_the_ins_role() {
    for (label, written) in [("no role", ""), ("abs", "abs "), ("erg", "erg ")] {
        let error = analyze_source(&with_node(&format!(
            "verb main() -> Int {{ erg arena: Arena[64] = Arena[64](); erg node = place(arena: {written}arena, value: Node {{ value: 7, }}); return 0; }}"
        )))
        .expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
                if callee == "place" && parameter == "arena"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-OWN-0081
#[test]
fn rejects_the_explicit_place_with_a_wrong_arity_or_label() {
    let missing = analyze_source(&with_node(
        "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena); return 0; }",
    ))
    .expect_err("a missing value");
    assert!(
        matches!(missing, SemanticErrorKind::WrongArgumentCount { callee } if callee == "place")
    );
    let label = analyze_source(&with_node(
        "verb main() -> Int { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, val: Node { value: 7, }); return 0; }",
    ))
    .expect_err("an unknown label");
    assert!(matches!(label, SemanticErrorKind::UnknownParameter { name, .. } if name == "val"));
}

/// REQ-OWN-0081, REQ-VIEW-0032, REQ-VIEW-0073
#[test]
fn rejects_a_value_placed_by_the_explicit_form_escaping_through_return() {
    let error = analyze_source(&with_node(
        "verb leak() -> Node { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); return node; }",
    ))
    .expect_err("an arena-derived value must not escape its scope");
    assert!(matches!(error, SemanticErrorKind::ArenaReferenceEscape { name } if name == "node"));
}

/// REQ-OWN-0081, REQ-VIEW-0034, REQ-VIEW-0074
#[test]
fn rejects_linking_values_of_two_arenas_through_the_explicit_place() {
    let error = analyze_source(&with_node(
        "verb main() -> Int { erg left: Arena[128] = Arena[128](); erg right: Arena[128] = Arena[128](); erg first = place(arena: ins left, value: Node { value: 1, }); erg second = place(arena: ins right, value: first); return 0; }",
    ))
    .expect_err("values cannot cross arenas");
    assert!(matches!(error, SemanticErrorKind::CrossArenaReference { .. }));
}

/// REQ-OWN-0081, REQ-VIEW-0075, REQ-VIEW-0082
#[test]
fn rejects_an_arena_move_while_a_view_of_an_explicitly_placed_value_is_live() {
    let error = analyze_source(&with_node(
        "verb take(dat arena: Arena[64]) {} verb main() { erg arena: Arena[64] = Arena[64](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; take(arena: arena); println(int: view.value); }",
    ))
    .expect_err("the arena has a live view");
    assert!(
        matches!(error, SemanticErrorKind::ArenaReferenceLive { reference, .. } if reference == "view")
    );
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn rejects_a_free_verb_named_place_instead_of_letting_it_shadow_the_intrinsic() {
    let error = analyze_source(
        "verb place(erg arena: Int, erg value: Int) -> Int { return arena + value; } verb main() -> Int { return place(arena: 1, value: 2); }",
    )
    .expect_err("`place` is a reserved intrinsic name");
    assert!(matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "place"));
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn rejects_a_free_verb_named_raw_slice() {
    let error = analyze_source("verb raw_slice(abs input: Buffer) -> Int { return 0; }")
        .expect_err("`raw_slice` is a reserved intrinsic name");
    assert!(
        matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "raw_slice")
    );
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn rejects_a_free_verb_named_copy() {
    let error = analyze_source("verb copy(abs input: Buffer) -> Int { return 0; }")
        .expect_err("`copy` is a reserved intrinsic name");
    assert!(matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "copy"));
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn rejects_a_top_level_verb_named_copy_with_a_self_parameter() {
    let error = analyze_source(&with_node("verb copy(abs self: Node) -> Int { return 0; }"))
        .expect_err("a top-level verb is reserved with or without `self`");
    assert!(matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "copy"));
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn rejects_a_top_level_verb_named_place_with_a_self_parameter() {
    let error = analyze_source(&with_node("verb place(ins self: Node) { }"))
        .expect_err("a top-level verb is reserved with or without `self`");
    assert!(matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "place"));
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn accepts_a_method_named_copy_inside_a_role_and_perform_pair() {
    analyze_source(&with_node(
        "role Duplicate { verb copy(abs self: Self) -> Int; } perform Duplicate for Node { verb copy(abs self: Node) -> Int { return self.value; } } verb main() { }",
    ))
    .expect("a method inside a perform block may carry the name `copy`");
}

/// REQ-TYPE-0014, BUG-0160
#[test]
fn accepts_a_method_named_place_inside_a_role_and_perform_pair() {
    analyze_source(&with_node(
        "role Placer { verb place(ins self: Self); } perform Placer for Node { verb place(ins self: Node) { } } verb main() { }",
    ))
    .expect("a method inside a perform block may carry the name `place`");
}

/// REQ-TYPE-0017, BUG-0160
#[test]
fn rejects_a_free_verb_named_like_a_console_call() {
    for name in ["print", "eprint", "println", "eprintln", "flush"] {
        let error =
            analyze_source(&format!("verb {name}(abs input: Buffer) -> Int {{ return 0; }}"))
                .expect_err("a console call name is reserved");
        assert!(
            matches!(&error, SemanticErrorKind::ReservedIntrinsicName { name: found } if found == name),
            "{name}: {error:?}"
        );
    }
}

/// REQ-TYPE-0017, BUG-0160
#[test]
fn rejects_a_top_level_verb_named_print_with_a_self_parameter() {
    let error = analyze_source(&with_node("verb print(abs self: Node) -> Int { return 0; }"))
        .expect_err("a top-level verb is reserved with or without `self`");
    assert!(matches!(error, SemanticErrorKind::ReservedIntrinsicName { name } if name == "print"));
}

/// REQ-TYPE-0017, BUG-0160
#[test]
fn accepts_a_method_named_like_a_console_call_inside_a_role_and_perform_pair() {
    for name in ["print", "eprint", "println", "eprintln", "flush"] {
        analyze_source(&with_node(&format!(
            "role Show {{ verb {name}(ins self: Self); }} perform Show for Node {{ verb {name}(ins self: Node) {{ }} }} verb main() {{ }}"
        )))
        .unwrap_or_else(|error| panic!("a method named `{name}` must be accepted: {error:?}"));
    }
}

/// REQ-OWN-0081
#[test]
fn accepts_the_explicit_raw_slice_of_an_abs_buffer() {
    analyze_source(
        "verb head(abs input: Buffer) -> abs Buffer { return raw_slice(buffer: abs input, start: 0, length: 1); }",
    )
    .expect("the explicit raw_slice must be accepted and keep the origin of its buffer");
}

/// REQ-OWN-0081
#[test]
fn rejects_the_explicit_raw_slice_without_the_abs_role() {
    for (label, written) in [("no role", ""), ("ins", "ins "), ("erg", "erg ")] {
        let error = analyze_source(&format!(
            "verb head(abs input: Buffer) -> abs Buffer {{ return raw_slice(buffer: {written}input, start: 0, length: 1); }}"
        ))
        .expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
                if callee == "raw_slice" && parameter == "buffer"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-OWN-0081
#[test]
fn rejects_the_explicit_raw_slice_with_a_wrong_arity_or_operand() {
    let arity = analyze_source(
        "verb head(abs input: Buffer) -> abs Buffer { return raw_slice(buffer: abs input, start: 0); }",
    )
    .expect_err("a missing length");
    assert!(
        matches!(arity, SemanticErrorKind::WrongArgumentCount { callee } if callee == "raw_slice")
    );
    let operand = analyze_source(
        "verb head(abs input: Buffer) -> abs Buffer { return raw_slice(buffer: abs input, start: true, length: 1); }",
    )
    .expect_err("a start that is not an integer");
    assert!(matches!(operand, SemanticErrorKind::InvalidIntrinsicArgument { .. }));
}

/// REQ-OWN-0081, REQ-VIEW-0063
#[test]
fn the_explicit_raw_slice_of_a_local_owner_has_no_origin_to_return() {
    let error = analyze_source(
        "verb bad() -> abs Buffer { erg local: Buffer = Buffer[4]; return raw_slice(buffer: abs local, start: 0, length: 1); }",
    )
    .expect_err("a view of a local owner cannot be returned");
    assert!(matches!(error, SemanticErrorKind::InvalidAbsReturnOrigin { .. }));
}

/// REQ-TYPE-0092
/// GitHub issue #334
#[test]
fn rejects_a_verb_named_like_a_constructor_of_the_language() {
    let shapes = [
        "verb @(erg n: Int) -> Int { return n; }",
        "verb @(abs self: Node) -> Int { return 0; }",
        "verb @[T](erg n: T) -> T { return n; }",
        "verb @(erg n: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(n); }",
        "unsafe extern \"C\" verb @(erg n: Int) -> Int;",
    ];
    for name in ["Ok", "Err", "Array", "Arena"] {
        for shape in shapes {
            let source = with_node(&shape.replace('@', name));
            assert_outcome(&source, &source, "E1022");
        }
    }
}

/// REQ-TYPE-0092
#[test]
fn accepts_a_verb_named_like_a_type_or_a_variant_that_no_call_constructs() {
    for name in ["Some", "None", "Buffer", "Option", "Result"] {
        analyze_source(&format!(
            "verb {name}(erg n: Int) -> Int {{ return n; }} verb main() {{ }}"
        ))
        .unwrap_or_else(|error| panic!("a verb named `{name}` must be accepted: {error:?}"));
    }
}

/// REQ-TYPE-0092
#[test]
fn accepts_a_method_named_like_a_constructor_inside_a_role_and_perform_pair() {
    for name in ["Ok", "Err", "Array", "Arena"] {
        analyze_source(&with_node(&format!(
            "role Show {{ verb {name}(abs self: Self) -> Int; }} perform Show for Node {{ verb {name}(abs self: Node) -> Int {{ return self.value; }} }} verb main() {{ }}"
        )))
        .unwrap_or_else(|error| panic!("a method named `{name}` must be accepted: {error:?}"));
    }
}
