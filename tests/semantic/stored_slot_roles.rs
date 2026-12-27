//! A place that has a type receives a value of that type: the same declaration, and each slot
//! holding the same type in the same way (ADR-0148).
//! GitHub issue #323: an assignment compared the declarations alone.
use crate::explicit_receiver_parity::{assert_outcome, outcome};

const PRELUDE: &str = "struct Page { b: Buffer, n: Int, } struct Box2[T] { erg v: T, } \
     enum Slot[T] { Full(T), Empty, } enum Fault { Bad, } \
     verb mk() -> Page { return Page { b: Buffer[4], n: 1, }; } ";

/// A type with a slot `SLOT`, at every depth and of every kind of declaration.
const SHAPES: [&str; 8] = [
    "Option[SLOT]",
    "Result[SLOT, Fault]",
    "Result[Int, SLOT]",
    "Slot[SLOT]",
    "Box2[SLOT]",
    "Option[Option[SLOT]]",
    "Slot[Box2[SLOT]]",
    "Array[Option[SLOT], 2]",
];

/// The place that receives `value`, a participant of another type: the result of the verb, its
/// body, and the code.
const PLACES: [(&str, &str, &str); 11] = [
    ("Int", "erg z: PLACE = value; drop(z); return 0;", "E1027"),
    ("Int", "erg z = own; z = value; drop(z); return 0;", "E1027"),
    ("Int", "erg z = own; z = if c { value } else { value }; drop(z); return 0;", "E1027"),
    ("Int", "erg z = own; z = case c { true => value, _ => value, }; drop(z); return 0;", "E1027"),
    ("Int", "lent = value; drop(own); return 0;", "E1027"),
    ("Int", "erg h = Box2[PLACE] { v: own, }; h.v = value; drop(h); return 0;", "E1033"),
    ("Int", "erg h = Box2[PLACE] { v: value, }; drop(h); drop(own); return 0;", "E1033"),
    ("Int", "erg h = Option[PLACE].Some(value); drop(h); drop(own); return 0;", "E1043"),
    ("PLACE", "drop(own); return value;", "E1026"),
    ("Result[PLACE, Fault]", "drop(own); return give(value: dat value)?;", "E1026"),
    ("Result[PLACE, Fault]", "drop(own); return Ok(value);", "E1043"),
];

/// A verb that owns a `value` of one type and receives it in a place of the type `place`.
fn program(place: &str, value: &str, result: &str, body: &str) -> String {
    let give = format!(
        "verb give(dat value: {value}) -> Result[{value}, Fault] \
         {{ return Result[{value}, Fault].Ok(value); }}"
    );
    format!(
        "{PRELUDE} {give} \
         verb act(ins lent: PLACE, dat own: PLACE, dat value: {value}, erg c: Bool) -> {result} \
         {{ {body} }} verb main() -> Int {{ return 0; }}"
    )
    .replace("PLACE", place)
}

/// REQ-TYPE-0081
#[test]
fn no_place_takes_a_value_whose_slot_is_held_in_another_way() {
    for shape in SHAPES {
        let (owned, observed) = (shape.replace("SLOT", "Page"), shape.replace("SLOT", "abs Page"));
        for (place, value) in [(&owned, &observed), (&observed, &owned)] {
            for (result, body, code) in PLACES {
                let source = program(place, value, result, body);
                assert_outcome(&source, &source, code);
            }
        }
    }
}

/// The twin of every rejected program takes a value of its own type.
/// REQ-TYPE-0081
#[test]
fn every_place_takes_a_value_whose_slots_are_held_alike() {
    for shape in SHAPES {
        for slot in ["Page", "abs Page"] {
            let ty = shape.replace("SLOT", slot);
            for (result, body, code) in PLACES {
                // A view that a lent participant takes over is judged by its origin.
                let views_left = slot == "abs Page" && body.starts_with("lent");
                let source = program(&ty, &ty, result, body);
                let found = outcome(&source);
                assert!(
                    found == "accepted" || views_left && found == "E1018",
                    "{found} ({code} for another slot): {source}"
                );
            }
        }
    }
}

/// REQ-TYPE-0081
#[test]
fn an_element_takes_no_value_whose_slot_is_held_in_another_way() {
    for (place, value) in [("Page", "abs Page"), ("abs Page", "Page")] {
        for (stored, code) in [(value, "E1087"), (place, "accepted")] {
            let source = format!(
                "{PRELUDE} verb act(dat xs: Array[Option[{place}], 2], dat value: Option[{stored}]) \
                 {{ erg ys = xs; ys[0] = value; }} verb main() -> Int {{ return 0; }}"
            );
            assert_outcome(&source, &source, code);
        }
    }
}

/// The diagnostic of `source`: its code and its message.
fn diagnostic(source: &str) -> (String, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    let error = actus::semantic::analyze(&program).expect_err("the program is rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// A type parameter is a declaration of its own, whatever its name is, and the message tells the
/// two apart.
/// REQ-TYPE-0081
#[test]
fn a_type_parameter_with_the_name_of_a_struct_is_another_type() {
    let program = |result: &str, body: &str| {
        format!(
            "struct Page {{ n: Int, }} verb mk() -> Page {{ return Page {{ n: 1, }}; }} \
             verb store[Page](dat x: Page) -> {result} {{ {body} }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    for (result, body, code, expected, found) in [
        ("Int", "erg y: Page = mk(); return 1;", "E1027", "store::Page", "Page"),
        ("Int", "erg y = mk(); y = x; return 1;", "E1027", "Page", "store::Page"),
        ("Page", "return mk();", "E1026", "store::Page", "Page"),
    ] {
        let (found_code, message) = diagnostic(&program(result, body));
        assert_eq!(found_code, code, "{body}");
        assert!(message.contains(&format!("expected `{expected}`, found `{found}`")), "{message}");
    }
    let source = program("Int", "erg y = x; return 1;");
    assert_outcome(&source, &source, "accepted");
}

/// The message of an assignment names both slots.
/// REQ-TYPE-0081
#[test]
fn the_message_names_how_each_slot_is_held() {
    let source = program("Option[Page]", "Option[abs Page]", "Int", "own = value; return 0;");
    let source = source.replace("dat own", "erg own");
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1027");
    assert!(message.contains("expected `Option[Page]`, found `Option[abs Page]`"), "{message}");
}

/// A capacity that a constant names is its number, so both spellings are one type.
/// REQ-TYPE-0081
#[test]
fn a_capacity_is_compared_by_its_number() {
    for (declared, made) in [("4", "SIZE"), ("SIZE", "4"), ("SIZE", "SIZE")] {
        let source = format!(
            "const SIZE: Usize = 4; \
             verb f() -> Array[Int, {declared}] {{ return Array[Int, {made}](); }} \
             verb g() -> Result[Array[Int, {declared}], String] {{ return Ok(Array[Int, {made}]()); }} \
             verb h() -> Result[Array[Int, {made}], String] {{ return g()?; }} \
             verb i() -> Result[Array[Int, {made}], String] {{ return g(); }} \
             verb main() -> Int {{ erg a = f(); a = Array[Int, {made}](); return a[3]; }}"
        );
        assert_outcome(&source, &source, "accepted");
    }
}

/// A capacity is a number however its digits are written, so `016` and `16` are one type.
/// REQ-TYPE-0081
#[test]
fn a_capacity_with_a_leading_zero_is_the_same_number() {
    for (declared, made, expected) in [
        ("016", "16", "accepted"),
        ("16", "016", "accepted"),
        ("016", "016", "accepted"),
        ("016", "14", "E1027"),
    ] {
        let source = format!(
            "verb main() -> Int {{ erg a: Array[Int, {declared}] = Array[Int, {made}](); return a[13]; }}"
        );
        assert_outcome(&source, &source, expected);
    }
}

/// An element takes an unsuffixed floating literal of its type, as a field and a binding do.
/// REQ-CG-0058
#[test]
fn an_element_gives_a_floating_literal_its_type() {
    let source = |ty: &str, value: &str| {
        format!("verb main() -> Int {{ erg xs = Array[{ty}, 2](); xs[0] = {value}; return 0; }}")
    };
    for (ty, value, code) in [
        ("f32", "1.5", "accepted"),
        ("f64", "1.5", "accepted"),
        ("f32", "1.5f64", "E1087"),
        ("Int", "1.5", "E1087"),
    ] {
        assert_outcome(value, &source(ty, value), code);
    }
}
