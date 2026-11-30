//! Bug #51: the branch-join error names the binding, the state it is in on
//! each path and the construct, in words and without Rust Debug output.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the one error `source` produces.
fn semantic_error(source: &str) -> (String, String) {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("source must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// REQ-OWN-0013
#[test]
fn an_if_that_drops_on_one_path_says_if() {
    let (code, message) = semantic_error(
        "verb main() { erg data: Buffer = Buffer[4]; erg flag: Bool = true; if flag { drop(data); } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `if` leave `data` in different states: dropped on one path, still owned on another"
    );
}

#[test]
fn a_case_that_drops_in_one_arm_says_case() {
    let (code, message) = semantic_error(
        "enum Mode { Fast, Slow, } verb main() { erg data: Buffer = Buffer[4]; erg mode: Mode = Mode.Fast; case abs mode { Mode.Fast => { drop(data); }, Mode.Slow => { }, }; }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `case` leave `data` in different states: dropped on one path, still owned on another"
    );
}

/// REQ-OWN-0016
#[test]
fn a_loop_that_moves_before_break_names_the_loop_exits() {
    let (code, message) = semantic_error(
        "verb main() { erg data: Buffer = Buffer[4]; for erg index in 0..3 { drop(data); break; } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the paths that leave this loop leave `data` in different states: still owned on one path, dropped on another"
    );
}

/// REQ-OWN-0018
#[test]
fn a_short_circuit_operand_that_moves_names_the_operator() {
    let (code, message) = semantic_error(
        "verb eat(dat b: Buffer) -> Bool { return true; } verb main() { erg data: Buffer = Buffer[4]; erg flag: Bool = true; if flag && eat(dat data) { } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the paths through this `&&` or `||` leave `data` in different states: still owned on one path, moved on another"
    );
}
