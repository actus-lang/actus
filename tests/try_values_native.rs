//! The value of a `?` has the type of the payload wherever it stands
//! (ADR-0125). Each program runs on every back end that is built in, under
//! valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Table { k: Array[Int, 3], n: Int, }
struct Saved { last: Result[Int, Int], all: Array[Result[Int, Int], 2], }
verb node(erg n: Int) -> Result[Node, Int] { if n > 100 { return Err(n); } return Ok(Node { id: n, bytes: Buffer[2], }); }
verb row(erg n: Int) -> Result[Array[Int, 3], Int] { erg a = Array[Int, 3](); a[1] = n; return Ok(a); }
verb load(erg n: Int) -> Result[Int, Int] { if n > 100 { return Err(n); } return Ok(n); }
verb show(abs r: Result[Int, Int]) { println(int: case abs r { Result.Ok(v) => v, Result.Err(e) => 0 - e, }); return; }
verb read(abs n: Node) -> Int { return n.id; }
"#;

fn assert_run(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb run(erg c: Int) -> Result[Int, Int] {{ {body} return Ok(70); }}\n\
         verb main() -> Int {{ erg r = run(c: 1); \
         println(int: case dat r {{ Result.Ok(v) => v, Result.Err(v) => v, }}); return 0; }}\n"
    );
    assert_prints(&format!("try-value-{label}"), &source, expected);
}

/// REQ-CLEAN-0048, REQ-CLEAN-0047
#[test]
fn the_value_of_a_conditional_whose_arms_try_has_the_type_of_the_payload() {
    for (label, body, expected) in [
        (
            "case",
            "erg x = case c { 1 => node(n: 5)?, _ => node(n: c)?, }; println(int: x.id + read(n: abs x));",
            "10 70",
        ),
        (
            "if",
            "erg x = if c == 1 { node(n: 5)? } else { node(n: c)? }; println(int: x.id);",
            "5 70",
        ),
        (
            "mixed",
            "erg x = case c { 2 => Node { id: 3, bytes: Buffer[1], }, _ => node(n: 6)?, }; println(int: x.id);",
            "6 70",
        ),
        (
            "failing",
            "erg x = case c { 1 => node(n: 500)?, _ => node(n: c)?, }; println(int: x.id);",
            "500",
        ),
        (
            "array",
            "erg x = case c { 1 => row(n: 5)?, _ => row(n: c)?, }; println(int: x[1]);",
            "5 70",
        ),
    ] {
        assert_run(label, body, expected);
    }
}

/// REQ-CLEAN-0088
#[test]
fn a_place_takes_an_array_that_a_try_yields() {
    for (label, body, expected) in [
        ("inferred", "erg k = row(n: 4)?; println(int: k[1]);", "4 70"),
        (
            "declared",
            "erg k: Array[Int, 3] = row(n: 4)?; k = row(n: 5)?; println(int: k[1]);",
            "5 70",
        ),
        (
            "field",
            "erg t = Table { k: row(n: 6)?, n: 1, }; t.k = row(n: 7)?; println(int: t.k[1]);",
            "7 70",
        ),
        (
            "element",
            "erg a = Array[Array[Int, 3], 2](); a[1] = row(n: 8)?; println(int: a[1][1]);",
            "8 70",
        ),
    ] {
        assert_run(label, body, expected);
    }
}

/// REQ-CG-0015, REQ-TYPE-0015
#[test]
fn a_contextual_result_is_built_at_the_type_of_the_place_that_takes_it() {
    for (label, body, expected) in [
        (
            "element",
            "erg a = Array[Result[Int, Int], 2](); a[0] = Ok(3); a[1] = Err(4); show(r: abs a[0]); show(r: abs a[1]);",
            "3 -4 70",
        ),
        (
            "field",
            "erg s = Saved { last: Ok(1), all: Array[Result[Int, Int], 2](), }; s.all[1] = Err(5); s.last = Ok(6); \
show(r: abs s.all[1]); show(r: abs s.last);",
            "-5 6 70",
        ),
        (
            "index",
            "erg b = Array[Int, 2](); b[if c == 1 { return Err(9); } else { 1 }] = 4; println(int: b[1]);",
            "9",
        ),
    ] {
        assert_run(&format!("context-{label}"), body, expected);
    }
}

/// REQ-OWN-0018, REQ-CLEAN-0046
#[test]
fn a_try_in_the_right_operand_takes_a_result_without_an_owner() {
    for (label, body, expected) in [
        ("and", "erg s = load(n: 4); if c == 1 && s? > 2 { println(int: 9); }", "9 70"),
        ("or", "erg s = load(n: 400); if c == 2 || s? > 2 { println(int: 9); }", "400"),
        ("skipped", "erg s = load(n: 400); if c == 2 && s? > 2 { println(int: 9); }", "70"),
    ] {
        assert_run(&format!("operand-{label}"), body, expected);
    }
}
