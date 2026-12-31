//! What a `case`, a condition, a guard, an operator and a `?` ask is judged by the type that it has
//! where it stands (ADR-0148).
use crate::explicit_receiver_parity::assert_outcome;

fn assert_program(label: &str, declarations: &str, expected: &str) {
    let source = format!("{declarations} verb main() -> Int {{ return 0; }}");
    assert_outcome(label, &source, expected);
}

/// The payload that a `?` hands over is no `Result`, whether the `case` names it or takes it from
/// the call.
/// REQ-TYPE-0085
/// GitHub issue #328
#[test]
fn the_payload_of_a_try_is_matched_as_what_it_is() {
    let carriers = "enum Bad { Bad, } enum Mode { On, Off, } struct Pair[A, B] { left: A, right: B, } \
        verb array() -> Result[Array[Int, 2], Bad] { return Ok(Array[Int, 2]()); } \
        verb pair() -> Result[Pair[Int, Int], Bad] { \
            return Ok(Pair[Int, Int] { left: 1, right: 2, }); } \
        verb number() -> Result[Int, Bad] { return Ok(1); } \
        verb mode() -> Result[Mode, Bad] { return Ok(Mode.On); } \
        verb nested() -> Result[Result[Int, Bad], Bad] { return Ok(Ok(1)); }";
    let variants = "Result.Ok(_) => 1, Result.Err(_) => 2,";
    let modes = "Mode.On => 1, Mode.Off => 2,";
    for (call, arms, expected) in [
        ("array()", variants, "E1045"),
        ("pair()", variants, "E1045"),
        ("number()", variants, "E1045"),
        ("mode()", variants, "E1045"),
        ("nested()", variants, "accepted"),
        ("mode()", modes, "accepted"),
        ("array()", "Result.Ok(_) => 1, _ => 2,", "E1048"),
    ] {
        for subject in
            [format!("erg x = {call}?; return Ok(case abs x"), format!("return Ok(case {call}?")]
        {
            let label = format!("{subject} {{ {arms} }});");
            let source = format!("{carriers} verb ask() -> Result[Int, Bad] {{ {label} }}");
            assert_program(&label, &source, expected);
        }
    }
}

/// A type parameter with the name of an enum has no variants, no values to compare and no `Err`
/// payload of the declared enum.
/// REQ-TYPE-0081, REQ-TYPE-0085
#[test]
fn a_type_parameter_with_the_name_of_an_enum_is_no_enum() {
    let every = "return case abs x { Mode.On => 1, Mode.Off => 2, };";
    let some = "return case abs x { Mode.On => 1, _ => 2, };";
    let same = "if x == y { return 1; } return 2;";
    let variant = "if x == Mode.On { return 1; } return 2;";
    for (label, body, rejected) in
        [("every", every, "E1045"), ("some", some, "E1048"), ("same", same, "E1025")]
            .into_iter()
            .chain([("variant", variant, "E1031")])
    {
        for (parameters, expected) in [("", "accepted"), ("[Mode]", rejected), ("[T]", "accepted")]
        {
            let verb = format!(
                "enum Mode {{ On, Off, }} \
                 verb ask{parameters}(abs x: Mode, abs y: Mode) -> Int {{ {body} }}"
            );
            assert_program(&format!("{label}{parameters}"), &verb, expected);
        }
    }
    for (parameters, expected) in [("", "accepted"), ("[Mode]", "E1025")] {
        let verb = format!(
            "enum Mode {{ On, Off, }} verb fail() -> Result[Int, Mode] {{ return Err(Mode.On); }} \
             verb ask{parameters}(dat x: Mode) -> Result[Int, Mode] {{ return Ok(fail()?); }}"
        );
        assert_program(&format!("try{parameters}"), &verb, expected);
    }
}

/// An enum of the program that is called `Bool` answers no condition, no guard and no logical
/// operator, and it is compared as an enum.
/// REQ-TYPE-0085
#[test]
fn an_enum_named_bool_answers_nothing() {
    for (label, body, expected) in [
        ("condition", "if x { return 1; } return 2;", "E1063"),
        ("guard", "return case n { 1 if x => 1, _ => 2, };", "E1063"),
        ("not", "if !x { return 1; } return 2;", "E1025"),
        ("and", "if x && x { return 1; } return 2;", "E1025"),
        ("literal", "return case x { true => 1, _ => 2, };", "E1048"),
        ("equality", "if x == Bool.No { return 1; } return 2;", "accepted"),
        ("variants", "return case x { Bool.No => 1, Bool.Yes => 2, };", "accepted"),
    ] {
        let verb = format!(
            "enum Bool {{ No, Yes, }} verb ask(erg x: Bool, erg n: Int) -> Int {{ {body} }}"
        );
        assert_program(label, &verb, expected);
    }
}
