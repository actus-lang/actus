//! Bugs #145 and #146: a conditional value, an `if` or a `case` used as an
//! expression, is lowered so that only the taken branch runs and every
//! statement of that branch runs once (ADR-0133). The analyzer accepts a
//! conditional value in every position; the only forms it rejects with `E1150`
//! until code generation lowers them are an `if` whose branch writes a scalar
//! declared outside it and a conditional value inside a branch of another one.
//! The programs that stage 1 rejected are named constants that
//! tests/conditional_values_cli.rs builds and runs on every back end.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct P { x: Int, } \
verb side(erg n: Int) -> Int { print(int: n); return n; } \
verb show(erg n: Int) { print(int: n); } \
verb bump(ins slot: Int, erg n: Int) { slot += n; } ";

/// The locals every program body can use.
const LOCALS: &str = "erg c: Int = 0; erg i: Int = 1; erg d: Int = 0; \
erg xs: Array[Int, 2] = Array[Int, 2](); erg s = P { x: 0, }; ";

/// A `case` value with pure arms.
const CASE_VALUE: &str = "case c { 0 => 1, _ => 2, }";
/// An `if` value whose branches call a verb with a visible effect.
const IF_CALLS: &str = "if c == 0 { side(n: 1) } else { side(n: 2) }";
/// An `if` value with a statement before the tail of its branches.
const IF_STATEMENT: &str = "if c == 0 { print(int: 5); 1 } else { print(int: 6); 2 }";
/// An `if` value whose branches read an element that the other path guards.
const IF_INDEX: &str = "if i < 2 { xs[i] } else { 0 }";
/// An `if` value whose branch divides.
const IF_DIVISION: &str = "if d != 0 { 10 / d } else { 0 }";
/// An `if` value whose branch adds, which traps on overflow.
const IF_ARITHMETIC: &str = "if c == 0 { c + 1 } else { 2 }";
/// An `if` value of literals and binding reads, which is harmless to evaluate
/// eagerly.
const IF_TRIVIAL: &str = "if c == 0 { 1 } else { i }";

/// The positions of an expression that the lowering does not branch in: the
/// conditional stands where `{E}` is.
const ARGUMENT_LIKE_POSITIONS: [(&str, &str); 8] = [
    ("argument", "show(n: {E});"),
    ("print", "print(int: {E});"),
    ("struct field", "erg t = P { x: {E}, }; show(n: t.x);"),
    ("enum payload", "erg o = Option[Int].Some({E}); drop(o);"),
    ("index", "erg v: Int = xs[{E}]; show(n: v);"),
    ("unary operand", "erg v: Int = -{E}; show(n: v);"),
    ("nested argument", "show(n: side(n: {E}));"),
    ("parenthesized argument", "show(n: ({E}));"),
];

/// A conditional that is the value of an assignment, `x = if ...`.
const ASSIGNED_VALUE_POSITION: &str = "erg x: Int = 0; x = {E}; show(n: x);";
/// A conditional that is an operand of `||` in the condition of an `if`.
const CONDITION_POSITION: &str = "if d != 0 || {E} { print(int: 1); }";
/// An `if` value of `Bool` whose branches call a verb with a visible effect.
const IF_CALLS_BOOL: &str = "if c == 0 { side(n: 1) == 1 } else { side(n: 2) == 2 }";
/// A conditional that is the tail of another conditional.
const TAIL_POSITION: &str = "erg x: Int = if d == 0 { {E} } else { 3 }; show(n: x);";

/// A branch of an `if` value that assigns a binding declared outside it.
const IF_WRITES_BY_ASSIGNMENT: &str = "if c == 0 { c = 5; 1 } else { c = 7; 2 }";
/// A branch of an `if` value that adds to a binding declared outside it.
const IF_WRITES_BY_COMPOUND: &str = "if c == 0 { c += 5; 1 } else { c += 7; 2 }";
/// A branch of an `if` value that lends a binding declared outside it.
const IF_WRITES_BY_LOAN: &str =
    "if c == 0 { bump(slot: ins c, n: 5); 1 } else { bump(slot: ins c, n: 7); 2 }";

/// What a rejected program reports: the code, the message and the source text
/// the error points at.
type Rejection = (String, String, String);

fn analyze_source(source: &str) -> Result<(), Rejection> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let Err(error) = analyze(&program) else { return Ok(()) };
    let rendered = actus::diagnostics::semantic_diagnostic(&error);
    let span = rendered.span();
    Err((
        rendered.code().to_owned(),
        rendered.message().to_owned(),
        source[span.start..span.end].to_owned(),
    ))
}

/// Analyzes `body` as the body of `main`, after the shared locals.
fn analyze_main(body: &str) -> Result<(), Rejection> {
    analyze_source(&format!("{PRELUDE}verb main() -> Int {{ {LOCALS}{body} return 0; }}"))
}

/// Analyzes `body` as the body of a verb that returns an `Int` and lends `c`.
fn analyze_returning(body: &str) -> Result<(), Rejection> {
    analyze_source(&format!(
        "{PRELUDE}verb pick(ins c: Int, erg i: Int, erg d: Int) -> Int {{ {body} }} \
verb main() -> Int {{ erg c: Int = 0; return pick(c: ins c, i: 1, d: 0); }}"
    ))
}

fn at(position: &str, conditional: &str) -> String {
    position.replace("{E}", conditional)
}

fn assert_rejected(label: &str, outcome: Result<(), Rejection>, construct: &str) {
    let Err((code, message, snippet)) = outcome else {
        panic!("{label}: expected E1150, the program was accepted");
    };
    assert_eq!(code, "E1150", "{label}: {message}");
    assert!(message.contains("yet"), "{label}: {message}");
    assert!(message.contains(&format!("`{construct}`")), "{label}: {message}");
    assert!(snippet.starts_with(construct), "{label}: the error points at `{snippet}`");
}

fn assert_accepted(label: &str, outcome: Result<(), Rejection>) {
    if let Err((code, message, _)) = outcome {
        panic!("{label}: expected acceptance, found {code}: {message}");
    }
}

/// REQ-DIAG-0010, BUG-0146
#[test]
fn an_if_value_whose_branch_writes_an_outer_scalar_is_rejected_in_a_binding() {
    for (label, conditional) in [
        ("assignment", IF_WRITES_BY_ASSIGNMENT),
        ("compound assignment", IF_WRITES_BY_COMPOUND),
        ("loan", IF_WRITES_BY_LOAN),
    ] {
        let body = format!("erg x: Int = {conditional}; show(n: x);");
        assert_rejected(label, analyze_main(&body), "if");
    }
}

/// REQ-DIAG-0010, BUG-0146
#[test]
fn an_if_value_whose_branch_writes_an_outer_scalar_is_rejected_as_an_operand() {
    let body = format!("erg x: Int = 1 + {IF_WRITES_BY_ASSIGNMENT}; show(n: x);");
    assert_rejected("operand", analyze_main(&body), "if");
}

/// REQ-DIAG-0010, BUG-0146
#[test]
fn a_returned_if_value_whose_branch_adds_to_or_lends_an_outer_scalar_is_rejected() {
    for (label, conditional) in
        [("compound assignment", IF_WRITES_BY_COMPOUND), ("loan", IF_WRITES_BY_LOAN)]
    {
        assert_rejected(label, analyze_returning(&format!("return {conditional};")), "if");
    }
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn a_returned_conditional_is_accepted_whatever_its_branches_do() {
    for (label, body) in [
        ("calls", format!("return {IF_CALLS};")),
        ("case", format!("return {CASE_VALUE};")),
        ("assignment of an outer scalar", format!("return {IF_WRITES_BY_ASSIGNMENT};")),
        ("trapping branch", format!("return {IF_DIVISION};")),
        (
            "nested if",
            "return if c == 0 { if d == 0 { side(n: 1) } else { side(n: 2) } } else { 3 };"
                .to_owned(),
        ),
    ] {
        assert_accepted(label, analyze_returning(&body));
    }
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn an_if_value_with_effects_or_traps_in_a_binding_or_an_operand_is_accepted() {
    for (label, conditional) in [
        ("calls", IF_CALLS),
        ("index", IF_INDEX),
        ("division", IF_DIVISION),
        ("arithmetic", IF_ARITHMETIC),
        ("print statement", IF_STATEMENT),
        ("field write", "if c == 0 { s.x = 5; 1 } else { s.x = 7; 2 }"),
        ("local binding", "if c == 0 { erg q: Int = 3; q } else { erg q: Int = 4; q }"),
    ] {
        assert_accepted(label, analyze_main(&format!("erg x: Int = {conditional}; show(n: x);")));
        assert_accepted(
            label,
            analyze_main(&format!("erg x: Int = 1 + {conditional}; show(n: x);")),
        );
    }
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn a_case_value_with_block_statements_is_accepted_in_a_binding_an_operand_and_an_assignment() {
    let conditional = "case c { 0 => { c = 5; 1; }, _ => { c += 7; 2; }, }";
    for (label, body) in [
        ("binding", format!("erg x: Int = {conditional}; show(n: x);")),
        ("operand", format!("erg x: Int = 1 + {conditional}; show(n: x);")),
        ("assignment", format!("erg x: Int = 0; x = {conditional}; show(n: x);")),
    ] {
        assert_accepted(label, analyze_main(&body));
    }
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn an_if_value_of_literals_and_binding_reads_is_accepted_in_every_position() {
    for (label, position) in ARGUMENT_LIKE_POSITIONS {
        assert_accepted(label, analyze_main(&at(position, IF_TRIVIAL)));
    }
    assert_accepted("assignment", analyze_main(&at(ASSIGNED_VALUE_POSITION, IF_TRIVIAL)));
    assert_accepted("tail", analyze_main(&at(TAIL_POSITION, IF_TRIVIAL)));
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn a_case_value_in_a_condition_or_inside_a_case_value_is_accepted() {
    assert_accepted(
        "condition",
        analyze_main("if d != 0 || case c { 0 => false, _ => true, } { print(int: 1); }"),
    );
    assert_accepted(
        "case in case",
        analyze_main("erg x: Int = case c { 0 => case i { _ => 1, }, _ => 2, }; show(n: x);"),
    );
}

/// REQ-DIAG-0010, BUG-0146
#[test]
fn an_if_value_whose_branch_writes_an_outer_scalar_is_rejected_in_an_argument_like_position() {
    for (label, position) in ARGUMENT_LIKE_POSITIONS {
        assert_rejected(label, analyze_main(&at(position, IF_WRITES_BY_ASSIGNMENT)), "if");
    }
}

/// REQ-DIAG-0012, BUG-0145
#[test]
fn a_conditional_value_inside_a_branch_of_another_conditional_value_is_rejected() {
    for (label, body) in [
        ("if tail", at(TAIL_POSITION, IF_CALLS)),
        ("case tail", at(TAIL_POSITION, CASE_VALUE)),
        (
            "argument of a statement",
            format!(
                "erg x: Int = if d == 0 {{ {} 1 }} else {{ 3 }}; show(n: x);",
                at(ARGUMENT_LIKE_POSITIONS[0].1, IF_CALLS)
            ),
        ),
        (
            "else if condition",
            format!(
                "erg x: Int = if d != 0 {{ 1 }} else if {IF_CALLS} == 1 {{ 2 }} else {{ 3 }}; show(n: x);"
            ),
        ),
    ] {
        let (construct, outcome) = match label {
            "case tail" => ("case", analyze_main(&body)),
            _ => ("if", analyze_main(&body)),
        };
        assert_rejected(label, outcome, construct);
    }
}

/// REQ-DIAG-0007, REQ-DIAG-0010, REQ-DIAG-0012, BUG-0145
#[test]
fn the_message_names_the_construct_and_the_fix() {
    let (_, message, _) = analyze_main(&format!("erg x: Int = {IF_WRITES_BY_ASSIGNMENT};"))
        .expect_err("a branch that writes an outer scalar is rejected");
    assert!(message.contains("`c`") && message.contains("`if` statement"), "{message}");
    let (_, message, _) = analyze_main(&at(TAIL_POSITION, IF_CALLS))
        .expect_err("a conditional inside a branch is rejected");
    assert!(message.contains("inside a branch of another conditional value yet"), "{message}");
    assert!(message.contains("`if` statement that assigns a binding"), "{message}");
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn a_conditional_value_is_accepted_as_an_argument_a_field_an_index_or_an_operand() {
    for (conditional_label, conditional) in [
        ("case", CASE_VALUE),
        ("calls", IF_CALLS),
        ("statements", IF_STATEMENT),
        ("index", IF_INDEX),
        ("division", IF_DIVISION),
        ("arithmetic", IF_ARITHMETIC),
    ] {
        for (label, position) in ARGUMENT_LIKE_POSITIONS {
            assert_accepted(
                &format!("{conditional_label} as {label}"),
                analyze_main(&at(position, conditional)),
            );
        }
    }
}

/// REQ-DIAG-0011, BUG-0145
#[test]
fn an_if_value_with_calls_is_accepted_as_an_assignment_a_condition_and_an_operand_of_or() {
    assert_accepted("assignment", analyze_main(&at(ASSIGNED_VALUE_POSITION, IF_CALLS)));
    assert_accepted("condition", analyze_main(&at(CONDITION_POSITION, IF_CALLS_BOOL)));
    assert_accepted(
        "operand of and",
        analyze_main("erg b: Bool = d != 0 && if c == 0 { side(n: 1) == 1 } else { false };"),
    );
}
