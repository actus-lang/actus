//! `ref` of a conditional value observes what the arm that is taken names
//! (ADR-0146, REQ-VIEW-0109): the arm does not hand its owner over, and the
//! owner is frozen while the view lives. Each program runs on every back end
//! that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct Row { count: Int, erg t: Buffer, }
struct Held { abs row: Row, n: Int, }
verb row(erg n: Int) -> Row { return Row { count: n, t: Buffer[n], }; }
verb seen(abs p: Row, abs q: Row, erg k: Int) -> Int { abs v = ref if k == 1 { p } else { q }; return v.count; }
verb held(abs p: Row, abs q: Row, erg k: Int) -> Int { erg h = Held { row: if k == 1 { p } else { q }, n: 2, }; return h.row.count; }
"#;

/// REQ-VIEW-0109, REQ-CG-0011
#[test]
fn a_view_of_a_conditional_observes_the_owner_that_the_arm_names() {
    for (label, body, expected) in [
        (
            "case",
            "abs v = ref case k { 1 => p, _ => q, }; println(int: v.count); println(int: p.count);",
            "8 8",
        ),
        (
            "if",
            "abs v = ref if k == 2 { p } else { q }; println(int: v.count); println(int: q.count);",
            "9 9",
        ),
        ("typed", "abs v: Row = ref if k == 1 { p } else { q }; println(int: v.count);", "8"),
        (
            "field",
            "abs v = ref (if k == 1 { p } else { q }).t; println(int: buffer_length(buffer: abs v));",
            "8",
        ),
        (
            "nested",
            "abs v = ref if k == 1 { case k { 2 => p, _ => q, } } else { p }; println(int: v.count);",
            "9",
        ),
        ("mixed-ref", "abs v = ref if k == 1 { ref p } else { q }; println(int: v.count);", "8"),
        (
            "scalar",
            "erg x = 4; erg y = 5; abs v = ref if k == 1 { x } else { y }; println(int: v);",
            "4",
        ),
        (
            "inner",
            "abs v = ref if k == 1 { erg s = row(n: 3); s } else { row(n: 4) }; println(int: v.count);",
            "3",
        ),
        ("views", "println(int: seen(p: abs p, q: abs q, k: 2));", "9"),
        ("field-of-literal", "println(int: held(p: abs p, q: abs q, k: 2));", "9"),
    ] {
        let source = format!(
            "{VERBS}\nverb main() -> Int {{ erg k = 1; erg p = row(n: 8); erg q = row(n: 9); {body} return 0; }}\n"
        );
        assert_prints(&format!("observed-{label}"), &source, expected);
    }
}

const DROPPING: &str = r#"
struct Sum { count: Int, erg t: Buffer, }
perform Drop for Sum { verb drop(ins self: Sum) { println(int: 0 - self.count); } }
verb sum(erg n: Int) -> Sum { return Sum { count: n, t: Buffer[1], }; }
"#;

/// Each arm is a block, whose value is written with a `;`. The owner that the arm names is only
/// lent: every owner is released once, in the reverse order of the declarations, after the
/// verb used it again.
/// REQ-VIEW-0118, REQ-VIEW-0109
#[test]
fn a_view_of_a_case_observes_the_owner_that_a_block_arm_names() {
    for (label, value, expected) in [
        ("blocks", "case k { 1 => { a; }, _ => { b; }, }", "4 4 -6 -5 -4"),
        ("mixed", "case k { 2 => b, _ => { a; }, }", "4 4 -6 -5 -4"),
        ("statements", "case k { 1 => { println(int: 1); a; }, _ => { b; }, }", "1 4 4 -6 -5 -4"),
        (
            "nested",
            "case k { 1 => { case j { 1 => { b; }, _ => { c; }, }; }, _ => { a; }, }",
            "6 4 -6 -5 -4",
        ),
        (
            "if-tail",
            "case k { 1 => { if j == 1 { a; } else if j == 2 { b; } else { c; } }, _ => { a; }, }",
            "5 4 -6 -5 -4",
        ),
        (
            "leaving",
            "case k { 1 => { if j == 1 { return 0; } else { c; } }, _ => { a; }, }",
            "6 4 -6 -5 -4",
        ),
        (
            "in-an-if",
            "if j == 2 { case k { 1 => { b; }, _ => { a; }, } } else { c }",
            "5 4 -6 -5 -4",
        ),
        (
            "made",
            "case k { 1 => { erg d = sum(n: 9); d; }, _ => { sum(n: 8); }, }",
            "9 -9 4 -6 -5 -4",
        ),
    ] {
        let source = format!(
            "{DROPPING}verb main() -> Int {{ erg k = 1; erg j = 2; erg a = sum(n: 4); \
             erg b = sum(n: 5); erg c = sum(n: 6); {{ abs w = ref {value}; println(int: w.count); }} \
             println(int: a.count); return 0; }}\n"
        );
        assert_prints(&format!("observed-block-{label}"), &source, expected);
    }
    let field = format!(
        "{DROPPING}verb main() -> Int {{ erg k = 1; erg a = sum(n: 4); erg b = sum(n: 5); \
         {{ abs t = ref case k {{ 1 => {{ a.t; }}, _ => {{ b.t; }}, }}; \
         println(int: buffer_length(buffer: abs t)); }} println(int: a.count); return 0; }}\n"
    );
    assert_prints("observed-block-field", &field, "1 4 -5 -4");
}

/// The pattern of a `case` that observes its subject binds observers, so an arm that names a part
/// of one observes that part, as it does with `ref`; the subject keeps the part. The
/// pattern of a `case dat` binds owners, and a part of one leaves the arm.
///
/// GitHub issue #303.
/// REQ-VIEW-0109, REQ-VIEW-0118
#[test]
fn an_arm_observes_the_part_of_a_payload_that_it_names() {
    let program = r#"
struct Pair { erg left: Row, erg right: Row, n: Int, }
struct Shown { abs row: Row, }
perform Drop for Row { verb drop(ins self: Row) { println(int: 0 - self.count); } }
verb pair(erg n: Int) -> Result[Pair, Int] { if n > 90 { return Err(n); } return Ok(Pair { left: row(n: n), right: row(n: n + 1), n: n, }); }
verb main() -> Int {
    erg other = row(n: 9);
    erg r = pair(n: 5);
    { abs v = ref case abs r { Result.Ok(t) => t.left, Result.Err(_) => other, }; println(int: v.count); }
    { abs v = ref case r { Result.Ok(t) => { if t.n == 5 { t.right; } else { t.left; } }, Result.Err(_) => other, }; println(int: v.count); }
    { erg s = Shown { row: case abs r { Result.Ok(t) => t.right, Result.Err(_) => other, }, }; println(int: s.row.count); }
    { abs v = ref case abs r { Result.Ok(t) => t.n, Result.Err(_) => 4, }; println(int: v); }
    { abs v = ref case dat r { Result.Ok(t) => t.left, Result.Err(_) => row(n: 1), }; println(int: v.count); }
    println(int: 100);
    return 0;
}
"#;
    assert_prints("payload-parts", &format!("{VERBS}{program}"), "5 6 6 5 -6 5 -5 100 -9");
}

/// A call and `raw_slice` lend a participant, and so does the payload that `?` takes out. Beside an
/// arm that names, holds or makes a participant, the reader has the one of the arm that is taken, and
/// what an arm made is released once.
///
/// REQ-CG-0081, REQ-CG-0085
#[test]
fn a_lent_participant_stands_beside_any_arm() {
    let program = r#"
perform Drop for Row { verb drop(ins self: Row) { println(int: 0 - self.count); } }
enum No { No, }
verb lent(abs p: Row) -> abs Row { return p; }
verb found(abs p: Row) -> Result[abs Row, No] { return Result[abs Row, No].Ok(p); }
verb act(abs p: Row, abs h: Held, erg c: Bool) -> Result[Int, No] {
    println(int: (if c { lent(p: abs p) } else { row(n: 4) }).count);
    { abs v = ref if c { lent(p: abs p) } else { h.row }; println(int: v.count); }
    { erg s = Held { row: if c { h.row } else { lent(p: abs p) }, n: 1, }; println(int: s.row.count); }
    { abs t = ref if c { raw_slice(buffer: abs p.t, start: 0, length: 1) } else { h.row.t }; println(int: buffer_length(buffer: abs t)); }
    case c { true => found(p: abs p)?, false => row(n: 5), };
    return Result[Int, No].Ok(0);
}
verb main() -> Int {
    erg a = row(n: 2);
    erg b = row(n: 3);
    { erg h = Held { row: b, n: 1, };
      for erg turn in 0..2 { erg r = act(p: abs a, h: abs h, c: turn == 0); println(int: case abs r { Result.Ok(k) => k, Result.Err(_) => 9, }); } }
    println(int: a.count);
    return 0;
}
"#;
    assert_prints(
        "lent-beside-arms",
        &format!("{VERBS}{program}"),
        "2 2 3 1 0 -4 4 3 2 3 -5 0 2 -3 -2",
    );
}
