//! What a call has taken when a later argument leaves is released once, on the way out
//! (REQ-OWN-0138 in ADR-0129, GitHub issue #399): the values print when they end, and the programs
//! run under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const DECLARED: &str = r#"
struct Page { n: Int, erg b: Buffer, }
perform Drop for Page { verb drop(ins self: Page) { println(int: 0 - self.n); } }
verb page(erg n: Int) -> Page { erg b = Buffer[2]; b[0] = n as u8; return Page { n: n, b: b, }; }
verb ask(erg n: Int) -> Result[Int, Int] { if n > 5 { return Err(n); } return Ok(n); }
"#;

/// Runs `go(k)` for 3, whose arguments stay, and for 7, whose last argument leaves with 70, with
/// parameters of the roles `erg` and `dat`.
fn assert_runs(label: &str, declared: &str, call: &str, expected: &str) {
    for role in ["erg", "dat"] {
        let source = format!(
            "{DECLARED}{}\nverb go(erg k: Int) -> Int {{ return {call}; }}
verb main() -> Int {{ println(int: go(k: 3)); println(int: go(k: 7)); return 0; }}\n",
            declared.replace('@', role)
        );
        assert_prints(&format!("{label}_{role}"), &source, expected);
    }
}

const LEAVES: &str = "if k > 5 { return 70; } else { k }";

/// REQ-OWN-0138, REQ-CLEAN-0091
/// GitHub issue #399
#[test]
fn a_struct_with_a_contract_ends_once_on_both_ways() {
    let take = "verb take(@ p: Page, erg m: Int) -> Int { return p.n + m + p.b[0] as Int; }";
    for made in ["page(n: 1)", "Page { n: 1, b: Buffer[2], }"] {
        let expected = if made.starts_with("page") { "-1 5 -1 70" } else { "-1 4 -1 70" };
        assert_runs("first", take, &format!("take(p: {made}, m: {LEAVES})"), expected);
    }
    assert_runs(
        "nested",
        &format!("{take} verb both(@ p: Page, erg a: Int, @ q: Page) -> Int {{ return a + q.n; }}"),
        &format!("both(p: page(n: 1), a: take(p: page(n: 2), m: {LEAVES}), q: page(n: 3))"),
        "-2 -3 -1 10 -2 -1 70",
    );
}

/// REQ-OWN-0138, REQ-CLEAN-0091
/// GitHub issue #399
#[test]
fn every_kind_of_owner_ends_once_on_both_ways() {
    let take = "verb take(erg l: Int, @ o: Option[Page], @ b: Buffer, @ r: Result[Page, Int], erg m: Int) -> Int
{ return l + m + b[0] as Int; }
verb bytes(erg n: Int) -> Buffer { erg b = Buffer[1]; b[0] = n as u8; return b; }
verb tried(erg n: Int) -> Result[Page, Int] { return Ok(page(n: n)); }";
    let call = format!(
        "take(l: 10, o: Option[Page].Some(page(n: 1)), b: bytes(n: 5), r: tried(n: 2), m: {LEAVES})"
    );
    assert_runs("kinds", take, &call, "-2 -1 18 -2 -1 70");
}

/// REQ-OWN-0138, REQ-CLEAN-0091
/// GitHub issue #399
#[test]
fn a_question_mark_a_break_and_a_continue_release_what_the_call_had_taken() {
    let body = r#"verb take(@ p: Page, erg m: Int) -> Int { return p.n * 10 + m; }
verb tried(erg k: Int) -> Result[Int, Int] {
    return Ok(take(p: page(n: 1), m: if k > 2 { ask(n: k)? } else { k }));
}
verb looped(erg k: Int) -> Int {
    erg sum = 0;
    for erg i in 0..4 {
        sum += take(p: page(n: i), m: if i == k { continue; } else { if i > 2 { break; } else { i } });
    }
    return sum;
}
verb end(erg r: Result[Int, Int]) -> Int { return case r { Result.Ok(n) => n, Result.Err(e) => 100 + e, }; }"#;
    let call = "if k > 5 { end(r: tried(k: k)) } else { end(r: tried(k: k)) + looped(k: 1) }";
    assert_runs("loop", body, call, "-1 0 -1 -2 -3 35 -1 107");
}

/// A new buffer that a verb takes over ends once: in the verb, or on the way out when the argument
/// behind it leaves.
/// REQ-OWN-0038, REQ-OWN-0039, REQ-CLEAN-0091
/// GitHub issue #406
#[test]
fn a_new_buffer_ends_once_on_both_ways() {
    let take =
        "verb take(@ b: Buffer, erg m: Int) -> Int { return buffer_length(buffer: abs b) + m; }
verb any[T](@ b: T, erg m: Int) -> Int { return m; }";
    assert_runs("stays", take, "take(b: Buffer[2], m: take(b: (Buffer[k]), m: k))", "8 16");
    let leaves = format!("take(b: Buffer[2], m: any(b: Buffer[3], m: {LEAVES}))");
    assert_runs("leaves", take, &leaves, "5 70");
}

/// What a call observes stays in its value, and the whole value ends once on both ways, with its
/// contract: `book()` ends with -9, after the page that it holds.
/// REQ-OWN-0138, REQ-CLEAN-0091, REQ-CLEAN-0101
/// GitHub issue #407
#[test]
fn the_whole_value_of_an_observed_part_ends_once_on_both_ways() {
    let body = r#"struct Book { first: Page, erg last: Page, n: Int, row: Array[Page, 2], }
perform Drop for Book { verb drop(ins self: Book) { println(int: 0 - self.n); } }
verb book() -> Book {
    erg row = Array[Page, 2]();
    row[0] = page(n: 3);
    row[1] = page(n: 4);
    return Book { first: page(n: 1), last: page(n: 2), n: 9, row: row, };
}
verb look(abs p: Page, erg m: Int, @ q: Page) -> Int { return p.n * 10 + m + p.b[0] as Int; }"#;
    for (part, stays) in [("first", "14"), ("last", "25"), ("row[1]", "47")] {
        let call = format!("look(p: abs book().{part}, m: {LEAVES}, q: page(n: 5))");
        let expected = format!("0 0 -5 -9 -4 -3 -2 -1 {stays} 0 0 -9 -4 -3 -2 -1 70");
        assert_runs("part", body, &call, &expected);
    }
}
