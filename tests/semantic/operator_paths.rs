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

/// REQ-OWN-0018, REQ-CLEAN-0046
#[test]
fn a_try_in_the_right_operand_hands_a_result_over_on_one_path() {
    for (body, expected) in [
        ("erg s = load(); if c && s? > 2 { return Result[Int, Int].Ok(1); }", "accepted"),
        ("erg s = load(); if c || s? > 2 { return Result[Int, Int].Ok(1); }", "accepted"),
        ("erg s = load(); erg x = c && s? > 2;", "accepted"),
        ("erg s = load(); if c && s? > 2 { return Result[Int, Int].Ok(1); } erg t = s;", "E1005"),
        ("erg h = held(); if c && h?.count > 2 { return Result[Int, Int].Ok(1); }", "E1061"),
        ("erg h = held(); if c || h?.count > 2 { return Result[Int, Int].Ok(1); }", "E1061"),
        // An arm of an `if` hands it over as any other branch does.
        ("erg s = load(); erg x = if c { s? } else { 0 };", "E1061"),
        ("erg x = if c { load()? } else { 0 };", "accepted"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}
