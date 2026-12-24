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
