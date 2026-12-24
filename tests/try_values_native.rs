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
verb show(abs r: Result[Int, Int]) { println(int: case abs r { Result.Ok(v) => v, Result.Err(e) => 0 - e, }); }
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

/// REQ-CLEAN-0096, REQ-CLEAN-0048, REQ-CLEAN-0050
#[test]
fn a_try_in_the_if_that_ends_an_arm_hands_its_payload_over() {
    let held = "erg held = Buffer[4]; println(int: buffer_length(buffer: abs held));";
    let arms = [
        ("both", "if c == 1 { node(n: A)?; } else { node(n: 7)?; }"),
        ("one", "if c == 1 { node(n: A)?; } else { Node { id: 8, bytes: Buffer[1], }; }"),
        (
            "chain",
            "if c == 2 { node(n: 6)?; } else if load(n: c)? == 1 { node(n: A)?; } else { node(n: 7)?; }",
        ),
        (
            "nested",
            "erg first = node(n: 3)?; if c == 1 { if first.id == 3 { node(n: A)?; } else { first; } } else { node(n: 7)?; }",
        ),
        ("leaving", "if c == 2 { return Err(44); } else { node(n: A)?; }"),
    ];
    let places = [
        ("owner", "erg x = case c { 9 => node(n: 9)?, _ => { ARM } }; println(int: x.id);"),
        ("view", "abs x = ref case c { 9 => node(n: 9)?, _ => { ARM } }; println(int: x.id);"),
        (
            "assigned",
            "erg x = Node { id: 1, bytes: Buffer[1], }; x = case c { 9 => node(n: 9)?, _ => { ARM } }; println(int: x.id);",
        ),
    ];
    for (place, body) in places {
        for (arm, text) in arms {
            for (made, expected) in [("5", "4 5 70"), ("500", "4 500")] {
                let body = format!("{held} {}", body.replace("ARM", &text.replace('A', made)));
                assert_run(&format!("arm-if-{place}-{arm}-{made}"), &body, expected);
            }
        }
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

/// GitHub issue #338: the place that is assigned receives the value of the arm that is taken, so
/// it gives a literal in another arm its type, also when an arm takes its value out of a `?`.
///
/// REQ-CLEAN-0047, REQ-TYPE-0056, REQ-CG-0038
#[test]
fn an_assigned_place_gives_the_arms_of_a_conditional_with_a_try_their_type() {
    let source = |body: &str| {
        format!(
            "struct W {{ erg a: u8, }}
verb p(erg x: Int) -> Result[u8, Int] {{ if x == 0 {{ return Err(5); }} return Ok(7); }}
verb at(erg i: u32) -> u32 {{ println(string: \"at\"); return i; }}
verb run(erg c: Bool, erg k: Int) -> Result[Int, Int] {{
    erg z: u8 = 1;
    erg w = W {{ a: 1u8, }};
    erg t = Array[u8, 2]();
    {body}
    return Ok(z as Int * 100 + w.a as Int * 10 + t[1u32] as Int);
}}
verb show(erg c: Bool, erg k: Int) {{
    erg r = run(c: c, k: k);
    println(int: case dat r {{ Result.Ok(n) => n, Result.Err(e) => 0 - e, }});
}}
verb main() -> Int {{ show(c: true, k: 1); show(c: true, k: 0); show(c: false, k: 1); return 0; }}
"
        )
    };
    let chosen = "if c { p(x: k)? } else { 3 }";
    let matched = "case c { true => p(x: k)?, false => 3, }";
    for (label, body, expected) in [
        ("place", format!("z = {chosen};"), "710 -5 310"),
        ("field", format!("w.a = {chosen};"), "170 -5 130"),
        ("element", format!("t[1u32] = {chosen};"), "117 -5 113"),
        ("added", format!("z += {chosen};"), "810 -5 410"),
        ("matched", format!("z += {matched};"), "810 -5 410"),
        ("added-field", format!("w.a += {matched};"), "180 -5 140"),
        ("added-element", format!("t[at(i: 1u32)] += {chosen};"), "at 117 at -5 at 113"),
        ("before", "z += if c { z = 2; p(x: k)? } else { 3 };".to_owned(), "810 -5 410"),
        ("last", "z = if c { p(x: k)?; 4 } else { 3 };".to_owned(), "410 -5 310"),
    ] {
        assert_prints(&format!("assigned-try-{label}"), &source(&body), expected);
    }
}
