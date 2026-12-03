//! A scalar has no ownership state (ADR-0126): every read of a scalar binding
//! copies it and leaves it usable. An array moves like every aggregate, and
//! a value of a type parameter moves like a resource.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

const PRELUDE: &str = "meta copy struct Pt { x: Int, } struct Grid { cells: Array[Pt, 2], } \
struct Slot { number: Int, } \
verb take(erg n: Int) -> Int { return n; } \
verb take_dat(dat n: Int) -> Int { return n; } \
verb take_flag(dat flag: Bool) -> Bool { return flag; } ";

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!("{PRELUDE}verb main() -> Int {{ {body} }}"))
}

fn is_use_after_move(error: &SemanticErrorKind) -> bool {
    matches!(error, SemanticErrorKind::UseAfterMove { .. })
}

/// REQ-COPY-0017, REQ-COPY-0018
#[test]
fn accepts_binding_a_scalar_and_reading_the_source() {
    for (ty, value) in
        [("Int", "1"), ("Bool", "true"), ("u8", "1"), ("f64", "1.0"), ("Usize", "1"), ("i32", "1")]
    {
        let body = format!("erg a: {ty} = {value}; erg b = a; erg c = a; return 0;");
        analyze_main(&body).unwrap_or_else(|error| panic!("{ty}: {error:?}"));
    }
}

/// REQ-COPY-0018
#[test]
fn accepts_reusing_an_erg_scalar_parameter_after_binding_it() {
    analyze_source(
        "verb reuse(erg n: Int) -> Int { erg m = n; return n + m; } \
         verb main() -> Int { erg a: Int = 1; return reuse(n: a); }",
    )
    .expect("the parameter stays usable");
}

/// REQ-COPY-0018, REQ-COPY-0019
#[test]
fn accepts_reading_a_scalar_after_passing_it_to_a_dat_parameter() {
    analyze_main("erg a: Int = 1; erg r = take_dat(n: a); return a + r;")
        .expect("a scalar given to dat is copied");
    analyze_main(
        "erg f: Bool = true; erg r = take_flag(flag: f); if f && r { return 1; } return 0;",
    )
    .expect("a bool given to dat is copied");
}

/// REQ-COPY-0018, REQ-COPY-0019
#[test]
fn accepts_reading_a_scalar_after_passing_it_to_an_erg_parameter() {
    analyze_main("erg a: Int = 1; erg r = take(n: a); return a + r;")
        .expect("a scalar given to erg is copied");
}

/// REQ-COPY-0018
#[test]
fn accepts_reading_a_scalar_after_storing_it_in_a_payload_or_a_field() {
    analyze_main("erg a: Int = 1; erg o = Option[Int].Some(a); drop(o); return a;")
        .expect("an enum payload copies a scalar");
    analyze_main("erg a: Int = 1; erg s = Slot { number: a, }; return a + s.number;")
        .expect("a field initializer copies a scalar");
}

/// REQ-COPY-0020, REQ-COPY-0021
#[test]
fn accepts_a_written_copy_as_an_erg_or_dat_argument() {
    analyze_main("erg a: Int = 1; erg r = take(n: copy(value: abs a)); return a + r;")
        .expect("a copy is an owned value for an erg parameter");
    analyze_main("erg a: Int = 1; erg r = take_dat(n: copy(value: abs a)); return a + r;")
        .expect("a copy is an owned value for a dat parameter");
}

/// REQ-COPY-0021
#[test]
fn accepts_a_written_copy_as_a_return_a_payload_and_a_field() {
    analyze_main(
        "erg a: Int = 1; erg o = Option[Int].Some(copy(value: abs a)); drop(o); return a;",
    )
    .expect("a copy in a payload");
    analyze_main("erg a: Int = 1; erg s = Slot { number: copy(value: abs a), }; return a;")
        .expect("a copy in a field initializer");
    analyze_main("erg a: Int = 1; return copy(value: abs a);").expect("a copy as a return");
}

/// REQ-OWN-0035, REQ-OWN-0036
#[test]
fn rejects_reading_an_array_of_copy_elements_after_binding_it() {
    let error = analyze_main("erg xs = Array[Pt, 2](); erg ys = xs; return xs[0].x;")
        .expect_err("the array moved");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-OWN-0035, REQ-OWN-0036
#[test]
fn rejects_reading_an_array_of_copy_elements_after_a_field_initializer() {
    let error =
        analyze_main("erg xs = Array[Pt, 2](); erg g = Grid { cells: xs, }; return xs[0].x;")
            .expect_err("the array moved");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-COPY-0024, REQ-COPY-0025
#[test]
fn accepts_a_written_copy_of_an_array_of_copy_elements() {
    analyze_main(
        "erg xs = Array[Pt, 2](); erg ys = copy(value: abs xs); return xs[0].x + ys[0].x;",
    )
    .expect("the written copy leaves the source usable");
}

/// REQ-COPY-0004
#[test]
fn keeps_rejecting_a_copy_of_an_array_of_resources() {
    let error =
        analyze_main("erg xs = Array[Buffer, 2](); erg ys = copy(value: abs xs); return 0;")
            .expect_err("a resource array is not a copy type");
    assert!(matches!(error, SemanticErrorKind::InvalidIntrinsicArgument { .. }), "{error:?}");
}

/// REQ-OWN-0037
#[test]
fn rejects_two_payloads_of_one_value_of_a_type_parameter() {
    let source = "verb wrap[T](dat item: T) -> Option[T] { \
        erg o = Option[T].Some(item); erg again = Option[T].Some(item); return o; } \
        verb main() -> Int { return 0; }";
    let error = analyze_source(source).expect_err("the payload moved the item");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-OWN-0037
#[test]
fn rejects_a_value_of_a_type_parameter_stored_twice() {
    let source = "struct Holder[T] { erg held: T, } \
        verb twice[T](dat item: T) -> Int { \
        erg a = Holder[T] { held: item, }; erg b = Holder[T] { held: item, }; return 0; } \
        verb main() -> Int { return 0; }";
    let error = analyze_source(source).expect_err("the field initializer moved the item");
    assert!(is_use_after_move(&error), "{error:?}");
}

#[test]
fn keeps_moving_strings_and_buffers_on_a_binding() {
    for (declaration, ty) in
        [("erg a: String = \"x\";", "String"), ("erg a: Buffer = Buffer[4];", "Buffer")]
    {
        let body = format!("{declaration} erg b = a; erg c = a; return 0;");
        let error = analyze_main(&body).expect_err(ty);
        assert!(is_use_after_move(&error), "{ty}: {error:?}");
    }
}

const VALUE_PRELUDE: &str = "struct P { x: Int, } \
verb other(erg n: Int) -> Int { return n; } \
verb erg_int(erg n: Int) -> Int { return n; } \
verb dat_int(dat n: Int) -> Int { return n; } \
verb erg_flag(erg flag: Bool) -> Bool { return flag; } \
verb dat_flag(dat flag: Bool) -> Bool { return flag; } \
verb erg_p(erg p: P) -> Int { return p.x; } ";

fn analyze_value(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!(
        "{VALUE_PRELUDE}verb main() -> Int {{ erg a: Int = 1; erg p = P {{ x: 3, }}; \
         erg xs = Array[Int, 2](); {body} }}"
    ))
}

/// REQ-COPY-0022
#[test]
fn accepts_a_scalar_expression_as_an_erg_or_dat_argument() {
    for (label, argument) in [
        ("operator", "a + 1"),
        ("literal", "2"),
        ("call result", "other(n: 2)"),
        ("field read", "p.x"),
        ("element read", "xs[0]"),
    ] {
        for verb in ["erg_int", "dat_int"] {
            let body = format!("return {verb}(n: {argument}) + a + p.x + xs[0];");
            analyze_value(&body).unwrap_or_else(|error| panic!("{verb} {label}: {error:?}"));
        }
    }
}

/// REQ-COPY-0022
#[test]
fn accepts_a_comparison_as_an_erg_or_dat_bool_argument() {
    for verb in ["erg_flag", "dat_flag"] {
        let body = format!("if {verb}(flag: a > 0) {{ return 1; }} return 0;");
        analyze_value(&body).unwrap_or_else(|error| panic!("{verb}: {error:?}"));
    }
}

/// REQ-OWN-0038
#[test]
fn accepts_a_struct_literal_as_an_erg_argument() {
    analyze_value("return erg_p(p: P { x: 1, });")
        .unwrap_or_else(|error| panic!("an owned temporary (ADR-0129): {error:?}"));
}
