//! Every part of a statement is evaluated once, in the order it is written,
//! whether a part beside it is a plain value, a conditional value, a `?` or an
//! `&&` (ADR-0133, REQ-CG-0038 to REQ-CG-0040). Each program runs on every
//! back end that is built in.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_stops};

/// `bump` adds 5 to what it borrows and gives it back, `try_bump` the same in
/// a `Result`, `say` and `yes` print their number.
const VERBS: &str = r#"
struct P { a: Int, b: Int, }
struct Deep { p: P, n: Int, }
enum E { Two(Int, Int), None, }
struct Rows { row: Array[Int, 4], n: Int, }
verb bump(ins x: Int) -> Int { x += 5; return x + 0; }
verb try_bump(ins x: Int) -> Result[Int, Int] { x += 5; return Ok(x + 0); }
verb try_poke(ins p: P) -> Result[Int, Int] { p.a += 5; return Ok(p.a + 0); }
verb fails() -> Result[Int, Int] { return Err(0); }
verb say(erg n: Int) -> Int { println(int: n); return n; }
verb yes(erg n: Int) -> Bool { println(int: n); return true; }
verb seen(abs n: Int) -> Bool { println(int: n); return true; }
verb digits(erg a: Int, erg b: Int, erg d: Int) -> Int { return a * 10000 + b * 100 + d; }
verb shown(abs a: Int, erg b: Int) -> Int { return a * 100 + b; }
verb number(erg b: Bool) -> Int { return if b { 1 } else { 0 }; }
"#;

/// Runs `body` as the body of a verb that returns `Result[Int, Int]`, with
/// `c` 1 and an array whose elements are 0, 10, 20 and so on.
fn assert_run(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{VERBS}\nverb run() -> Result[Int, Int] {{\n    erg c = 1; erg a = Array[Int, 10]();\n    \
         for erg i: Int in 0..10 {{ a[i] = i * 10; }}\n    {body}\n    return Ok(0);\n}}\n\
         verb main() -> Int {{ erg r = run(); \
         return case dat r {{ Result.Ok(v) => v, Result.Err(v) => v, }}; }}\n"
    );
    assert_prints(label, &source, expected);
}

/// REQ-CG-0038
#[test]
fn a_scalar_is_read_where_it_is_written_before_a_try() {
    for (label, body, expected) in [
        (
            "operator",
            "println(int: c); erg x = c + try_bump(x: ins c)? * 10; println(int: x);",
            "1 61",
        ),
        (
            "literal",
            "erg p = P { a: c, b: try_bump(x: ins c)?, }; println(int: p.a * 100 + p.b);",
            "106",
        ),
        (
            "field",
            "erg p = P { a: 1, b: 0, }; erg q = P { a: p.a, b: try_poke(p: ins p)?, }; \
println(int: q.a * 100 + q.b);",
            "106",
        ),
        (
            "nested",
            "erg d = Deep { p: P { a: c, b: 2, }, n: c + try_bump(x: ins c)?, }; \
println(int: d.p.a * 100 + d.n);",
            "107",
        ),
        (
            "payload",
            "erg e = E.Two(c, try_bump(x: ins c)?); println(int: case abs e { E.Two(x, y) => x * 100 + y, E.None => 0, });",
            "106",
        ),
        ("target", "a[c] = try_bump(x: ins c)?; println(int: a[1] * 100 + a[6]);", "660"),
        ("compound", "c += try_bump(x: ins c)?; println(int: c);", "7"),
        (
            "compound-element",
            "a[c] += try_bump(x: ins c)?; println(int: a[1] * 100 + a[6]);",
            "1660",
        ),
        (
            "compound-field",
            "erg p = P { a: 1, b: 0, }; p.a += try_poke(p: ins p)?; println(int: p.a);",
            "7",
        ),
        (
            "element",
            "println(int: c); erg x = a[c] + try_bump(x: ins c)?; println(int: x);",
            "1 16",
        ),
        ("condition", "if c + try_bump(x: ins c)? == 7 { println(int: c); }", "6"),
        ("bounds", "for erg i: Int in c..try_bump(x: ins c)? { println(int: i); }", "1 2 3 4 5"),
        ("comparison", "erg b = c == try_bump(x: ins c)?; println(bool: b);", "false"),
        ("plain", "println(int: c + bump(x: ins c) * 10); println(int: c);", "61 6"),
    ] {
        assert_run(&format!("try-{label}"), body, expected);
    }
}

/// The indexes of an assigned place are parts of the statement, evaluated
/// before its value, and a `?` in one of them leaves before the place changes.
///
/// REQ-CG-0038, REQ-TYPE-0010
#[test]
fn the_indexes_of_an_assigned_place_are_evaluated_in_order() {
    for (label, body, expected) in [
        ("plain", "a[try_bump(x: ins c)?] = 7; println(int: a[6]);", "7"),
        ("part", "a[try_bump(x: ins c)? - 4] = c; println(int: a[2]);", "6"),
        (
            "both",
            "a[try_bump(x: ins c)? - 4] = try_bump(x: ins c)? * 10; println(int: a[2] + c);",
            "121",
        ),
        ("read", "a[c + try_bump(x: ins c)?] = try_bump(x: ins c)?; println(int: a[7]);", "11"),
        (
            "compound",
            "a[try_bump(x: ins c)? - 4] += try_bump(x: ins c)?; println(int: a[2]);",
            "31",
        ),
        (
            "compound-conditional",
            "a[c + try_bump(x: ins c)?] += if c == 6 { try_bump(x: ins c)? } else { 1 }; println(int: a[7]);",
            "81",
        ),
        (
            "path",
            "erg m = Array[Rows, 3](); m[try_bump(x: ins c)? - 4].row[c - try_bump(x: ins c)? + 6] = c; println(int: m[2].row[1]);",
            "11",
        ),
        (
            "conditional",
            "a[if c == 1 { try_bump(x: ins c)? } else { 3 }] = c; println(int: a[6]);",
            "6",
        ),
        (
            "logical",
            "a[if c == 1 && try_bump(x: ins c)? == 6 { 2 } else { 3 }] = c; println(int: a[2]);",
            "6",
        ),
        (
            "arm",
            "erg n = if c == 1 { a[try_bump(x: ins c)?] = 4; a[6] + 1 } else { 2 }; println(int: n);",
            "5",
        ),
        (
            "loop",
            "for erg i in 0..2 { a[try_bump(x: ins c)? - 5] = i; } println(int: a[1] + a[6]);",
            "1",
        ),
        (
            "chosen",
            "erg d = Array[Int, 10](); erg x = (if c == 1 { a } else { d })[try_bump(x: ins c)? - 4]; println(int: x);",
            "20",
        ),
        ("error", "a[say(n: 2) + fails()?] = say(n: 3); println(int: 4);", "2"),
        ("error-value", "a[fails()?] = say(n: 3);", ""),
        ("leaves", "a[if c == 1 { println(int: 8); return Ok(0); } else { 2 }] = say(n: 3);", "8"),
    ] {
        assert_run(&format!("index-{label}"), body, expected);
    }
}

/// What an assigned element is in each program: its declaration, the place with the index `$`,
/// and the same place with the index 1.
const ELEMENTS: [(&str, &str, &str, &str); 5] = [
    ("array", "erg a = Array[u8, 3]();", "a[$]", "a[1]"),
    ("buffer", "erg a = Buffer[3];", "a[$]", "a[1]"),
    ("field", "erg a = Array[Cell, 3]();", "a[$].x", "a[1].x"),
    ("part", "erg a = Grid { cells: Array[Cell, 3](), };", "a.cells[$].x", "a.cells[1].x"),
    ("nested", "erg a = Array[Array[u8, 3], 3]();", "a[$][at(n: 5, i: 1)]", "a[1][1]"),
];

/// The values that an element is given, each of which prints 2 when it is evaluated.
const VALUES: [(&str, &str); 4] = [
    ("call", "said(n: 2)"),
    ("try", "tried(n: 2)?"),
    ("if", "if k == 1 { said(n: 2) } else { 0 }"),
    ("case", "case k { 1 => said(n: 2), _ => 0, }"),
];

/// Makes the values part of the elements with `operator`: a call for each element, and each value
/// for the elements of an array and of a `Buffer`. The element is 7 then, and with an index
/// outside it the program stops, after the value when `value_first` holds.
fn assert_element_order(operator: &str, value_first: bool) {
    for (place, (element, declared, target, read)) in ELEMENTS.into_iter().enumerate() {
        for (made, value) in &VALUES[..if place < 2 { VALUES.len() } else { 1 }] {
            let program = |index: i32| {
                let target = target.replace('$', &format!("at(n: 1, i: {index})"));
                format!(
                    "struct Cell {{ x: u8, }}
struct Grid {{ cells: Array[Cell, 3], }}
verb at(erg n: Int, erg i: Int) -> Int {{ println(int: n); return i; }}
verb said(erg n: u8) -> u8 {{ println(int: n); return n + 5; }}
verb tried(erg n: u8) -> Result[u8, Int] {{ return Ok(said(n: n)); }}
verb run(erg k: Int) -> Result[Int, Int] {{
    {declared} {target} {operator} {value}; println(int: {read}); return Ok(0);
}}
verb main() -> Int {{ erg r = run(k: 1); drop(r); return 0; }}
"
                )
            };
            let label = format!("element-{value_first}-{element}-{made}");
            let indexes = if element == "nested" { "1 5" } else { "1" };
            assert_prints(&label, &program(1), &format!("{indexes} 2 7"));
            let printed = if value_first { format!("{indexes} 2") } else { indexes.to_owned() };
            assert_stops(&label, &program(3), (&printed, "index out of bounds"));
        }
    }
}

/// The assignment takes its place after the value was evaluated, whatever the value is made
/// with, and an index outside the element stops the program then.
/// GitHub issue #279.
/// REQ-CG-0038, REQ-CG-0039
#[test]
fn an_assigned_element_is_taken_after_its_value() {
    assert_element_order("=", true);
}

/// A compound assignment reads its element before it evaluates the value, whatever the value is
/// made with, and evaluates each index of the element once.
/// GitHub issue #279.
/// REQ-CG-0038
#[test]
fn a_compound_assignment_reads_its_element_before_its_value() {
    assert_element_order("+=", false);
}

/// An index in the place hands its owner over once, for the read and the write of the operator.
/// REQ-CG-0083
#[test]
fn the_index_of_a_compound_assignment_hands_its_owner_over_once() {
    let verbs = "struct Cell { n: Int, } \
        verb shown(dat b: Buffer) -> Int { println(int: buffer_length(buffer: abs b)); return 1; }";
    for (label, declared, place) in [
        ("element", "Array[Int, 3]()", "xs[shown(b: dat b)]"),
        ("field", "Array[Cell, 3]()", "xs[shown(b: dat b)].n"),
    ] {
        let read = place.replace("shown(b: dat b)", "1");
        let source = format!(
            "{verbs} verb main() -> Int {{ erg b = Buffer[4]; erg xs = {declared}; \
             {read} = 5; {place} += 2; println(int: {read}); return 0; }}\n"
        );
        assert_prints(&format!("compound-index-{label}"), &source, "4 7");
    }
}

/// REQ-CG-0038, REQ-CG-0009, REQ-CG-0010
#[test]
fn a_scalar_is_read_where_it_is_written_before_a_conditional() {
    let step = "if c > 0 { c += 5; c } else { 3 }";
    for (label, body, expected) in [
        ("argument", format!("println(int: digits(a: c, b: {step}, d: c));"), "10606"),
        ("labelled", format!("println(int: digits(b: c, a: {step}, d: c));"), "60106"),
        ("abs", format!("println(int: shown(a: abs c, b: {step}));"), "106"),
        ("operator", format!("println(int: c + ({step}) * 10);"), "61"),
        ("literal", format!("erg p = P {{ a: c, b: {step}, }}; println(int: p.a * 100 + p.b);"), "106"),
        (
            "nested",
            format!("erg d = Deep {{ p: P {{ a: say(n: c), b: c, }}, n: {step}, }}; println(int: d.p.b * 100 + d.n);"),
            "1 106",
        ),
        (
            "calls",
            "println(int: digits(a: (say(n: 4)), b: if c > 0 { say(n: 5) } else { 3 }, d: say(n: 6)));".to_owned(),
            "4 5 6 40506",
        ),
        ("target", "a[c] = if c == 1 { c = 2; 77 } else { 3 }; println(int: a[1] * 100 + a[2]);".to_owned(), "7720"),
        ("target-case", "a[c] = case c { 1 => { c = 2; 77; }, _ => 3, }; println(int: a[1] * 100 + a[2]);".to_owned(), "7720"),
        ("element", format!("println(int: shown(a: abs a[c], b: {step}));"), "1006"),
        ("compound", format!("c += {step}; println(int: c);"), "7"),
        ("index", format!("println(int: a[c + ({step})]);"), "70"),
        ("return", format!("println(int: 1); return Ok(c + ({step}) - 7);"), "1"),
        ("console", format!("println(int: c * 100 + ({step}));"), "106"),
    ] {
        assert_run(&format!("if-{label}"), &body, expected);
    }
}

/// A scalar that an argument computes from reads, which the analysis may hold
/// before its statement (ADR-0066), is computed after what is written before
/// it.
///
/// REQ-CG-0038
#[test]
fn a_computed_argument_is_evaluated_where_it_is_written() {
    for (label, body, expected) in [
        ("first", "erg x = shown(a: abs (c + 1), b: bump(x: ins c)); println(int: x);", "206"),
        ("second", "erg x = shown(b: bump(x: ins c), a: abs (c + 1)); println(int: x);", "706"),
        ("target", "a[bump(x: ins c)] = shown(a: abs (c + 1), b: 3); println(int: a[6]);", "703"),
        (
            "bound",
            "for erg i: Int in bump(x: ins c)..shown(a: abs (c + 1), b: 0 - 692) { println(int: i); }",
            "6 7",
        ),
    ] {
        assert_run(&format!("computed-{label}"), body, expected);
    }
}

/// REQ-CG-0040, REQ-CG-0038
#[test]
fn the_right_operand_runs_only_when_the_left_one_does_not_decide() {
    for (label, body, expected) in [
        ("argument", "println(int: number(b: c > 3 && yes(n: 5)));", "0"),
        ("or", "println(int: number(b: c > 0 || yes(n: 5)));", "1"),
        ("grouped", "println(int: number(b: (c > 3 && yes(n: 5))));", "0"),
        ("not", "erg b = !(c > 3 && yes(n: 5)); println(bool: b);", "true"),
        ("assigned", "erg b = true; b = c > 3 && yes(n: 5); println(bool: b);", "false"),
        (
            "element",
            "erg f = Array[Bool, 2](); f[0] = c > 0 || yes(n: 5); println(bool: f[0]);",
            "true",
        ),
        ("compared", "erg b = (c > 3) == (c > 4 && yes(n: 5)); println(bool: b);", "true"),
        ("loop", "loop { if !(c > 3 && yes(n: 5)) { break; } } println(int: c);", "1"),
        ("trap", "erg i = 20; println(int: number(b: i < 10 && a[i] > 0));", "0"),
        ("guard", "println(int: case c { _ if c > 3 && seen(n: abs 5) => 7, _ => 8, });", "8"),
        (
            "else-if",
            "erg x = if c > 3 { 1 } else if c > 4 && yes(n: 5) { 2 } else { 3 }; println(int: x);",
            "3",
        ),
        ("changes", "if c > 3 && bump(x: ins c) > 3 { println(int: 9); } println(int: c);", "1"),
        (
            "changes-taken",
            "if c > 0 && bump(x: ins c) > 3 { println(int: c); } println(int: c);",
            "6 6",
        ),
        ("taken", "println(int: number(b: c > 0 && yes(n: 5)));", "5 1"),
    ] {
        assert_run(&format!("logical-{label}"), body, expected);
    }
}

/// REQ-CG-0038
#[test]
fn the_subject_of_a_case_is_evaluated_once() {
    for (label, body, expected) in [
        ("value", "println(int: case say(n: 3) { 1 => 10, 2 => 20, _ => 30, });", "3 30"),
        (
            "statement",
            "case say(n: 4) { 1 => { println(int: 1); }, 2 => { println(int: 2); }, _ => { println(int: 44); }, };",
            "4 44",
        ),
        (
            "owner",
            "erg x = case say(n: 5) { 1 => 1, 2 => 2, 5 => 55, _ => 7, }; println(int: x);",
            "5 55",
        ),
        (
            "carried",
            "case say(n: 6) { 1 => { c = 2; }, 2 => { c = 3; }, _ => { c += 8; }, }; println(int: c);",
            "6 9",
        ),
        ("returned", "return case say(n: 7) { 1 => Ok(1), 2 => Ok(2), _ => Ok(0), };", "7"),
        (
            "changes",
            "case bump(x: ins c) { 6 => { c += 1; }, _ => { c = 90; }, }; println(int: c);",
            "7",
        ),
    ] {
        assert_run(&format!("subject-{label}"), body, expected);
    }
}

/// A participant that an action names takes part when the action acts, after
/// every part of the statement was evaluated. The box of a participant is in
/// tests/boxed_participation_native.rs.
///
/// REQ-CG-0039
#[test]
fn a_participant_takes_part_when_its_action_acts() {
    const OWNERS: &str = r#"
struct N { erg b: Buffer, n: Int, }
verb poke(ins p: N) -> Int { p.n += 5; return p.n + 0; }
verb look(abs p: N, erg n: Int) -> Int { return p.n * 100 + n; }
verb eat(dat p: N, erg n: Int) -> Int { return p.n * 100 + n; }
"#;
    for (label, body, expected) in [
        ("observed", "println(int: look(p: abs p, n: poke(p: ins p)));", "606"),
        (
            "observed-if",
            "println(int: look(p: abs p, n: if p.n == 1 { poke(p: ins p) } else { 2 }));",
            "606",
        ),
        (
            "observed-replaced",
            "println(int: look(p: abs p, n: if p.n == 1 { p = N { b: Buffer[1], n: 7, }; 2 } else { 3 }));",
            "702",
        ),
        ("handed", "println(int: eat(p: dat p, n: poke(p: ins p)));", "606"),
        (
            "handed-if",
            "println(int: eat(p: dat p, n: if p.n == 1 { poke(p: ins p) } else { 2 }));",
            "606",
        ),
    ] {
        let source = format!(
            "{OWNERS}verb main() -> Int {{ erg p = N {{ b: Buffer[2], n: 1, }}; {body} return 0; }}\n"
        );
        assert_prints(&format!("participant-{label}"), &source, expected);
    }
}

/// An element that takes part in a call is taken when the call acts, whatever the arguments behind
/// it are made with. Its index is evaluated where it is written, and where there is no such
/// element the program stops after every argument was evaluated.
/// REQ-CG-0038, REQ-CG-0039
#[test]
fn an_element_that_is_not_there_stops_the_program_when_its_action_acts() {
    const VERBS: &str = r#"
struct Page { n: Int, k: Int, }
verb at(erg i: Int) -> Int { println(int: 1); return i; }
verb said(erg n: Int) -> Int { println(int: n); return n; }
verb see(abs page: Page, erg n: Int) -> Int { return page.n * 10 + n; }
verb turn(ins page: Page, erg n: Int) -> Int { page.n += n; return page.n + 0; }
"#;
    for (label, call, expected) in [
        ("observed", "see(page: abs pages[at(i: k)], n: said(n: 2))", "52"),
        (
            "observed-if",
            "see(page: abs pages[at(i: k)], n: if k > 0 { said(n: 2) } else { 3 })",
            "52",
        ),
        ("lent", "turn(page: ins pages[at(i: k)], n: said(n: 2))", "7"),
        ("lent-if", "turn(page: ins pages[at(i: k)], n: if k > 0 { said(n: 2) } else { 3 })", "7"),
    ] {
        let program = |index: i32| {
            format!(
                "{VERBS}verb run(erg k: Int) -> Int {{
    erg pages = Array[Page, 3](); pages[1] = Page {{ n: 5, k: 0, }};
    println(int: {call}); return 0;
}}
verb main() -> Int {{ return run(k: {index}); }}
"
            )
        };
        let label = format!("taken-element-{label}");
        assert_prints(&label, &program(1), &format!("1 2 {expected}"));
        assert_stops(&label, &program(9), ("1 2", "index out of bounds"));
    }
}

/// What a call of a role method gives is told by what takes it, where the methods of two roles
/// share their name.
/// REQ-CG-0038
#[test]
fn a_call_that_names_the_methods_of_two_roles_is_settled_as_its_place_takes_it() {
    let source = "
struct T { n: Int, erg b: Buffer, }
struct U { erg t: T, n: Int, }
struct H { abs t: T, n: Int, }
struct G { n: Int, m: Int, }
role Seen { verb of(abs self: Self) -> abs T; }
role Sized { verb of(abs self: Self) -> Int; }
perform Seen for U { verb of(abs self: U) -> abs T { return ref self.t; } }
perform Sized for T { verb of(abs self: T) -> Int { return self.n; } }
verb load(erg n: Int) -> Result[Int, Int] { if n == 3 { return Err(n); } return Ok(n); }
verb run(erg k: Int) -> Result[Int, Int] {
    erg u = U { t: T { n: 4, b: Buffer[2], }, n: 2, };
    erg h = H { t: of(self: abs u), n: load(n: k)?, };
    erg g = G { n: of(self: abs u.t), m: load(n: k)?, };
    return Ok(h.t.n * 100 + h.n * 10 + g.n + g.m);
}
verb main() -> Int {
    for erg k in 1..4 {
        erg r = run(k: k);
        println(int: case dat r { Result.Ok(n) => n, Result.Err(n) => 0 - n, });
    }
    return 0;
}
";
    assert_prints("two-roles", source, "415 426 -3");
}

/// A part of a statement that is evaluated first is held by a step whose name no program can
/// write, so a binding of the program keeps its value.
/// REQ-OWN-0066
#[test]
fn a_binding_of_the_program_is_no_step_of_a_statement() {
    let chosen = "if c == 1 { g(n: 4) } else { 5 }";
    let source = |name: &str| {
        format!(
            "verb g(erg n: Int) -> Int {{ return n; }}
verb main() -> Int {{
    erg c = 1;
    erg {name} = 7;
    println(int: g(n: {chosen}));
    println(int: {name});
    return 0;
}}
"
        )
    };
    let at = |name: &str| source(name).find(chosen).expect("the program holds the conditional");
    let start = at("__nested_if_100_132_0");
    let name = format!("__nested_if_{start}_{}_0", start + chosen.len());
    assert_eq!(at(&name), start);
    assert_prints("step-name", &source(&name), "4 7");
}

/// `last` and `eat` change the participant that they take, `Node` prints when it ends, and `ends`
/// takes an arena.
const HANDED_OVER: &str = r#"
struct Node { erg id: Int, erg bytes: Buffer, }
struct Value { erg n: Int, }
struct Two { a: Int, b: Int, }
struct Hold { erg v: Value, n: Int, }
struct Look { abs of: Node, n: Int, }
struct Own { n: Int, erg v: Value, m: Int, }
struct Told { erg n: Int, }
enum Pair { Both(Int, Int), Nil, }
enum Mode { First, Second, }
struct Paint { mode: Mode, erg v: Value, }
perform Drop for Told { verb drop(ins self: Told) { self.n = 40; println(int: self.n); } }
verb node() -> Node { return Node { id: 7, bytes: Buffer[2], }; }
verb last(erg n: Node) -> Int { n.id = 50; return n.id; }
verb eat(dat h: Hold) -> Result[Int, Int] { return Ok(h.v.n); }
verb two(erg a: Int, erg b: Int) -> Int { return a * 1000 + b; }
verb three(erg c: Int, dat n: Node, erg k: Int) -> Int { return c * 1000 + n.id * 10 + k; }
verb renewed(ins n: Node) -> Node { n.id = 50; return node(); }
verb ends(dat a: Arena[256]) -> Result[Int, Int] { return Ok(50); }
verb strip(dat p: Paint) -> Result[Mode, Int] { return Ok(Mode.First); }
verb change(ins m: Mode) -> Result[Mode, Int] { m = Mode.Second; return Ok(Mode.First); }
verb load(erg k: Int) -> Result[Int, Int] { if k == 0 { return Err(9); } return Ok(k); }
"#;

/// Runs `body` with `k` 1 as the body of a verb that returns `Result[Int, Int]`, and prints what
/// it returns.
fn assert_handed_over(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{HANDED_OVER}verb run(erg k: Int) -> Result[Int, Int] {{ {body} }}\n\
         verb main() -> Int {{ erg r = run(k: 1); \
         println(int: case dat r {{ Result.Ok(v) => v, Result.Err(v) => 0 - v, }}); return 0; }}\n"
    );
    assert_prints(label, &source, expected);
}

/// GitHub issues #304, #306 and #311: a hand-over without `dat`, a release and the end of an
/// arena in a later part changed what an earlier part had read.
/// REQ-CG-0038
#[test]
fn a_value_is_held_before_a_later_part_ends_its_participant() {
    for (label, body, expected) in [
        (
            "operand",
            "erg v = Value { n: 7, }; return Ok(v.n + case k { 1 => { erg y = v; y.n = 50; 1; }, _ => { erg y = v; y.n; }, });",
            "8",
        ),
        (
            "argument",
            "erg v = Value { n: 7, }; return Ok(two(a: v.n, b: if k == 1 { erg y = v; y.n = 50; 1 } else { erg y = v; 2 }));",
            "7001",
        ),
        (
            "field",
            "erg v = Value { n: 7, }; erg r = Two { a: v.n, b: if k == 1 { erg y = v; y.n = 50; 1 } else { erg y = v; 2 }, }; return Ok(r.a * 10 + r.b);",
            "71",
        ),
        (
            "payload",
            "erg v = Value { n: 7, }; erg r = Pair.Both(v.n, if k == 1 { erg y = v; y.n = 50; 1 } else { erg y = v; 2 }); return Ok(case r { Pair.Both(a, b) => a * 10 + b, Pair.Nil => 0, });",
            "71",
        ),
        (
            "erg-argument",
            "erg n = node(); return Ok(two(a: n.id, b: case k { 1 => last(n: erg n), _ => last(n: erg n), }));",
            "7050",
        ),
        (
            "drop",
            "erg t = Told { n: 7, }; return Ok(t.n + if k == 1 { erg y = t; drop(y); 1 } else { erg y = t; 3 });",
            "40 8",
        ),
        (
            "arena",
            "erg one = Arena[256](); erg v = place(arena: ins one, value: Value { n: 7, }); \
             return Ok(v.n + case k { 1 => { one = Arena[256](); erg w = place(arena: ins one, value: Value { n: 50, }); w.n; }, _ => 3, });",
            "57",
        ),
        // The view observes the owner itself, and not what was read of it.
        (
            "view",
            "erg n = node(); erg l = Look { of: n, n: case k { 1 => 1, _ => 2, }, }; return Ok(l.of.id * 10 + l.n);",
            "71",
        ),
    ] {
        assert_handed_over(&format!("ended-{label}"), body, expected);
    }
}

/// GitHub issues #305, #311 and #319: the read of a scalar or of a compared place stayed behind a
/// part that may leave the verb, so it was judged and evaluated after that part.
/// REQ-CG-0038, REQ-CG-0071
#[test]
fn a_value_is_held_before_a_later_part_that_may_leave() {
    for (label, body, expected) in [
        (
            "operand",
            "erg v = Value { n: 7, }; return Ok(v.n + case k { 1 => { erg y = v; load(k: k)?; }, _ => 3, });",
            "8",
        ),
        (
            "dat-try",
            "erg v = Value { n: 7, }; return Ok(v.n + eat(h: dat Hold { v: v, n: 1, })?);",
            "14",
        ),
        (
            "scalar-parameter",
            "erg n = node(); return Ok(three(c: n.id, n: dat renewed(n: ins n), k: case k { 1 => 5, _ => { return Ok(9); }, }));",
            "7075",
        ),
        (
            "literal",
            "erg v = Value { n: 7, }; erg s = Own { n: v.n, v: v, m: load(k: 3)?, }; return Ok(s.n * 100 + s.v.n * 10 + s.m);",
            "773",
        ),
        (
            "arena",
            "erg one = Arena[256](); erg v = place(arena: ins one, value: Value { n: 7, }); return Ok(v.n + ends(a: dat one)?);",
            "57",
        ),
        (
            "compared",
            "erg m = Mode.First; if m == change(m: ins m)? { return Ok(case m { Mode.First => 1, Mode.Second => 2, }); } return Ok(3);",
            "2",
        ),
        (
            "compared-part",
            "erg p = Paint { mode: Mode.First, v: Value { n: 7, }, }; if p.mode == strip(p: dat p)? { return Ok(1); } return Ok(2);",
            "1",
        ),
    ] {
        assert_handed_over(&format!("leaving-{label}"), body, expected);
    }
}

/// Each `Mode` that the comparison names is released once, where its owner ends: what the
/// comparison read of it is a value.
/// REQ-CG-0071
#[test]
fn what_a_comparison_read_is_not_released() {
    let source = "enum Mode { First, Second, } \
        perform Drop for Mode { verb drop(ins self: Mode) { println(int: 7); } } \
        verb load() -> Result[Mode, Int] { return Ok(Mode.First); } \
        verb run() -> Result[Int, Int] { erg m = Mode.First; \
            if m == load()? { println(int: 1); } println(int: 2); return Ok(3); } \
        verb main() -> Int { erg r = run(); \
            println(int: case dat r { Result.Ok(v) => v, Result.Err(v) => v, }); return 0; }\n";
    assert_prints("compared-release", source, "1 2 7 7 3");
}

/// The elements of a field that stays are written after another field was handed over, and every
/// value that an element held is released once.
/// GitHub issue #367
/// REQ-CG-0083, REQ-CLEAN-0035
#[test]
fn elements_are_written_beside_a_field_that_left() {
    let source = "struct Point { n: Int, }
struct Line { erg note: Buffer, xs: Array[Int, 2], points: Array[Point, 2], erg parts: Array[Buffer, 2], erg text: Buffer, }
verb eat(dat b: Buffer) -> Int { return buffer_length(buffer: abs b); }
verb main() -> Int {
    erg line = Line {
        note: Buffer[2], xs: Array[Int, 2](), points: Array[Point, 2](), parts: Array[Buffer, 2](), text: Buffer[3],
    };
    println(int: eat(b: dat line.note));
    line.xs[1] = 7;
    line.xs[1] <<= 2u8;
    line.points[1].n = 5;
    line.text[2] = 9u8;
    line.parts[0] = Buffer[4];
    line.parts[0] = Buffer[6];
    println(int: line.xs[1] + line.points[1].n);
    println(int: line.text[2]);
    line.xs[eat(b: dat line.text) - 3] = 8;
    println(int: line.xs[0]);
    println(int: buffer_length(buffer: abs line.parts[0]));
    return 0;
}
";
    assert_prints("elements-beside-a-moved-field", source, "2 33 9 8 6");
}

/// `append` is lent a part of an owner whose other part has left, and every buffer is released
/// once.
/// GitHub issue #378
/// REQ-OWN-0130
#[test]
fn a_byte_is_appended_beside_a_field_that_left() {
    let source = "struct Line { erg note: Buffer, erg text: Buffer, erg parts: Array[Buffer, 2], }
struct Page { erg line: Line, erg foot: Buffer, }
verb eat(dat b: Buffer) -> Int { return buffer_length(buffer: abs b); }
verb first(ins b: Buffer) -> u8 { b[0] = 8u8; return b[0]; }
verb main() -> Int {
    erg page = Page {
        line: Line { note: Buffer[2], text: Buffer[3], parts: Array[Buffer, 2](), }, foot: Buffer[1],
    };
    page.line.parts[1] = Buffer[1];
    println(int: eat(b: dat page.line.note));
    append(handle: ins page.line.text, byte: 5u8);
    append(handle: ins (page.foot), byte: first(b: ins page.line.text));
    append(handle: ins page.line.parts[1], byte: 6u8);
    append(handle: ins page.line.parts[1], byte: 7u8);
    println(int: page.line.text[3]);
    println(int: page.line.text[0]);
    println(int: page.foot[1]);
    println(int: page.line.parts[1][2]);
    println(int: buffer_length(buffer: abs page.line.text));
    return 0;
}
";
    assert_prints("append-beside-a-moved-field", source, "2 5 8 8 7 4");
}

/// The arms of the value of a compound assignment leave: the place keeps what it holds, and what
/// it owns is released on the way out.
/// GitHub issue #368
/// REQ-TYPE-0077
#[test]
fn a_compound_assignment_that_control_leaves_writes_nothing() {
    for number in ["Int", "u8", "i64"] {
        let source = format!(
            "struct Line {{ n: {number}, erg note: Buffer, }}
verb act(ins line: Line, erg k: Int) -> Int {{
    erg own = Line {{ n: 1, note: Buffer[4], }};
    if k == 1 {{ own.n += if k == 1 {{ return 5; }} else {{ return 6; }}; }}
    line.n <<= case k {{ 2 => {{ return 7; }}, _ => {{ return 8; }}, }};
    return own.n as Int;
}}
verb main() -> Int {{
    erg line = Line {{ n: 3, note: Buffer[2], }};
    erg n: {number} = 4;
    println(int: act(line: ins line, k: 1));
    println(int: act(line: ins line, k: 2));
    println(int: act(line: ins line, k: 3));
    println(int: line.n);
    n += if line.n == 3 {{ return 0; }} else {{ return 1; }};
    return n as Int;
}}
"
        );
        assert_prints(&format!("compound-leaves-{number}"), &source, "5 7 8 3");
    }
}
