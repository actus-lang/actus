//! An owner whose type has a drop contract is whole where it ends (REQ-CLEAN-0107 in ADR-0027): the
//! contract takes the whole value as `ins self`, so a part that left is put back before.
use crate::explicit_receiver_parity::{assert_outcome, outcome};
use actus::diagnostics::render_semantic_error;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const DECLARED: &str = "enum Fault { Bad, } struct Note { n: Int, } \
struct Big { erg b: Buffer, erg c: Buffer, erg note: Note, erg title: String, n: Int, } \
struct Hold { erg big: Big, erg o: Buffer, } struct Plain { erg b: Buffer, erg c: Buffer, } \
enum Act { Send(Buffer), Mark(Note), Two(Buffer, Int), Count(Int), Idle, } \
struct Cell[T] { erg v: T, erg w: Buffer, } \
verb mk(erg n: Int) -> Big { return Big { b: Buffer[n], c: Buffer[1], note: Note { n: n, }, \
title: \"t\", n: n, }; } \
verb hold() -> Hold { return Hold { big: mk(n: 5), o: Buffer[2], }; } \
verb ask(erg n: Int) -> Result[Int, Fault] { return Ok(n); } \
verb load() -> Result[Big, Fault] { return Ok(mk(n: 3)); } \
verb eat(dat b: Buffer) {} verb own(erg b: Buffer) {} verb lend(ins b: Buffer) {} \
verb see(abs b: Buffer) {} ";

/// The contracts of the types that have one.
const CONTRACTS: &str = "perform Drop for Big { verb drop(ins self: Big) { } } \
perform Drop for Act { verb drop(ins self: Act) { } } \
perform Drop for Cell[Int] { verb drop(ins self: Cell[Int]) { } } ";

fn in_verb(declared: &str, body: &str) -> String {
    format!(
        "{DECLARED}{declared}verb go(erg k: Int) -> Result[Int, Fault] {{ {body} return Ok(k); }} \
         verb main() {{ }}"
    )
}

/// Each body is rejected because a value with a contract ends without a part, and accepted when
/// the same types have no contract.
fn assert_ends_apart(bodies: &[&str]) {
    for body in bodies {
        assert_outcome(body, &in_verb(CONTRACTS, body), "E1175");
        assert_outcome(body, &in_verb("", body), "accepted");
    }
}

fn assert_ends_whole(bodies: &[&str]) {
    for body in bodies {
        assert_outcome(body, &in_verb(CONTRACTS, body), "accepted");
    }
}

/// REQ-CLEAN-0107, REQ-CLEAN-0013
/// GitHub issue #419
#[test]
fn every_end_of_an_owner_needs_the_part_that_left() {
    assert_ends_apart(&[
        "erg w = mk(n: 1); eat(b: dat w.b);",
        "erg w = mk(n: 1); own(b: erg w.b);",
        "erg w = mk(n: 1); erg t = w.b;",
        "erg w = mk(n: 1); erg t = w.note;",
        "erg w = mk(n: 1); erg p = Plain { b: w.b, c: Buffer[1], };",
        "erg w = mk(n: 1); if k > 2 { erg t = w.b; return Ok(1); }",
        "erg w = mk(n: 1); erg t = w.b; w.b = Buffer[ask(n: k)?];",
        "loop { erg w = mk(n: 1); erg t = w.b; break; }",
        "for erg i in 0..3 { erg w = mk(n: 1); erg t = w.b; continue; }",
        "for erg i in 0..3 { erg w = mk(n: 1); erg t = w.b; }",
        "if k > 2 { erg w = mk(n: 1); erg t = w.b; }",
        "erg w = mk(n: 1); erg t = w.b; drop(w);",
        "erg w = mk(n: 1); erg t = w.b; w = mk(n: 2);",
        "erg w = mk(n: 1); w = Big { b: w.b, c: Buffer[1], note: Note { n: 1, }, title: \"\", n: 2, };",
        "erg w = mk(n: 1); erg t = w.b; erg u = w.c; w.b = Buffer[2];",
        "erg w = mk(n: 1); if k > 2 { eat(b: dat w.b); } else { eat(b: dat w.b); }",
    ]);
    assert_ends_whole(&[
        "erg w = mk(n: 1); erg t = w.b; w.b = Buffer[1];",
        "erg w = mk(n: 1); erg t = w.b; erg u = w.c; w.b = u; w.c = t;",
        "erg w = mk(n: 1); if k > 2 { erg t = w.b; w.b = Buffer[1]; return Ok(1); }",
        "erg w = mk(n: 1); if k > 2 { eat(b: dat w.b); } else { eat(b: dat w.b); } w.b = Buffer[4];",
        "erg w = mk(n: 1); for erg i in 0..3 { eat(b: dat w.b); w.b = Buffer[1]; }",
        "erg w = mk(n: 1); erg v = mk(n: 2); erg t = w.b; w.b = v.b; v.b = t;",
        "erg w = mk(n: 1); lend(b: ins w.b); see(b: abs w.c);",
    ]);
}

/// REQ-CLEAN-0107
/// GitHub issue #419
#[test]
fn an_owner_whose_end_no_path_reaches_does_not_end() {
    let in_endless_verb = |body: &str| {
        format!("{DECLARED}{CONTRACTS}verb go(erg k: Int) {{ {body} }} verb main() {{ }}")
    };
    for body in [
        "erg w = mk(n: 1); eat(b: dat w.b); loop { }",
        "erg w = mk(n: 1); eat(b: dat w.b); loop { loop { break; } }",
        "{ erg w = mk(n: 1); eat(b: dat w.b); loop { } }",
        "loop { erg w = mk(n: 1); eat(b: dat w.b); loop { } }",
        "erg w = mk(n: 1); if k > 2 { eat(b: dat w.b); loop { } }",
        "case k { 1 => { erg w = mk(n: 1); eat(b: dat w.b); loop { } }, _ => { }, };",
        "for erg i in 0..3 { erg w = mk(n: 1); eat(b: dat w.b); loop { } }",
    ] {
        assert_outcome(body, &in_endless_verb(body), "accepted");
    }
    for body in [
        "erg w = mk(n: 1); eat(b: dat w.b); loop { if k > 2 { break; } }",
        "loop { erg w = mk(n: 1); eat(b: dat w.b); }",
        "loop { erg w = mk(n: 1); eat(b: dat w.b); loop { break; } }",
    ] {
        assert_outcome(body, &in_endless_verb(body), "E1175");
    }
    assert_ends_apart(&["erg w = mk(n: 1); eat(b: dat w.b); loop { if k > 2 { return Ok(1); } }"]);
}

/// REQ-CLEAN-0107
/// GitHub issue #419
#[test]
fn a_verb_that_receives_an_owner_ends_it_whole() {
    let verb = |role: &str, body: &str| {
        format!("{CONTRACTS}verb part({role} o: Big) -> Buffer {{ {body} }} ")
    };
    for (role, body, expected) in [
        ("dat", "return o.b;", "E1175"),
        ("erg", "return o.b;", "E1175"),
        ("dat", "erg w = o; return w.b;", "E1175"),
        ("dat", "erg w = o; erg b = w.b; w.b = Buffer[1]; return b;", "accepted"),
        ("erg", "erg b = o.b; o.b = Buffer[1]; return b;", "accepted"),
    ] {
        assert_outcome(body, &in_verb(&verb(role, body), ""), expected);
    }
    let contract = |body: &str| {
        format!(
            "{DECLARED}perform Drop for Big {{ verb drop(ins self: Big) {{ {body} }} }} \
             verb main() {{ }}"
        )
    };
    for (body, expected) in [
        ("eat(b: dat self.b);", "E1082"),
        ("see(b: abs self.b); self.b = Buffer[1];", "accepted"),
        ("erg w = mk(n: 1); eat(b: dat w.b);", "E1175"),
    ] {
        assert_outcome(body, &contract(body), expected);
    }
}

/// REQ-CLEAN-0107, REQ-CLEAN-0019, REQ-CLEAN-0039
/// GitHub issue #419
#[test]
fn a_value_with_a_contract_inside_an_owner_ends_whole() {
    assert_ends_apart(&[
        "erg h = hold(); eat(b: dat h.big.b);",
        "erg h = hold(); eat(b: dat h.big.b); drop(h);",
        "erg h = hold(); eat(b: dat h.big.b); h = hold();",
        "erg h = hold(); eat(b: dat h.big.b); h.big = mk(n: 2);",
        "erg h = hold(); eat(b: dat h.o); eat(b: dat h.big.c);",
    ]);
    assert_ends_whole(&[
        "erg h = hold(); eat(b: dat h.big.b); h.big.b = Buffer[2];",
        "erg h = hold(); eat(b: dat h.o);",
        "erg h = hold(); erg big = h.big;",
        "erg h = hold(); erg big = h.big; erg t = big.b; big.b = Buffer[2]; h.big = big;",
        "erg p = Plain { b: Buffer[1], c: Buffer[2], }; erg t = p.b;",
    ]);
}

/// Nothing can put a part back into a value that no participant holds.
/// REQ-CLEAN-0107, REQ-CLEAN-0090
/// GitHub issue #419
#[test]
fn a_new_value_with_a_contract_gives_no_part_away() {
    assert_ends_apart(&[
        "erg t = mk(n: 1).b;",
        "eat(b: dat mk(n: 1).b);",
        "eat(b: dat hold().big.b);",
        "erg t = load()?.b;",
        "erg t = if k > 1 { mk(n: 1).b } else { Buffer[1] };",
        "erg p = Plain { b: mk(n: 1).b, c: Buffer[ask(n: k)?], };",
    ]);
    assert_ends_whole(&[
        "erg t = hold().o;",
        "erg t = hold().big;",
        "see(b: abs mk(n: 1).b);",
        "erg n = mk(n: 1).n;",
    ]);
}

/// The arm of a `case dat` ends the enum, and no statement puts a payload back.
/// REQ-CLEAN-0107, REQ-CLEAN-0001
/// GitHub issue #419
#[test]
fn an_arm_takes_no_participant_out_of_an_enum_with_a_contract() {
    let made = "erg a = Act.Idle;";
    assert_ends_apart(&[
        &format!("{made} case dat a {{ Act.Send(b) => {{ see(b: abs b); }}, _ => {{}}, }};"),
        &format!("{made} case dat a {{ Act.Mark(m) => {{}}, _ => {{}}, }};"),
        &format!("{made} case dat a {{ Act.Two(b, _) => {{}}, _ => {{}}, }};"),
        &format!("{made} case dat a {{ Act.Send(b) if k > 2 => {{}}, _ => {{}}, }};"),
        &format!("{made} erg t = case dat a {{ Act.Send(b) => b, _ => Buffer[1], }};"),
        "erg o = Option[Act].Some(Act.Idle); case dat o { Option.Some(a) => { \
         case dat a { Act.Send(b) => {}, _ => {}, }; }, Option.None => {}, };",
    ]);
    assert_ends_whole(&[
        &format!(
            "{made} case dat a {{ Act.Send(_) => {{}}, Act.Count(n) => {{ k += n; }}, _ => {{}}, }};"
        ),
        &format!(
            "{made} case dat a {{ Act.Two(_, n) => {{ k += n; }}, Act.Idle => {{}}, _ => {{}}, }};"
        ),
        &format!("{made} case a {{ Act.Send(b) => {{ see(b: abs b); }}, _ => {{}}, }};"),
        "erg o = Option[Act].Some(Act.Idle); case dat o { Option.Some(a) => {}, _ => {}, };",
    ]);
}

/// REQ-CLEAN-0107, REQ-CLEAN-0102
/// GitHub issue #419
#[test]
fn an_instance_is_judged_by_its_contract_and_a_parameter_for_the_worst_case() {
    let cell = |argument: &str, value: &str| {
        format!("erg c = Cell[{argument}] {{ v: {value}, w: Buffer[1], }}; eat(b: dat c.w);")
    };
    assert_ends_apart(&[&cell("Int", "1")]);
    assert_ends_whole(&[&cell("Bool", "true")]);
    let generic = "verb gen[T](dat c: Cell[T]) -> Buffer { return c.w; } ";
    assert_outcome(generic, &in_verb(&format!("{CONTRACTS}{generic}"), ""), "E1175");
    assert_eq!(outcome(&in_verb(generic, "")), "accepted");
}

/// REQ-CLEAN-0107, REQ-DIAG-0030
/// GitHub issue #419
#[test]
fn the_message_names_the_owner_the_part_and_the_contract() {
    for (body, parts) in [
        (
            "erg h = hold(); eat(b: dat h.big.b);",
            ["`h.big` ends here without its part `b`", "contract of `Big`", "`h.big.b = ...;`"],
        ),
        (
            "eat(b: dat mk(n: 1).b);",
            ["new `Big` ends with this statement", "without its part `b`", "an `erg` binding"],
        ),
        (
            "erg a = Act.Idle; case dat a { Act.Send(b) => {}, _ => {}, };",
            ["takes `b` out of `a`", "contract of `Act`", "`case a`"],
        ),
    ] {
        let source = in_verb(CONTRACTS, body);
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let error = analyze(&parse(tokens).expect("the source parses")).expect_err(body);
        let message = render_semantic_error(&source, &error);
        for part in parts {
            assert!(message.contains(part), "{body}: {part}: {message}");
        }
    }
}
