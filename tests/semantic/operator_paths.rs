//! The right operand of `&&` and `||` runs on one path only, and so does a `?`
//! in it (ADR-0125, REQ-CLEAN-0046): what the two paths leave an owner in.

use crate::explicit_receiver_parity::assert_outcome;

/// `body` in a verb beside `load`, whose result holds a number, and `held`,
/// whose result holds a buffer.
fn in_verb(body: &str) -> String {
    format!(
        "struct Row {{ count: Int, erg t: Buffer, }} \
         verb load() -> Result[Int, Int] {{ return Result[Int, Int].Ok(1); }} \
         verb held() -> Result[Row, Int] {{ return Result[Row, Int].Ok(Row {{ count: 1, t: Buffer[1], }}); }} \
         verb run(erg c: Bool) -> Result[Int, Int] {{ \
         {body} return Result[Int, Int].Ok(0); }}"
    )
}

/// REQ-OWN-0018, REQ-CLEAN-0046, REQ-OWN-0111
#[test]
fn a_try_in_the_right_operand_hands_a_result_over_on_one_path() {
    for (body, expected) in [
        ("erg s = load(); if c && s? > 2 { return Result[Int, Int].Ok(1); }", "accepted"),
        ("erg s = load(); if c || s? > 2 { return Result[Int, Int].Ok(1); }", "accepted"),
        ("erg s = load(); erg x = c && s? > 2;", "accepted"),
        ("erg s = load(); if c && s? > 2 { return Result[Int, Int].Ok(1); } erg t = s;", "E1005"),
        ("erg h = held(); if c && h?.count > 2 { return Result[Int, Int].Ok(1); }", "E1061"),
        ("erg h = held(); if c || h?.count > 2 { return Result[Int, Int].Ok(1); }", "E1061"),
        // An arm of an `if` is a path of its own: the arm that does not hand it over releases it.
        ("erg s = load(); erg x = if c { s? } else { 0 };", "accepted"),
        ("erg s = load(); erg x = if c { s? } else { 0 }; erg t = s;", "E1173"),
        ("erg x = if c { load()? } else { 0 };", "accepted"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}

/// The type that is expected of a comparison, `Bool`, is not expected of its
/// operands.
///
/// REQ-TYPE-0036
#[test]
fn a_conditional_operand_of_a_comparison_has_the_type_of_its_arms() {
    for (body, expected) in [
        ("erg x: Bool = (if c { 3 } else { 4 }) == 3;", "accepted"),
        ("erg x: Bool = 3 < (case c { true => 3, false => 4, });", "accepted"),
        ("if (if c { 3 } else { 4 }) == 3 { return Result[Int, Int].Ok(1); }", "accepted"),
        (
            "erg x: Bool = 3 >= (case c { true => { return Result[Int, Int].Ok(1); }, false => { erg v = 1; v; }, });",
            "accepted",
        ),
        ("erg x = c && (if c { 3 } else { 4 }) == 3;", "accepted"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}
