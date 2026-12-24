//! A `?` hands over the binding or the field it is written after (ADR-0016):
//! both ways out of it take the payload.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Node { erg bytes: Buffer, n: Int, } \
struct Held { erg r: Result[Node, Int], erg s: Result[Int, Int], n: Int, } \
verb load() -> Result[Node, Int] { return Ok(Node { bytes: Buffer[1], n: 1, }); } \
verb count() -> Result[Int, Int] { return Ok(1); } \
verb held() -> Held { return Held { r: load(), s: count(), n: 2, }; } ";

/// Analyzes `body` as the body of a verb with the parameter `parameter` that
/// returns a `Result[Int, Int]`.
fn analyze_run(parameter: &str, body: &str) -> Result<(), SemanticErrorKind> {
    analyze_source(&source(parameter, body)).map_err(|error| error.kind)
}

fn source(parameter: &str, body: &str) -> String {
    format!("{PRELUDE}verb run({parameter}) -> Result[Int, Int] {{ {body} }}")
}

fn analyze_source(source: &str) -> Result<(), SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{source}: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analyze(&program).map(|_| ())
}

/// BUG-0281, REQ-OWN-0093
#[test]
fn the_operand_of_a_try_is_handed_over_once() {
    for body in [
        "erg r = load(); erg node = r?; return Ok(node.n);",
        "erg r = load(); erg node = r?; r = load(); erg other = r?; return Ok(node.n + other.n);",
        "erg r = count(); return Ok(r?);",
        "erg r = count(); return r?;",
        "erg r = load(); r?; return Ok(1);",
        "erg h = held(); erg node = h.r?; erg n = h.s?; return Ok(node.n + n + h.n);",
        "erg h = held(); erg node = h.r?; h.r = load(); erg other = h.r?; return Ok(node.n + other.n);",
        "erg n = held().s?; return Ok(n);",
    ] {
        analyze_run("", body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}

/// BUG-0281, REQ-OWN-0093
#[test]
fn the_operand_of_a_try_is_not_used_again() {
    for body in [
        "erg r = load(); erg node = r?; erg other = r?; return Ok(node.n + other.n);",
        "erg r = load(); erg node = r?; drop(r); return Ok(node.n);",
        "erg r = count(); erg n = r?; erg m = r?; return Ok(n + m);",
        "erg h = held(); erg node = h.r?; erg other = h.r?; return Ok(node.n + other.n);",
        "erg h = held(); erg n = h.s?; erg m = h.s?; return Ok(n + m);",
        "erg h = held(); erg n = h.s?; erg other = h; return Ok(n + other.n);",
    ] {
        let error = analyze_run("", body).expect_err(body);
        assert!(matches!(error, SemanticErrorKind::UseAfterMove { .. }), "{body}: {error:?}");
    }
    let body = "erg r = load(); loop { erg node = r?; println(int: node.n); }";
    let error = analyze_run("", body).expect_err(body);
    assert!(matches!(error, SemanticErrorKind::MovedInPreviousIteration { .. }), "{error:?}");
}

/// BUG-0281, REQ-OWN-0093
#[test]
fn the_operand_of_a_try_is_an_owner() {
    for (parameter, operand, code) in [
        ("abs r: Result[Node, Int]", "r", "E1019"),
        ("ins r: Result[Node, Int]", "r", "E1082"),
        ("abs h: Held", "h.r", "E1010"),
        ("ins h: Held", "h.r", "E1082"),
        ("erg rs: Array[Result[Int, Int], 2]", "rs[0]", "E1010"),
    ] {
        // The same source is rejected the same way when a binding takes it.
        for value in [format!("{operand}?"), operand.to_owned()] {
            let source = source(parameter, &format!("erg taken = {value}; return Ok(1);"));
            let error = analyze_source(&source).expect_err(&source);
            let message = actus::diagnostics::render_semantic_error(&source, &error);
            assert!(message.contains(&format!("error[{code}]")), "{parameter}: {value}: {message}");
        }
    }
}

/// GitHub issue #319: an operand of a comparison was taken over when the other operand may leave,
/// so that a later part could not take part with it.
/// REQ-CG-0071
#[test]
fn a_compared_place_keeps_its_value() {
    let modes = "enum Mode { First, Second, } struct Lamp { mode: Mode, erg bytes: Buffer, } \
        verb seen(erg k: Int) -> Result[Mode, Int] { return Ok(Mode.First); } \
        verb turn(ins m: Mode) -> Result[Mode, Int] { m = Mode.Second; return Ok(Mode.First); } \
        verb some(erg k: Int) -> Result[Option[Int], Int] { return Ok(Option[Int].Some(k)); } ";
    for body in [
        "erg m = Mode.First; if m == turn(m: ins m)? { return Ok(1); } return Ok(2);",
        "erg m = Mode.First; if m == seen(k: 1)? { return Ok(1); } erg n = m; return Ok(case n { Mode.First => 1, Mode.Second => 2, });",
        "erg l = Lamp { mode: Mode.First, bytes: Buffer[1], }; erg same = l.mode != seen(k: 1)?; erg n = l; return Ok(if same { 1 } else { 2 });",
    ] {
        let program = format!("{modes}{}", source("", body));
        analyze_source(&program).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    let body = "erg o = Option[Int].Some(3); if o == some(k: 3)? { return Ok(1); } return Ok(2);";
    let program = format!("{modes}{}", source("", body));
    let error = analyze_source(&program).expect_err("a payload cannot be compared");
    assert!(matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }), "{error:?}");
}

/// GitHub issue #305: a scalar is read where it is written, before the part that takes its
/// participant and may leave. A read that is written after that part is still rejected.
/// REQ-CG-0038
#[test]
fn a_scalar_is_read_before_the_try_that_takes_its_participant() {
    let eat = "verb eat(dat n: Node) -> Result[Int, Int] { return Ok(n.n); } ";
    let row = "struct Row { n: Int, erg node: Node, m: Int, } ";
    for body in [
        "erg n = Node { bytes: Buffer[1], n: 7, }; return Ok(n.n + eat(n: dat n)?);",
        "erg n = Node { bytes: Buffer[1], n: 7, }; erg r = Row { n: n.n, node: n, m: count()?, }; return Ok(r.n);",
    ] {
        let program = format!("{row}{eat}{}", source("", body));
        analyze_source(&program).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    for body in [
        "erg n = Node { bytes: Buffer[1], n: 7, }; return Ok(eat(n: dat n)? + n.n);",
        "erg n = Node { bytes: Buffer[1], n: 7, }; erg s = n.n + eat(n: dat n)?; return Ok(s + n.n);",
    ] {
        let error = analyze_source(&format!("{eat}{}", source("", body))).expect_err(body);
        assert!(matches!(error.kind, SemanticErrorKind::UseAfterMove { .. }), "{body}: {error:?}");
    }
}
