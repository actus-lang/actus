//! The type of an `if` whose arms leave, stay without a value, or are an `else if`
//! (REQ-OWN-0097, REQ-TYPE-0054).

use crate::explicit_receiver_parity::assert_outcome;

fn in_verb(body: &str) -> String {
    format!(
        "struct P {{ n: Int, }} verb run(erg a: Bool, erg b: Bool) -> Int {{ {body} return 0; }}"
    )
}

/// REQ-OWN-0097
#[test]
fn an_if_has_the_type_of_the_arms_that_stay() {
    for (body, expected) in [
        ("erg v = if a { return 0; P { n: 7, } } else { 5 }; erg n: Int = v;", "accepted"),
        ("erg v = if a { return 0; P { n: 7, } } else { 5 }; erg n = v.n;", "E1031"),
        ("erg v = if a { return 0; 8 } else { 1.5 }; erg n: Int = v;", "E1027"),
        ("erg v = if a { return 0; println(int: 1); } else { 5 }; erg n: Int = v;", "accepted"),
        ("erg v = if a { println(int: 1); } else { 5 };", "E1141"),
        // The condition of an `else if` that leaves is no arm.
        (
            "erg r: Bool = if a { return 1; } else if (if b { return 2; } else { return 3; }) { true } else { false };",
            "accepted",
        ),
        // Where every arm leaves, nothing after the `if` is reached.
        ("erg v = if a { return 0; 5 } else { return 1; }; erg n = v + 1;", "accepted"),
        ("erg v = if a { return 0; } else { return 1; 5 }; erg n = v + 1;", "accepted"),
        ("erg v = if a { return 0; } else { return 1; }; erg n = v + 1;", "E1141"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}

/// An `if` without `else` that ends an arm of a value passed `check`, and no back end built it.
/// REQ-TYPE-0054, REQ-OWN-0097
#[test]
fn an_if_without_else_is_no_value_of_an_arm() {
    for body in [
        "erg v = if a { if b { 5 } } else { 7 };",
        "erg v = if a { 7 } else { if b { 5 } };",
        "erg v = if a { if b { 5; } } else { 7 };",
        "erg v = if a { 7 } else if b { 5 };",
        "println(int: if a { if b { 5 } } else { 7 });",
        "erg w = 1; erg v = if a { if b { w } } else { w };",
    ] {
        assert_outcome(body, &in_verb(body), "E1025");
    }
}

/// The start of a range took the type that the place around the loop expects.
/// REQ-TYPE-0063, REQ-TYPE-0070
#[test]
fn the_start_of_a_range_is_typed_by_the_loop_alone() {
    let body = "erg x: u8 = case a { true => { for erg i in (if b { 1 } else { 2 })..4 { erg y: Int = i; } 5; }, _ => 1, };";
    assert_outcome(body, &in_verb(body), "accepted");
}

/// The type of a place reached the statements before the value of an arm.
/// GitHub issue #286.
/// REQ-TYPE-0063, REQ-TYPE-0059
#[test]
fn a_statement_before_the_value_of_an_arm_is_typed_by_its_own_position() {
    let statements = [
        ("println(int: if b { w } else { 7 });", "accepted"),
        ("println(int: if b { 300 } else { 7 });", "accepted"),
        ("case b { true => 300, _ => 7, };", "accepted"),
        ("cells[if b { 300 } else { 7 }] = 1;", "accepted"),
        ("println(int: case b { true => { w; }, _ => 7, });", "accepted"),
        ("cells[if b { narrow } else { 7 }] = 1;", "E1025"),
    ];
    for (statement, expected) in statements {
        for value in [
            format!("if a {{ {statement} 5 }} else {{ 6 }}"),
            format!("case a {{ true => {{ {statement} 5; }}, _ => 6, }}"),
            format!("case a {{ true => {{ if b {{ {statement} 5; }} else {{ 4; }} }}, _ => 6, }}"),
        ] {
            let body = format!(
                "erg w = 300; erg narrow: u8 = 3; erg cells = Array[u8, 400](); erg x: u8 = {value};"
            );
            assert_outcome(&body, &in_verb(&body), expected);
        }
    }
}

/// An index that is a conditional is judged by its own arms: `7` beside a `u8` is an `Int`, also in
/// an arm whose place is a `u8`, and `7u8` is written for a `u8`.
/// REQ-TYPE-0063, REQ-TYPE-0059
#[test]
fn an_index_has_the_same_type_inside_an_arm_and_outside_of_it() {
    for (literal, expected) in [("7", "E1025"), ("7u8", "accepted")] {
        let write = format!("row[if a {{ w }} else {{ {literal} }}] = 1;");
        for statements in [
            write.clone(),
            format!("erg x: u8 = if a {{ {write} 5 }} else {{ 6 }};"),
            format!("erg x: u8 = case a {{ true => {{ {write} 5; }}, _ => 6, }};"),
        ] {
            let body = format!("erg w: u8 = 3; erg row = Array[Int, 8](); {statements}");
            assert_outcome(&body, &in_verb(&body), expected);
        }
    }
}

/// An arm leaves by what its statements do on every path, not by the last of them.
/// GitHub issue #296.
/// REQ-TYPE-0054, REQ-TYPE-0055, REQ-OWN-0097
#[test]
fn an_arm_that_leaves_by_any_statement_hands_nothing_over() {
    for leaving in [
        "loop { }",
        "loop { return 8; }",
        "{ return 7; }",
        "return 7; note();",
        "if b { return 1; } else { return 2; } note();",
    ] {
        let body = format!(
            "erg x: Int = case a {{ true => {{ if b {{ 1; }} else {{ {leaving} }} }}, _ => 3, }};"
        );
        assert_outcome(&body, &format!("verb note() {{ }} {}", in_verb(&body)), "accepted");
    }
    let body = "erg x: Int = case a { true => { if b { 1; } else { loop { break; } } }, _ => 3, };";
    assert_outcome(body, &in_verb(body), "E1025");
}

/// A type parameter is inferred from the arm that stays, also where an `if` ends it.
/// GitHub issue #297.
/// REQ-TYPE-0061, REQ-OWN-0111
#[test]
fn a_type_parameter_is_inferred_from_the_if_that_ends_an_arm() {
    for value in ["w", "300", "narrow", "1.5", "true"] {
        let body = format!(
            "erg w = 300; erg narrow: u8 = 3; erg n = size(v: case a {{ true => {{ return 9; }}, _ => {{ if b {{ {value}; }} else {{ {value}; }} }}, }});"
        );
        let source = format!("verb size[T](erg v: T) -> Int {{ return 1; }} {}", in_verb(&body));
        assert_outcome(&body, &source, "accepted");
    }
}

/// `byte:` names the type `u8` for whatever it receives.
/// GitHub issue #298.
/// REQ-STD-0009, REQ-TYPE-0063, REQ-TYPE-0056
#[test]
fn a_printed_byte_settles_the_literals_of_a_conditional() {
    for (value, expected) in [
        ("if a { 3 } else { 4 }", "accepted"),
        ("case a { true => { 3; }, _ => 4, }", "accepted"),
        ("if a { narrow } else { 4 }", "accepted"),
        ("if a { 300 } else { 4 }", "E1068"),
        ("if a { w } else { w }", "E1021"),
    ] {
        let body = format!("erg w = 300; erg narrow: u8 = 3; println(byte: {value});");
        assert_outcome(&body, &in_verb(&body), expected);
    }
}
