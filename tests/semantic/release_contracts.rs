//! REQ-EFF-0013: a release that runs a drop contract counts as a call of it in every contract of
//! the verb in which the owner ends (ADR-0091).

/// The type with a drop contract that has an effect, and types that hold a value of it.
const EFFECT: &str = "struct Cell { n: Int, }
perform Drop for Cell { meta effect(\"filesystem\") verb drop(ins self: Cell) { self.n = 0; } }
struct Holder { erg c: Cell, n: Int, }
struct Two { erg a: Cell, erg b: Cell, }
enum Pair { Both(Cell, Cell), One(Cell), Empty, }
meta realtime verb make(erg n: Int) -> Cell { return Cell { n: n }; }
meta realtime verb look(abs c: Cell) -> Int { return c.n; }
meta realtime verb ask(erg n: Int) -> Result[Int, Int] { if n > 9 { return Err(n); } return Ok(n); }
";

/// The code and the place that analysing `source` reports, or `accepted`.
fn outcome(source: &str) -> (String, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program parses");
    match actus::semantic::analyze(&program) {
        Ok(_) => ("accepted".to_owned(), String::new()),
        Err(error) => {
            let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
            let place = source[error.span.start..error.span.end].to_owned();
            (diagnostic.code().to_owned(), format!("{} @ {place}", diagnostic.message()))
        }
    }
}

fn code(source: &str) -> String {
    outcome(source).0
}

/// Every way in which an owner ends in a verb: the parameters and the body.
const ENDS: [(&str, &str); 20] = [
    ("", "erg c = Cell { n: 1 }; return 1;"),
    ("dat c: Cell", "return 1;"),
    ("erg c: Cell", "return 1;"),
    ("", "erg c = Cell { n: 1 }; drop(c); return 1;"),
    ("ins c: Cell", "c = Cell { n: 1 }; return 1;"),
    ("ins h: Holder", "h.c = Cell { n: 1 }; return 1;"),
    ("ins cells: Array[Holder, 2], dat h: Holder", "cells[1] = h; return 1;"),
    ("", "return make(n: 1).n;"),
    ("", "return look(c: abs make(n: 1));"),
    ("dat c: Cell, erg n: Int", "if n > 1 { return 1; } return 2;"),
    ("", "for erg i in 0..3 { erg c = Cell { n: i }; if i > 1 { break; } } return 1;"),
    ("", "for erg i in 0..3 { erg c = Cell { n: i }; if i > 1 { continue; } } return 1;"),
    ("dat h: Holder", "return 1;"),
    ("dat p: Pair", "return 1;"),
    ("dat p: Pair", "return case dat p { Pair.Both(a, _) => 1, _ => 2, };"),
    ("dat p: Pair", "return case dat p { _ => 2, };"),
    ("dat cells: Array[Option[Cell], 2]", "return 1;"),
    ("dat t: Two, ins to: Cell", "to = t.a; return 1;"),
    ("dat v: Option[Holder]", "return 1;"),
    ("erg n: Int", "erg c = if n > 1 { Cell { n: 1 } } else { Cell { n: 2 } }; return 1;"),
];

/// REQ-EFF-0013
#[test]
fn an_owner_that_ends_needs_the_effect_of_its_drop_contract() {
    for (parameters, body) in ENDS {
        for (contract, expected) in [
            ("", "E1121"),
            ("meta effect(\"blocking\")", "E1121"),
            ("meta effect(\"filesystem\")", "accepted"),
            ("meta realtime", "E1125"),
            ("meta deterministic", "E1124"),
        ] {
            let verb = format!("{contract} verb run({parameters}) -> Int {{ {body} }}");
            let source = format!("{EFFECT}{verb} verb main() {{ }}");
            assert_eq!(code(&source), expected, "{verb}");
        }
    }
}

/// The failure exit of a `?` ends the owners that are held there.
///
/// REQ-EFF-0013
#[test]
fn a_question_mark_ends_the_owners_that_it_leaves() {
    let body = "erg c = Cell { n: 1 }; erg n = ask(n: 12)?; to = c; return Ok(n);";
    let verb = format!("verb run(ins to: Cell) -> Result[Int, Int] {{ {body} }}");
    assert_eq!(code(&format!("{EFFECT}{verb} verb main() {{ }}")), "E1121");
}

/// An owner that is observed, borrowed or handed on ends in another verb, and a value without a
/// drop contract runs none.
///
/// REQ-EFF-0013
#[test]
fn a_verb_that_ends_no_owner_answers_for_none() {
    for verb in [
        "verb run(abs c: Cell) -> Int { return c.n; }",
        "verb run(ins c: Cell) -> Int { c.n = 2; return c.n; }",
        "verb run(dat c: Cell) -> Cell { return c; }",
        "verb run(dat c: Cell) -> Holder { return Holder { c: c, n: 1 }; }",
        "verb run(erg n: Int) -> Cell { erg c = Cell { n: n }; return c; }",
        "verb run(dat b: Buffer) -> Int { return buffer_length(buffer: abs b); }",
        "verb run(dat p: Pair) -> Pair { return case dat p { Pair.One(c) => Pair.One(c), \
         Pair.Both(a, b) => Pair.Both(a, b), Pair.Empty => Pair.Empty, }; }",
    ] {
        for contract in ["", "meta realtime", "meta deterministic"] {
            let source = format!("{EFFECT}{contract} {verb} verb main() {{ }}");
            assert_eq!(outcome(&source), ("accepted".to_owned(), String::new()), "{verb}");
        }
    }
}

/// The message names what ends, whose contract runs and what the verb lacks, and points at the
/// owner, or at the action that ends it.
///
/// REQ-EFF-0013
#[test]
fn the_message_names_the_owner_and_the_drop_contract() {
    let contract =
        "runs the drop contract of `Cell`, which requires undeclared effect `filesystem`";
    for (verb, expected) in [
        ("verb run(dat h: Holder) { }", format!("the end of `h` {contract} @ dat h: Holder")),
        ("verb run(dat h: Holder) { drop(h); }", format!("the end of `h` {contract} @ drop(h);")),
        (
            "verb run() -> Int { return make(n: 1).n; }",
            format!("the end of a value that no binding receives {contract} @ make(n: 1)"),
        ),
        (
            "verb end[T](dat value: T) { } verb run(dat c: Cell) { end(value: dat c); }",
            format!("the end of a value that `end` owns {contract} @ end(value: dat c)"),
        ),
    ] {
        let (code, message) = outcome(&format!("{EFFECT}{verb} verb main() {{ }}"));
        assert_eq!((code.as_str(), message), ("E1121", expected), "{verb}");
    }
}

/// A generic verb is judged for the types that its calls give, also through another generic
/// verb, against the contracts that it declares itself.
///
/// REQ-EFF-0013
#[test]
fn an_instance_answers_for_the_values_of_its_types() {
    let generic = |contract: &str| {
        format!(
            "{EFFECT}{contract} verb end[T](dat value: T) -> Int {{ return 1; }} \
             {contract} verb pass[T](dat value: T) -> Int {{ return end(value: dat value); }} "
        )
    };
    let given = "meta effect(\"filesystem\") verb run(dat c: Cell) -> Int { \
                 return pass(value: dat c); } verb main() { }";
    let number = "verb run(erg n: Int) -> Int { return pass(value: n); } verb main() { }";
    for (contract, source, expected) in [
        ("", given, "E1121"),
        ("meta realtime", given, "E1125"),
        ("meta effect(\"filesystem\")", given, "accepted"),
        ("", number, "accepted"),
        ("meta realtime", number, "accepted"),
    ] {
        assert_eq!(code(&(generic(contract) + source)), expected, "{contract}: {source}");
    }
}

/// A performed method and a drop contract are bodies like others, and a call on a `dynamic`
/// participant ends nothing in the caller.
///
/// REQ-EFF-0013
#[test]
fn a_method_answers_for_the_owners_that_end_in_it() {
    let role = "role Tick { verb tick(abs self: Self) -> Int; } struct Other { n: Int, } ";
    for (declarations, expected) in [
        (
            "perform Tick for Other { verb tick(abs self: Other) -> Int { \
             erg c = Cell { n: 1 }; return 1; } }",
            "E1121",
        ),
        (
            "perform Drop for Other { verb drop(ins self: Other) { erg c = Cell { n: 1 }; } }",
            "E1121",
        ),
        (
            "perform Tick for Holder { verb tick(abs self: Holder) -> Int { return self.n; } } \
             meta realtime verb run(abs t: dynamic Tick) -> Int { return tick(self: abs t); }",
            "accepted",
        ),
    ] {
        let source = format!("{EFFECT}{role}{declarations} verb main() {{ }}");
        assert_eq!(code(&source), expected, "{declarations}");
    }
}

/// REQ-EFF-0013
#[test]
fn a_release_needs_the_capability_of_its_drop_contract() {
    let cell = "struct Cell { n: Int, } perform Drop for Cell { meta capability(\"filesystem.create_exclusive\") \
                verb drop(ins self: Cell) { self.n = 0; } } ";
    let run = "verb run(dat c: Cell) { } verb main() { }";
    assert_eq!(code(&format!("{cell}{run}")), "E1131");
    assert_eq!(
        code(&format!("{cell}meta capability(\"filesystem.create_exclusive\") {run}")),
        "accepted"
    );
}

/// What a drop contract declares in its `meta bounded`, and what the verb needs with it.
///
/// REQ-EFF-0013, REQ-EFF-0011
#[test]
fn a_release_costs_what_its_drop_contract_declares() {
    let run = "verb run(dat cells: Array[Option[Cell], 3]) { } verb main() { }";
    let limits = |iterations: u32, calls: u32, depth: u32| {
        format!(
            "max_iterations: {iterations}u32, max_calls: {calls}u32, max_call_depth: {depth}u32"
        )
    };
    for (contract, verb, expected) in [
        (limits(4, 2, 1), limits(12, 9, 2), "accepted"),
        (limits(4, 2, 1), limits(11, 9, 2), "`max_iterations` allows 11, but the body requires 12"),
        (limits(4, 2, 1), limits(12, 8, 2), "`max_calls` allows 8, but the body requires 9"),
        (limits(4, 2, 1), limits(12, 9, 1), "`max_call_depth` allows 1, but the body requires 2"),
        (
            "max_iterations: 0u32, max_call_depth: 0u32".to_owned(),
            limits(9, 9, 9),
            "which declares no `max_calls` in its `meta bounded`",
        ),
        (
            "max_iterations: 0u32, max_calls: 0u32".to_owned(),
            limits(9, 9, 9),
            "which declares no `max_call_depth` in its `meta bounded`",
        ),
    ] {
        let source = format!(
            "struct Cell {{ n: Int, }} perform Drop for Cell {{ meta bounded({contract}) \
             verb drop(ins self: Cell) {{ }} }} meta bounded({verb}) {run}"
        );
        let (code, message) = outcome(&source);
        if expected == "accepted" {
            assert_eq!((code.as_str(), message.as_str()), ("accepted", ""), "{contract}, {verb}");
        } else {
            assert_eq!(code, "E1130", "{contract}, {verb}: {message}");
            assert!(message.contains(expected), "{contract}, {verb}: {message}");
        }
    }
}

/// A drop contract without a budget has no known cost.
///
/// REQ-EFF-0013
#[test]
fn a_drop_contract_without_a_budget_leaves_the_verb_unproven() {
    let run = "meta bounded(max_iterations: 9u32) verb run(dat c: Cell) { } verb main() { }";
    let source = format!(
        "struct Cell {{ n: Int, }} perform Drop for Cell {{ verb drop(ins self: Cell) {{ }} }} {run}"
    );
    let (code, message) = outcome(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("which declares no bounded contract @ dat c: Cell"), "{message}");
}
