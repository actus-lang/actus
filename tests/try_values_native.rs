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

/// The program of [`a_step_takes_the_type_of_the_place_that_its_value_is_written_for`].
fn stepped(body: &str) -> String {
    format!(
        "struct W {{ erg a: u8, }}
enum One[T] {{ Some(T), }}
verb p(erg x: Int) -> Result[u8, Int] {{ println(int: 100 + x); if x == 0 {{ return Err(5); }} return Ok(7); }}
verb both(erg a: u8, erg b: u8) -> u8 {{ return a * 10u8 + b; }}
verb run(erg c: Bool, erg k: Int) -> Result[u8, Int] {{ erg z: u8 = 1; {body} return Ok(z); }}
verb show(erg c: Bool, erg k: Int) {{
    erg r = run(c: c, k: k);
    println(int: case dat r {{ Result.Ok(n) => n as Int, Result.Err(e) => 0 - e, }});
}}
verb main() -> Int {{ show(c: true, k: 1); show(c: true, k: 0); show(c: false, k: 2); return 0; }}
"
    )
}

/// GitHub issue #350: a value that is written before a `?`, or whose arm holds one, is a step of
/// its own, and a number in it still takes the type of the place that the program wrote it for.
///
/// REQ-TYPE-0079, REQ-CG-0038
#[test]
fn a_step_takes_the_type_of_the_place_that_its_value_is_written_for() {
    let tried = "if c { p(x: k)? } else { 3 }";
    let nested = "if c { if k == 9 { 4 } else { p(x: k)? } } else { 3 }";
    for (label, body, expected) in [
        ("right", format!("z = z + {tried};"), "101 8 100 -5 4"),
        ("left", format!("z = ({tried}) + z;"), "101 8 100 -5 4"),
        ("before", format!("z = ({tried}) + p(x: 3)?;"), "101 103 14 100 -5 103 10"),
        ("untried", "z = (if c { 4 } else { 3 }) + p(x: k)?;".to_owned(), "101 11 100 -5 102 10"),
        ("literals", "z += z + if c { p(x: k)?; 4 } else { 3 };".to_owned(), "101 6 100 -5 5"),
        ("nested", format!("z = {nested};"), "101 7 100 -5 3"),
        ("chosen", format!("z = case c {{ true => {nested}, false => 3, }};"), "101 7 100 -5 3"),
        ("deep", format!("z = (1 + (z + {tried})) * 2;"), "101 18 100 -5 10"),
        ("declared", format!("erg y: u8 = z + {tried}; z = y;"), "101 8 100 -5 4"),
        ("field", format!("erg w = W {{ a: z + {tried}, }}; z = w.a;"), "101 8 100 -5 4"),
        (
            "payload",
            format!("erg o = One[u8].Some({nested}); z = case dat o {{ One.Some(v) => v, }};"),
            "101 7 100 -5 3",
        ),
        (
            "argument",
            "z = both(a: z + if c { 4 } else { 3 }, b: if k == 0 { return Err(5); } else { 2 });"
                .to_owned(),
            "52 -5 42",
        ),
        ("returned", format!("return Ok(z + {tried});"), "101 8 100 -5 4"),
        ("range", format!("for erg i: u8 in 0..(z + {tried}) {{ z += i; }}"), "101 29 100 -5 7"),
    ] {
        assert_prints(&format!("step-{label}"), &stepped(&body), expected);
    }
}

/// REQ-TYPE-0079, REQ-TYPE-0056
#[test]
fn a_number_that_the_place_of_a_step_cannot_hold_is_rejected_where_it_stands() {
    for (body, expected) in [
        ("z = z + if c { p(x: k)? } else { 300 };", "error[E1068]"),
        ("z = if c { if k == 9 { 400 } else { p(x: k)? } } else { 3 };", "error[E1068]"),
        ("erg i: u16 = 1; i = i + if c { p(x: k)? } else { 3 };", "error[E1025]"),
        ("erg y = z + if c { p(x: k)? } else { 3 }; z = y;", "error[E1025]"),
    ] {
        let report = checked_runs::check_error(&[("src/main.act", &stepped(body))]);
        assert!(report.contains(expected), "{body}: {report}");
    }
}

/// The program of [`a_constructor_before_a_try_takes_the_type_of_the_place_that_it_is_written_for`].
fn constructed(body: &str) -> String {
    format!(
        "struct Node {{ erg id: Int, }}
perform Drop for Node {{ verb drop(ins self: Node) {{ println(int: self.id + 100); }} }}
struct Two {{ erg r: Result[Int, Int], b: Int, }}
struct Pair {{ x: Result[Node, Int], y: Result[Node, Int], }}
enum Kind {{ Held(Result[Int, Int], Int), Free, }}
verb p(erg x: Int) -> Result[Int, Int] {{ println(int: x); if x == 0 {{ return Err(5); }} return Ok(x + 1); }}
verb made(erg id: Int) -> Node {{ return Node {{ id: id, }}; }}
verb value(dat r: Result[Int, Int]) -> Int {{ return case dat r {{ Result.Ok(a) => a, Result.Err(e) => 0 - e, }}; }}
verb run(erg k: Int) -> Result[Int, Int] {{ {body} }}
verb show(erg k: Int) {{ erg r = run(k: k); println(int: value(r: dat r)); }}
verb main() -> Int {{ show(k: 2); show(k: 0); return 0; }}
"
    )
}

/// An `Ok` or an `Err` that is written before a `?` is a step of its own, and it still takes the
/// type of the field, the payload or the arm that the program wrote it for. What it holds is
/// released once when the `?` leaves.
///
/// REQ-TYPE-0079, REQ-TYPE-0015
#[test]
fn a_constructor_before_a_try_takes_the_type_of_the_place_that_it_is_written_for() {
    let kind = "return Ok(case dat z { Kind.Held(r, b) => value(r: dat r) + b, Kind.Free => 0, });";
    let first = "return Ok(case abs z.x { Result.Ok(n) => n.id, Result.Err(e) => e, });";
    for (label, body, expected) in [
        ("ok", "erg z = Two { r: Ok(3), b: p(x: k)?, }; return Ok(value(r: dat z.r));".into(), "2 3 0 -5"),
        ("err", "erg z = Two { r: Err(3), b: p(x: k)?, }; return Ok(value(r: dat z.r));".into(), "2 -3 0 -5"),
        (
            "arm",
            "erg z = Two { r: if k == 2 { Ok(4) } else { Err(6) }, b: p(x: k)?, }; return Ok(value(r: dat z.r));".into(),
            "2 4 0 -5",
        ),
        ("payload", format!("erg z = Kind.Held(Ok(3), p(x: k)?); {kind}"), "2 6 0 -5"),
        ("nested", "erg z: Result[Two, Int] = Ok(Two { r: Ok(3), b: p(x: k)?, }); return Ok(case abs z { Result.Ok(t) => t.b, Result.Err(e) => e, });".into(), "2 3 0 -5"),
        (
            "owner",
            format!("erg z = Pair {{ x: Ok(made(id: 1)), y: Ok(Node {{ id: p(x: k)?, }}), }}; {first}"),
            "2 103 101 1 0 101 -5",
        ),
    ] as [(&str, String, &str); 6] {
        assert_prints(&format!("constructed-{label}"), &constructed(&body), expected);
    }
}

/// REQ-TYPE-0079, REQ-TYPE-0015
#[test]
fn a_constructor_before_a_try_without_a_place_that_names_its_type_is_rejected() {
    for (body, expected) in [
        ("erg z = Ok(Two { r: Ok(3), b: p(x: k)?, }); return Ok(1);", "error[E1067]"),
        ("erg z = Two { r: Ok(true), b: p(x: k)?, }; return Ok(1);", "error[E1043]"),
    ] {
        let report = checked_runs::check_error(&[("src/main.act", &constructed(body))]);
        assert!(report.contains(expected), "{body}: {report}");
    }
}
