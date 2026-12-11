//! A read of a conditional value reads what the arm that is taken names or
//! makes (ADR-0133, REQ-CG-0036): an owner is observed by the read of a scalar
//! and keeps what it holds, and a value that an arm makes ends in that arm.
//! Each program runs on every back end that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Row` prints its number when it ends.
const VERBS: &str = r#"
struct Row { count: Int, erg t: Buffer, }
struct Two { erg l: Row, erg r: Row, n: Int, }
perform Drop for Row { verb drop(ins self: Row) { println(int: 0 - self.count); } }
verb row(erg n: Int) -> Row { return Row { count: n, t: Buffer[n], }; }
verb two(erg n: Int) -> Two { return Two { l: row(n: n), r: row(n: n + 1), n: n, }; }
verb id(erg n: Int) -> Int { return n; }
verb said(erg n: Int) -> Int { println(int: n); return n; }
verb array(erg n: Int) -> Array[Int, 2] { erg a = Array[Int, 2](); a[1] = n; return a; }
verb lent(ins p: Row, ins q: Row, erg k: Int) -> Int { return (case k { 1 => p, _ => q, }).count; }
verb seen(abs p: Row, abs q: Row, erg k: Int) -> Int { return (if k == 1 { p } else { q }).count; }
verb given(abs p: Row, abs q: Row, erg k: Int) -> Int { return (case k { 1 => p, _ => q, }).count + 100; }
"#;

/// Runs `body` with the owners `p`, of number 8, and `q`, of number 9, and `k`
/// 1; they end after it.
fn assert_run(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb main() -> Int {{ erg k = 1; erg p = row(n: 8); erg q = row(n: 9); {body} return 0; }}\n"
    );
    let expected = format!("{expected} -9 -8");
    assert_prints(&format!("read-{label}"), &source, expected.trim());
}

/// REQ-CG-0036
#[test]
fn a_scalar_read_only_observes_the_owner_of_the_arm() {
    let read = "(case k { 1 => p, _ => q, }).count";
    for (label, body, expected) in [
        ("print", format!("println(int: {read}); println(int: p.count);"), "8 8"),
        ("condition", format!("if {read} == 8 {{ println(int: 5); }}"), "5"),
        ("operand", format!("erg z = 1 + {read}; println(int: z);"), "9"),
        ("argument", format!("println(int: id(n: {read}) + 1);"), "9"),
        ("typed", format!("erg z: Int = {read}; println(int: z);"), "8"),
        ("assigned", format!("erg z = 2; z = {read}; z += {read}; println(int: z);"), "16"),
        ("field", format!("erg r = Two {{ l: row(n: 1), r: row(n: 2), n: {read}, }}; println(int: r.n);"), "8 -2 -1"),
        ("if", "println(int: (if k == 2 { p } else { q }).count);".to_owned(), "9"),
        ("typed-if", "erg z: Int = (if k == 2 { p } else { q }).count; println(int: z);".to_owned(), "9"),
        ("same", "println(int: (case k { 1 => p, _ => p, }).count);".to_owned(), "8"),
        ("same-if", "println(int: (if k == 1 { p } else { p }).count);".to_owned(), "8"),
        ("else-if", "println(int: (if k == 5 { p } else if k == 1 { q } else { p }).count);".to_owned(), "9"),
        ("nested", "println(int: ((if k == 1 { case k { 2 => q, _ => p, } } else { q })).count);".to_owned(), "8"),
        ("block", "println(int: (if k == 1 { erg s = row(n: 3); println(int: s.count); p } else { q }).count);".to_owned(), "3 -3 8"),
        ("loop", format!("for erg i: Int in 0..2 {{ println(int: {read}); }}"), "8 8"),
        ("frozen", format!("abs v = ref p; println(int: {read} + v.count);"), "16"),
        ("lent", "println(int: lent(p: ins p, q: ins q, k: k));".to_owned(), "8"),
        ("seen", "println(int: seen(p: abs p, q: abs q, k: 2));".to_owned(), "9"),
        ("given", "println(int: given(p: abs p, q: abs q, k: 2));".to_owned(), "109"),
        ("discarded", format!("{read};"), ""),
    ] {
        assert_run(label, &body, expected);
    }
}

/// REQ-CG-0036, REQ-CLEAN-0040
#[test]
fn a_value_that_an_arm_makes_ends_in_that_arm() {
    for (label, body, expected) in [
        (
            "mixed",
            "println(int: (case k { 1 => p, _ => row(n: 3), }).count); k = 2; \
println(int: (case k { 1 => p, _ => row(n: 3), }).count);",
            "8 -3 3",
        ),
        ("fresh", "println(int: (if k == 1 { row(n: 3) } else { row(n: 4) }).count);", "-3 3"),
        (
            "literal",
            "println(int: (if k == 1 { Row { count: 5, t: Buffer[1], } } else { row(n: 4) }).count);",
            "-5 5",
        ),
        (
            "fields",
            "erg w = two(n: 1); println(int: (case k { 1 => w.l, _ => w.r, }).count);",
            "1 -2 -1",
        ),
        (
            "elements",
            "erg a = Array[Row, 2](); a[0] = row(n: 4); a[1] = row(n: 5); \
println(int: (if k == 1 { a[1] } else { a[0] }).count);",
            "0 0 5 -5 -4",
        ),
        (
            "payload",
            "erg o = Option[Row].Some(row(n: 6)); \
println(int: (case abs o { Option.Some(n) => n, Option.None => q, }).count);",
            "6 -6",
        ),
        (
            "element-of",
            "erg a = Array[Int, 2](); a[1] = 7; erg b = Array[Int, 2](); \
println(int: (if k == 1 { a } else { b })[k]);",
            "7",
        ),
        (
            "acting index",
            "erg a = Array[Int, 2](); a[1] = 7; erg b = Array[Int, 2](); \
println(int: 10 + (if said(n: k) == 1 { a } else { b })[said(n: 1)] + (case k { 1 => b, _ => a, })[said(n: 0)]);",
            "1 1 0 17",
        ),
        (
            "acting element",
            "println(int: (if said(n: k) == 2 { array(n: 3) } else { array(n: 4) })[said(n: 1)]);",
            "1 1 4",
        ),
        (
            "taken",
            "erg w = (if k == 1 { two(n: 1) } else { two(n: 5) }).l; println(int: w.count);",
            "-2 1 -1",
        ),
    ] {
        assert_run(&format!("fresh-{label}"), body, expected);
    }
}

/// What an action of the statement does is done once and found once, however the statement is
/// rewritten: the owner that an index replaces ends where it is replaced.
/// REQ-CG-0036, REQ-CG-0038
#[test]
fn what_acts_is_written_once() {
    let arrays = "erg a = Array[Int, 2](); a[1] = 7; erg b = Array[Int, 2](); erg x = row(n: 3);";
    let index = "if k < 5 { x = row(n: 4); 1 } else { x = row(n: 5); 0 }";
    assert_run(
        "once-chosen",
        &format!("{arrays} println(int: (if k == 1 {{ a }} else {{ b }})[{index}]);"),
        "-3 7 -4",
    );
    assert_run(
        "once-dropped",
        &format!(
            "{arrays} println(int: (case k {{ 1 => a, _ => b, }})[if k < 5 {{ drop(x); 1 }} else {{ drop(x); 0 }}]);"
        ),
        "-3 7",
    );
    let both = "k == 1 && said(n: 2) == 2 || said(n: 3) == 3";
    assert_run(
        "once-logical",
        &format!(
            "println(int: (if {both} {{ p }} else {{ q }}).count); if {both} && k == 1 {{ println(int: 6); }}"
        ),
        "2 8 2 6",
    );
}

/// An arm of a value holds statements of every kind before its value.
///
/// REQ-PARSE-0007
#[test]
fn an_arm_of_a_value_begins_with_an_if_statement() {
    for (label, body, expected) in [
        (
            "then",
            "erg x = if k == 1 { if k == 1 { k = 3; } k + 1 } else { 2 }; println(int: x);",
            "4",
        ),
        (
            "else",
            "erg x = if k == 2 { 1 } else { if k == 2 { k = 3; } else { k = 4; } erg z = k; z + 1 }; println(int: x);",
            "5",
        ),
        (
            "after",
            "erg x = if k == 1 { erg z = 4; if k == 1 { z = 6; } z + k } else { 2 }; println(int: x);",
            "7",
        ),
        (
            "terminated",
            "erg x = if k == 1 { if k == 1 { k = 4; }; k + 1 } else { 2 }; println(int: x);",
            "5",
        ),
        (
            "value",
            "erg x = if k == 1 { if k == 1 { 3 } else { 4 } } else { 2 }; println(int: x);",
            "3",
        ),
        (
            "operand",
            "erg x = if k == 1 { if k == 1 { 3 } else { 4 } + 5 } else { 2 }; println(int: x);",
            "8",
        ),
        (
            "case",
            "erg x = case k { 1 => { if k == 1 { k = 3; } k + 1; }, _ => 2, }; println(int: x);",
            "4",
        ),
        ("printed", "println(int: case k { 1 => { k = 22; k % 9; }, _ => { 2; }, });", "4"),
    ] {
        assert_run(&format!("arm-{label}"), body, expected);
    }
}
