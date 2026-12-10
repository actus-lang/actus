//! A user enum payload may be an `abs` view (ADR-0046 2.3). It behaves like an
//! `abs` struct field and like the `Option[abs T]` payload: building the value
//! holds a view of the source, which stays frozen while the holder lives, and a
//! view of an inner binding cannot be stored in an outer holder. A scalar
//! payload has no view (`E1147`).
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ScalarViewTypeError, SemanticErrorKind, analyze};

const PRELUDE: &str = "enum Slot { Held(abs Buffer), Empty, } \
struct Frame { erg slot: Slot, } \
verb consume(dat held: Buffer) {} \
verb length_of(abs slot: Slot) -> Int { \
    return case slot { Slot.Held(inner) => buffer_length(abs inner), Slot.Empty => 0, }; } ";

fn analyze_program(source: &str) -> Result<(), SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map(|_| ()).map_err(|error| error.kind)
}

fn analyze_main(body: &str) -> Result<(), SemanticErrorKind> {
    analyze_program(&format!("{PRELUDE}verb main() {{ {body} }}"))
}

/// REQ-VIEW-0018
#[test]
fn building_a_view_payload_and_reading_through_the_case_is_accepted() {
    analyze_main(
        "erg source: Buffer = Buffer[4]; erg slot = Slot.Held(source); \
         erg total = length_of(slot: abs slot); println(int: total);",
    )
    .expect("the holder may be read while its source is frozen");
}

#[test]
fn a_view_payload_of_a_unit_variant_is_accepted() {
    analyze_main(
        "erg slot = Slot.Empty; erg total = length_of(slot: abs slot); println(int: total);",
    )
    .expect("a variant without a payload holds no view");
}

/// REQ-VIEW-0018
#[test]
fn a_view_payload_freezes_its_source_while_the_holder_lives() {
    for (label, action, expected) in [
        ("drop", "drop(source);", "DropFrozen"),
        ("move to a binding", "erg other = source;", "MoveFrozen"),
        ("move to a dat call", "consume(held: source);", "MoveFrozen"),
    ] {
        let body = format!(
            "erg source: Buffer = Buffer[4]; erg slot = Slot.Held(source); {action} \
             println(int: length_of(slot: abs slot));"
        );
        let error = analyze_main(&body).expect_err(label);
        assert!(format!("{error:?}").starts_with(expected), "{label}: {error:?}");
    }
}

#[test]
fn a_named_view_payload_field_freezes_its_source() {
    let error = analyze_program(
        "enum Slot { Held { view: abs Buffer, count: Int, }, Empty, } verb main() { \
         erg source: Buffer = Buffer[4]; erg slot = Slot.Held(view: source, count: 1); \
         drop(source); }",
    )
    .expect_err("the named view payload holds the source");
    assert!(matches!(error, SemanticErrorKind::DropFrozen { name, .. } if name == "source"));
}

#[test]
fn a_view_payload_source_is_free_again_once_the_holder_block_ends() {
    analyze_main(
        "erg source: Buffer = Buffer[4]; { erg slot = Slot.Held(source); \
         println(int: length_of(slot: abs slot)); } drop(source);",
    )
    .expect("the view ends with the block of its holder");
}

#[test]
fn a_generic_enum_with_an_abs_payload_rejects_a_scalar_instantiation() {
    let declaration = "enum Maybe[T] { Held(abs T), Empty, }";
    let error = analyze_program(&format!(
        "{declaration} verb take(abs held: Maybe[Int]) {{}} verb main() {{}}"
    ))
    .expect_err("`Maybe[Int]` would hold `abs Int`");
    assert!(
        matches!(
            error,
            SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Instantiation { .. })
        ),
        "{error:?}"
    );
    analyze_program(&format!(
        "{declaration} verb take(abs held: Maybe[Buffer]) {{}} verb main() {{}}"
    ))
    .expect("a buffer can be viewed");
}

/// REQ-VIEW-0019
#[test]
fn a_scalar_view_payload_is_rejected() {
    for payload in ["abs Int", "abs u8", "abs Bool"] {
        let error =
            analyze_program(&format!("enum Slot {{ Held({payload}), Empty, }} verb main() {{}}"))
                .expect_err("a scalar has no view");
        assert!(
            matches!(
                error,
                SemanticErrorKind::ScalarViewType(ScalarViewTypeError::Argument { .. })
            ),
            "{payload}: {error:?}"
        );
    }
}

/// REQ-VIEW-0019
#[test]
fn a_named_field_scalar_view_payload_is_rejected() {
    let error = analyze_program("enum Slot { Held { count: abs Int, }, } verb main() {}")
        .expect_err("a scalar has no view");
    assert!(matches!(error, SemanticErrorKind::ScalarViewType(_)), "{error:?}");
}

/// REQ-VIEW-0018
#[test]
fn a_view_of_an_inner_binding_cannot_be_stored_in_an_outer_holder() {
    let error = analyze_main(
        "erg keep: Buffer = Buffer[1]; erg slot = Slot.Held(keep); \
         { erg local: Buffer = Buffer[4]; slot = Slot.Held(local); }",
    )
    .expect_err("the inner buffer ends before the outer holder");
    assert!(
        matches!(error, SemanticErrorKind::EscapingFieldView(escape) if escape.origin == "local")
    );
}

/// REQ-VIEW-0013
#[test]
fn returning_a_holder_of_a_local_view_is_rejected() {
    let error = analyze_program(&format!(
        "{PRELUDE}verb leak() -> Slot {{ erg local: Buffer = Buffer[4]; erg slot = Slot.Held(local); \
         return slot; }} verb main() {{}}"
    ))
    .expect_err("returning the holder returns a view of a local");
    assert!(
        matches!(error, SemanticErrorKind::EscapingFieldView(escape) if escape.origin == "local")
    );
}

/// REQ-VIEW-0018, REQ-VIEW-0026
#[test]
fn a_case_variable_bound_from_a_view_payload_inherits_the_view() {
    let error = analyze_program(&format!(
        "{PRELUDE}struct Hv {{ abs b: Buffer, }} \
         verb leak(abs fallback: Buffer) -> Hv {{ erg local: Buffer = Buffer[4]; \
         erg slot = Slot.Held(local); \
         case slot {{ Slot.Held(inner) => {{ return Hv {{ b: inner, }}; }}, Slot.Empty => {{ }}, }}; \
         return Hv {{ b: fallback, }}; }} verb main() {{}}"
    ))
    .expect_err("the case variable is a view of the local");
    assert!(
        matches!(error, SemanticErrorKind::EscapingFieldView(escape) if escape.origin == "local")
    );
}

#[test]
fn a_case_variable_of_an_abs_parameter_holder_derives_from_it() {
    analyze_program(&format!(
        "{PRELUDE}struct Hv {{ abs b: Buffer, }} \
         verb pass(abs slot: Slot, abs fallback: Buffer) -> Hv {{ \
         case slot {{ Slot.Held(inner) => {{ return Hv {{ b: inner, }}; }}, Slot.Empty => {{ }}, }}; \
         return Hv {{ b: fallback, }}; }} verb main() {{}}"
    ))
    .expect("a view of an abs parameter may be returned");
}
