//! An `abs` field of a struct literal, or an `abs` payload of an enum value, only observes a
//! participant that another owner keeps (ADR-0046 2.3). A value that makes a fresh owner there
//! hands that owner to nobody, so nothing would release it: it is rejected with `E1160` (bug
//! #215). The owner is bound to an `erg` binding first and the holder observes that binding.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Held { abs b: Buffer, } struct Own { erg b: Buffer, } \
struct Plain { number: Int, } struct ViewPlain { abs held: Plain, } \
struct OuterOwn { abs h: Own, } struct OuterHeld { abs h: Held, } struct Box[T] { abs item: T, } \
enum Slot { Kept(abs Buffer), Empty, } enum Named { Kept { b: abs Buffer }, Empty, } \
struct Factory { size: Int, } \
role Maker { verb produce(abs self: Self) -> Buffer; } \
perform Maker for Factory { verb produce(abs self: Factory) -> Buffer { return Buffer[2]; } } \
struct Row { erg slots: Array[Buffer, 2], count: Int, v: Own, } \
verb row() -> Row { return Row { slots: Array[Buffer, 2](), count: 1, v: made(), }; } \
verb made() -> Own { return Own { b: make(), }; } \
verb make() -> Buffer { return Buffer[3]; } \
verb make_result() -> Result[Buffer, Int] { return Ok(Buffer[2]); } \
verb measure(dat held: Held) -> Int { return buffer_length(buffer: abs held.b); } ";

fn analyze_source(declarations: &str) -> Result<actus::semantic::SemanticModel, SemanticError> {
    let source = format!("{PRELUDE}{declarations}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

/// Analyzes `body` as the body of `verb run(erg c: Bool, erg n: Int)`.
fn analyze_body(body: &str) -> Result<actus::semantic::SemanticModel, SemanticError> {
    analyze_run("", body)
}

/// Analyzes `body` as the body of `verb run(erg c: Bool, erg n: Int)` whose signature ends in
/// `result`.
fn analyze_run(result: &str, body: &str) -> Result<actus::semantic::SemanticModel, SemanticError> {
    analyze_source(&format!(
        "verb run(erg c: Bool, erg n: Int){result} {{ {body} }} verb main() {{ }}"
    ))
}

/// Checks that each body is rejected with `E1160` and that the message names `holder` and
/// `value`.
fn assert_rejected(cases: &[(&str, &str, &str, &str)]) {
    for (label, body, holder, value) in cases {
        let error = analyze_body(body).expect_err(label);
        match &error.kind {
            SemanticErrorKind::FreshOwnerInViewField(owner) => {
                assert_eq!(owner.holder, *holder, "{label}");
                assert_eq!(owner.value, *value, "{label}");
            }
            other => panic!("{label}: expected E1160, found {other:?}"),
        }
    }
}

/// REQ-VIEW-0098, BUG-0215
#[test]
fn a_value_that_makes_a_fresh_owner_is_rejected_in_an_abs_field() {
    let field_b = "the `abs` field `b` of `Held`";
    assert_rejected(&[
        ("call", "erg held = Held { b: make(), };", field_b, "the call to `make`"),
        ("literal", "erg held = Held { b: Buffer[3], };", field_b, "the buffer literal"),
        ("empty literal", "erg held = Held { b: Buffer[0], };", field_b, "the buffer literal"),
        ("ref call", "erg held = Held { b: ref make(), };", field_b, "the call to `make`"),
        (
            "role method",
            "erg factory = Factory { size: 2, }; \
             erg held = Held { b: produce(self: abs factory), };",
            field_b,
            "the call to `produce`",
        ),
        (
            "holder that owns a buffer",
            "erg outer = OuterOwn { h: Own { b: make(), }, };",
            "the `abs` field `h` of `OuterOwn`",
            "the `Own` literal",
        ),
        ("field of a call result", "erg held = Held { b: made().b, };", field_b, "`made().b`"),
        (
            "element of a call result",
            "erg held = Held { b: ref row().slots[1], };",
            field_b,
            "`row().slots[1]`",
        ),
        (
            "generic field",
            "erg boxed = Box[Buffer] { item: Buffer[1], };",
            "the `abs` field `item` of `Box`",
            "the buffer literal",
        ),
        (
            "argument of a call",
            "erg length = measure(held: dat Held { b: Buffer[4], });",
            field_b,
            "the buffer literal",
        ),
    ]);
}

/// REQ-VIEW-0098, BUG-0215
#[test]
fn an_if_or_case_with_a_branch_that_makes_a_fresh_owner_is_rejected_in_an_abs_field() {
    let field_b = "the `abs` field `b` of `Held`";
    assert_rejected(&[
        (
            "every branch fresh",
            "erg held = Held { b: if c { make() } else { Buffer[1] }, };",
            field_b,
            "the call to `make`",
        ),
        (
            "fresh and view",
            "erg a = make(); erg held = Held { b: if c { ref a } else { Buffer[1] }, };",
            field_b,
            "the buffer literal",
        ),
        (
            "case arm",
            "erg a = make(); erg held = Held { b: case n { 1 => ref a, _ => make(), }, };",
            field_b,
            "the call to `make`",
        ),
        (
            "owner made in a branch",
            "erg a = make(); erg held = Held { b: if c { erg t = make(); t } else { ref a }, };",
            field_b,
            "the owner `t` made in a branch",
        ),
    ]);
}

/// REQ-VIEW-0098, BUG-0215
#[test]
fn a_value_that_makes_a_fresh_owner_is_rejected_in_an_abs_payload() {
    assert_rejected(&[
        (
            "tuple payload",
            "erg slot = Slot.Kept(make());",
            "the `abs` payload of `Slot.Kept`",
            "the call to `make`",
        ),
        (
            "named payload",
            "erg slot = Named.Kept(b: Buffer[1]);",
            "the `abs` payload of `Named.Kept`",
            "the buffer literal",
        ),
        (
            "option of a view",
            "erg slot = Option[abs Buffer].Some(make());",
            "the `abs` payload of `Option.Some`",
            "the call to `make`",
        ),
    ]);
}

/// REQ-VIEW-0098, BUG-0215
#[test]
fn a_holder_that_observes_an_owner_or_a_value_without_a_resource_is_accepted() {
    for (label, body) in [
        ("bound first", "erg buffer = make(); erg held = Held { b: buffer, };"),
        ("bound first, ref", "erg buffer = make(); erg held = Held { b: ref buffer, };"),
        (
            "every branch a view",
            "erg a = make(); erg d = make(); erg held = Held { b: if c { ref a } else { ref d }, };",
        ),
        (
            "holder of views only",
            "erg a = make(); erg outer = OuterHeld { h: Held { b: ref a, }, };",
        ),
        ("value without a resource", "erg holder = ViewPlain { held: Plain { number: 1, }, };"),
        ("payload bound first", "erg buffer = make(); erg slot = Slot.Kept(buffer);"),
    ] {
        analyze_body(body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// The statement of a `?` is rewritten before analysis, so its payload is a generated `erg` local
/// that owns it, and the field observes that owner.
/// REQ-VIEW-0098, BUG-0215
#[test]
fn the_payload_of_a_question_mark_is_owned_before_a_field_observes_it() {
    for (label, body) in [
        ("field", "erg held = Held { b: make_result()?, }; return Ok(0);"),
        ("payload", "erg slot = Slot.Kept(make_result()?); return Ok(0);"),
    ] {
        analyze_source(&format!("verb run() -> Result[Int, Int] {{ {body} }} verb main() {{ }}"))
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// A returned holder of a temporary keeps the `E1018` of a view that escapes, which names the
/// field and the temporary.
/// REQ-VIEW-0098, REQ-DIAG-0001, BUG-0215
#[test]
fn a_returned_holder_of_a_fresh_owner_keeps_the_escaping_view_error() {
    let error =
        analyze_source("verb f() -> Held { return Held { b: Buffer[4], }; } verb main() { }")
            .expect_err("a returned holder of a temporary escapes");
    assert!(
        matches!(&error.kind, SemanticErrorKind::EscapingFieldView(escape) if escape.is_temporary()),
        "{error:?}"
    );
    let error = analyze_source(
        "verb f() -> Int { return measure(held: dat Held { b: Buffer[4], }); } verb main() { }",
    )
    .expect_err("a holder of a fresh owner inside a returned value");
    assert!(matches!(error.kind, SemanticErrorKind::FreshOwnerInViewField(_)), "{error:?}");
}

/// An `abs` binding holds what could leave the value that nothing holds: an `erg` field, and
/// neither an element nor a value field. Nothing would release what it observed otherwise.
///
/// REQ-CLEAN-0090, REQ-CLEAN-0082
#[test]
fn an_abs_binding_holds_only_a_field_that_can_leave() {
    for body in [
        "abs b = ref made().b; println(int: buffer_length(buffer: abs b));",
        "abs s = ref row().slots; println(int: buffer_length(buffer: abs s[0]));",
        "abs number = ref row().count; println(int: number);",
    ] {
        analyze_body(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    let element = analyze_body("abs b = ref row().slots[1];").expect_err("an element").kind;
    assert!(
        matches!(&element, SemanticErrorKind::MoveOutOfElement(path, _) if path == "row().slots[1]"),
        "{element:?}"
    );
    let arm = "abs b = ref if c { make() } else { row().slots[1] };";
    let arm = analyze_body(arm).expect_err("an element in an arm").kind;
    assert!(matches!(arm, SemanticErrorKind::MoveOutOfElement(..)), "{arm:?}");
    let value = analyze_body("abs v = ref row().v;").expect_err("a value field").kind;
    assert!(matches!(value, SemanticErrorKind::MoveOutOfValueField(_)), "{value:?}");
}

/// A conditional that is given to a view lends the owner that its arm names.
/// REQ-VIEW-0109, REQ-VIEW-0098
#[test]
fn a_conditional_lends_the_owners_it_names_to_a_view() {
    let owners = "erg p = made(); erg q = made();";
    let chosen = "if c { p } else { q }";
    for (label, body) in [
        (
            "field",
            format!(
                "{owners} erg h = OuterOwn {{ h: {chosen}, }}; erg x = buffer_length(buffer: abs h.h.b); abs y = ref p.b;"
            ),
        ),
        (
            "same owner",
            format!(
                "{owners} {{ erg h = OuterOwn {{ h: if c {{ p }} else {{ p }}, }}; erg x = buffer_length(buffer: abs h.h.b); }} p = made();"
            ),
        ),
        (
            "payload",
            format!(
                "{owners} {{ erg h = Option[abs Own].Some({chosen}); erg x = case abs h {{ Option.Some(y) => buffer_length(buffer: abs y.b), Option.None => 0, }}; }} p = made();"
            ),
        ),
    ] {
        analyze_body(&body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
    let leaving = format!(
        "{owners} erg h = OuterOwn {{ h: if c {{ p }} else {{ return 0; }}, }}; return buffer_length(buffer: abs h.h.b);"
    );
    analyze_run(" -> Int", &leaving).unwrap_or_else(|error| panic!("arm that leaves: {error:?}"));
    for (label, change, code) in
        [("handed over", "erg x = p;", "MoveFrozen"), ("replaced", "q = made();", "MutateFrozen")]
    {
        let body = format!("{owners} erg h = OuterOwn {{ h: {chosen}, }}; {change}");
        let error = analyze_body(&body).expect_err(label);
        assert!(format!("{error:?}").contains(code), "{label}: {error:?}");
    }
    assert_rejected(&[(
        "one arm makes an owner",
        "erg p = made(); erg h = OuterOwn { h: if c { p } else { made() }, };",
        "the `abs` field `h` of `OuterOwn`",
        "the call to `made`",
    )]);
}

/// GitHub issue #317: a placement makes an owner that a field or a payload would hand to nobody.
/// The arms of a conditional agree on who releases the value.
/// REQ-VIEW-0098, REQ-CLEAN-0082
#[test]
fn a_placement_is_a_fresh_owner_in_a_view_slot() {
    let arena = "erg a = Arena[64](); ";
    let bare = "place(arena: ins a, value: made())";
    let placed = format!("ref {bare}");
    for body in [
        format!("{arena}erg h = OuterOwn {{ h: {placed}, }};"),
        format!("{arena}erg s = Option[abs Own].Some({placed});"),
    ] {
        let error = analyze_body(&body).expect_err(&body);
        assert!(
            matches!(&error.kind, SemanticErrorKind::FreshOwnerInViewField(_)),
            "{body}: {error:?}"
        );
    }
    let mixed = format!("{arena}erg own = made(); abs v = ref if c {{ {bare} }} else {{ own }};");
    let error = analyze_body(&mixed).expect_err("one arm names an owner");
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1061", "{error:?}");
    for body in [
        format!(
            "{arena}erg p = ViewPlain {{ held: ref place(arena: ins a, value: Plain {{ number: 1, }}), }};"
        ),
        format!(
            "{arena}erg own = place(arena: ins a, value: made()); erg h = OuterOwn {{ h: ref own, }};"
        ),
        format!("{arena}abs v = ref if c {{ {bare} }} else {{ made() }};"),
    ] {
        analyze_body(&body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}
