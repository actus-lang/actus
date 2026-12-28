//! The result of `raw_slice(buffer: abs b, start: s, length: n)` is an `abs`
//! view whose origin is `b` (ADR-0146 [B1] to [B3]). It follows every rule of
//! the `abs` return of a verb (ADR-0021): only an `abs` binding holds it, it
//! never becomes an owner, it is never dropped, changed, handed over or lent,
//! and the buffer stays frozen until the last view of it ends.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Owned { erg b: Buffer, } struct Held { abs b: Buffer, } \
verb eat(dat b: Buffer) {} verb fill(ins b: Buffer) {} \
verb look(abs b: Buffer) -> Int { return buffer_length(buffer: abs b); } ";

const SLICE: &str = "raw_slice(buffer: abs buffer, start: 0, length: 2)";

/// A program whose `main` owns `buffer` and runs `body`, where `SLICE` in
/// `body` stands for a view of `buffer`.
fn in_main(body: &str) -> String {
    let body = body.replace("SLICE", SLICE);
    format!("{PRELUDE}verb main() {{ erg buffer = Buffer[4]; {body} }}")
}

/// A program made of `declarations` and an empty `main`.
fn with_verbs(declarations: &str) -> String {
    format!("{PRELUDE}{declarations} verb main() {{ }}")
}

fn assert_each(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_outcome(body, &in_main(body), expected);
    }
}

/// REQ-VIEW-0091, BUG-0161
#[test]
fn an_erg_binding_of_a_raw_slice_view_is_rejected() {
    assert_each(&[
        ("erg view = SLICE; println(int: view[0]);", "E1019"),
        ("erg view: Buffer = SLICE; println(int: view[0]);", "E1019"),
        ("erg view = ref SLICE; println(int: view[0]);", "E1019"),
    ]);
}

/// REQ-VIEW-0091, REQ-CLEAN-0063, BUG-0161
#[test]
fn a_raw_slice_view_is_never_dropped() {
    assert_each(&[
        ("erg view = SLICE; drop(view);", "E1019"),
        ("drop(SLICE);", "E1008"),
        ("abs view = ref SLICE; drop(view);", "E1008"),
    ]);
}

/// REQ-VIEW-0091, REQ-CLEAN-0063, BUG-0161
#[test]
fn a_raw_slice_view_read_in_place_plans_no_release() {
    for body in ["println(int: SLICE[0]);", "SLICE;"] {
        let source = in_main(body);
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let program = parse(tokens).expect("the program should parse");
        let model = analyze(&program).expect("reading a view in place is accepted");
        assert!(
            model.temporary_releases.is_empty(),
            "{body}: a view is not released: {:?}",
            model.temporary_releases
        );
    }
}

/// REQ-VIEW-0091, BUG-0161
#[test]
fn a_raw_slice_view_cannot_be_changed() {
    assert_each(&[
        ("erg view = SLICE; append(handle: ins view, byte: 1);", "E1019"),
        ("erg view = SLICE; view[0] = 1;", "E1019"),
        ("abs view = ref SLICE; append(handle: ins view, byte: 1);", "E1016"),
        ("abs view = ref SLICE; view[0] = 1;", "E1051"),
    ]);
}

/// REQ-VIEW-0091, REQ-VIEW-0067, REQ-VIEW-0068, BUG-0161
#[test]
fn a_raw_slice_view_is_neither_handed_over_nor_lent() {
    assert_each(&[
        ("erg view = SLICE; eat(b: dat view);", "E1019"),
        ("erg view = SLICE; fill(b: ins view);", "E1019"),
        ("abs view = ref SLICE; eat(b: dat view);", "E1010"),
        ("abs view = ref SLICE; fill(b: ins view);", "E1016"),
        ("eat(b: dat SLICE);", "E1010"),
        ("fill(b: ins SLICE);", "E1016"),
    ]);
}

/// REQ-VIEW-0091, REQ-DIAG-0005
#[test]
fn a_raw_slice_view_handed_over_is_named_as_an_abs_result() {
    let source = in_main("eat(b: dat SLICE);");
    let (tokens, _) = scan(&source);
    let program = parse(tokens).expect("the program should parse");
    let error = analyze(&program).expect_err("a view is not handed over");
    match error.kind {
        SemanticErrorKind::InvalidDatArgument { name } => {
            assert_eq!(name, "abs result of raw_slice");
        }
        other => panic!("expected an invalid dat argument, found {other:?}"),
    }
}

/// REQ-VIEW-0091, REQ-OWN-0055, BUG-0161
#[test]
fn a_raw_slice_view_is_not_stored_as_an_owner() {
    assert_each(&[
        ("erg other = Buffer[1]; other = SLICE; drop(other);", "E1019"),
        ("erg held = Owned { b: SLICE, }; drop(held);", "E1019"),
        ("erg held = Owned { b: Buffer[1], }; held.b = SLICE; drop(held);", "E1019"),
        ("erg maybe = Option[Buffer].Some(SLICE); drop(maybe);", "E1019"),
    ]);
}

/// REQ-VIEW-0091, REQ-OWN-0055, BUG-0161
#[test]
fn a_raw_slice_view_is_not_returned_as_an_owned_value() {
    for (label, declarations, expected) in [
        (
            "of an abs parameter",
            "verb f(abs input: Buffer) -> Buffer { \
             return raw_slice(buffer: abs input, start: 0, length: 1); }",
            "E1018",
        ),
        (
            "of a local owner",
            "verb f() -> Buffer { erg buffer = Buffer[4]; \
             return raw_slice(buffer: abs buffer, start: 0, length: 1); }",
            "E1018",
        ),
        (
            "through an erg binding",
            "verb f(abs input: Buffer) -> Buffer { \
             erg view = raw_slice(buffer: abs input, start: 0, length: 1); return view; }",
            "E1019",
        ),
        (
            "through an abs binding",
            "verb f(abs input: Buffer) -> Buffer { \
             abs view = ref raw_slice(buffer: abs input, start: 0, length: 1); return view; }",
            "E1018",
        ),
    ] {
        assert_outcome(label, &with_verbs(declarations), expected);
    }
}

/// REQ-VIEW-0091
#[test]
fn an_abs_binding_of_a_raw_slice_view_reads_the_buffer() {
    assert_each(&[
        (
            "abs view = ref SLICE; println(int: view[0]); \
             println(int: buffer_length(buffer: abs view));",
            "accepted",
        ),
        ("abs view: Buffer = ref SLICE; println(int: look(b: abs view));", "accepted"),
        ("println(int: SLICE[1]);", "accepted"),
    ]);
}

/// REQ-VIEW-0092, REQ-VIEW-0069, BUG-0161
#[test]
fn the_buffer_is_frozen_while_a_raw_slice_view_is_alive() {
    assert_each(&[
        (
            "abs view = ref SLICE; append(handle: ins buffer, byte: 1); println(int: view[0]);",
            "E1016",
        ),
        ("abs view = ref SLICE; buffer[0] = 1; println(int: view[0]);", "E1011"),
        ("abs view = ref SLICE; drop(buffer); println(int: view[0]);", "E1009"),
        ("abs view = ref SLICE; erg other = buffer; println(int: view[0]);", "E1011"),
        ("abs view = ref SLICE; eat(b: dat buffer); println(int: view[0]);", "E1011"),
        ("erg view = SLICE; drop(buffer); println(int: view[0]);", "E1019"),
    ]);
}

/// REQ-VIEW-0092, REQ-VIEW-0070, REQ-VIEW-0071
#[test]
fn the_buffer_thaws_when_the_last_raw_slice_view_ends() {
    assert_each(&[
        (
            "{ abs view = ref SLICE; println(int: view[0]); } \
             append(handle: ins buffer, byte: 1); drop(buffer);",
            "accepted",
        ),
        ("{ abs first = ref SLICE; { abs second = ref SLICE; } drop(buffer); }", "E1009"),
        (
            "{ abs first = ref SLICE; { abs second = ref SLICE; } println(int: first[0]); } \
             drop(buffer);",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0092, REQ-VIEW-0072
#[test]
fn a_view_of_a_raw_slice_view_keeps_the_buffer_as_its_origin() {
    let inner = "abs view = ref SLICE; \
                 abs inner = ref raw_slice(buffer: abs view, start: 0, length: 1); ";
    assert_each(&[
        (&format!("{inner}println(int: inner[0]);"), "accepted"),
        (&format!("{inner}drop(buffer); println(int: inner[0]);"), "E1009"),
        (&format!("{inner}append(handle: ins buffer, byte: 1);"), "E1016"),
    ]);
}

/// REQ-VIEW-0092, REQ-VIEW-0024
#[test]
fn a_raw_slice_view_cannot_outlive_its_buffer() {
    assert_each(&[(
        "erg holder = Buffer[1]; erg held = Held { b: holder, }; \
         { erg inner = Buffer[4]; \
         held = Held { b: raw_slice(buffer: abs inner, start: 0, length: 1), }; }",
        "E1018",
    )]);
}

const HEAD: &str = "verb head(abs input: Buffer) -> abs Buffer { \
return raw_slice(buffer: abs input, start: 0, length: 1); } ";

/// REQ-VIEW-0093, REQ-VIEW-0062, REQ-VIEW-0066
#[test]
fn a_verb_returns_a_raw_slice_view_of_its_abs_parameter() {
    for (label, body, expected) in [
        ("read", "abs view = ref head(input: abs buffer); println(int: view[0]);", "accepted"),
        (
            "frozen",
            "abs view = ref head(input: abs buffer); drop(buffer); println(int: view[0]);",
            "E1009",
        ),
        (
            "thawed",
            "{ abs view = ref head(input: abs buffer); println(int: view[0]); } drop(buffer);",
            "accepted",
        ),
    ] {
        let source = format!("{PRELUDE}{HEAD}verb main() {{ erg buffer = Buffer[4]; {body} }}");
        assert_outcome(label, &source, expected);
    }
    assert_outcome(
        "a view of a view of the parameter",
        &with_verbs(
            "verb tail(abs input: Buffer) -> abs Buffer { \
             abs view = ref raw_slice(buffer: abs input, start: 1, length: 2); \
             return raw_slice(buffer: abs view, start: 0, length: 1); }",
        ),
        "accepted",
    );
}

/// REQ-VIEW-0093, REQ-VIEW-0061, REQ-VIEW-0063, REQ-VIEW-0064
#[test]
fn a_raw_slice_view_of_another_origin_is_not_an_abs_return() {
    for (label, declarations) in [
        (
            "a local owner",
            "verb f(abs input: Buffer) -> abs Buffer { erg local = Buffer[4]; \
             return raw_slice(buffer: abs local, start: 0, length: 1); }",
        ),
        (
            "a view of a local owner",
            "verb f(abs input: Buffer) -> abs Buffer { erg local = Buffer[4]; \
             abs view = ref raw_slice(buffer: abs local, start: 0, length: 1); return view; }",
        ),
        (
            "two abs parameters",
            "verb f(abs left: Buffer, abs right: Buffer) -> abs Buffer { \
             return raw_slice(buffer: abs left, start: 0, length: 1); }",
        ),
        (
            "no abs parameter",
            "verb f(erg owned: Buffer) -> abs Buffer { \
             return raw_slice(buffer: abs owned, start: 0, length: 1); }",
        ),
    ] {
        assert_outcome(label, &with_verbs(declarations), "E1066");
    }
}

/// The view observes the participant that the label `buffer` names, wherever the label stands, so
/// the buffer stays frozen until the view ends.
/// REQ-VIEW-0091, REQ-CG-0095
#[test]
fn a_raw_slice_view_freezes_its_buffer_in_every_order_of_the_labels() {
    for arguments in [
        "buffer: abs buffer, start: 1, length: 2",
        "buffer: abs buffer, length: 2, start: 1",
        "start: 1, buffer: abs buffer, length: 2",
        "start: 1, length: 2, buffer: abs buffer",
        "length: 2, buffer: abs buffer, start: 1",
        "length: 2, start: 1, buffer: abs buffer",
    ] {
        let read = "println(int: view[0] as Int);";
        for (change, expected) in [
            ("eat(b: dat buffer);", "E1011"),
            ("buffer = Buffer[9];", "E1011"),
            ("buffer[1] = 3u8;", "E1011"),
            ("fill(b: ins buffer);", "E1016"),
            ("drop(buffer);", "E1009"),
        ] {
            let view = format!("abs view = ref raw_slice({arguments});");
            let label = format!("{arguments} | {change}");
            let kept = in_main(&format!("{view} {change} {read}"));
            assert_outcome(&label, &kept, expected);
            let ended = in_main(&format!("if true {{ {view} {read} }} {change}"));
            assert_outcome(&label, &ended, "accepted");
        }
    }
}
