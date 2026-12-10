//! Bug #59: the role-effect and bounded-contract diagnostics render effect
//! lists and causes as plain words, under the budget that is really broken.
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

const FILE_ROLE: &str =
    "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } ";

#[test]
fn an_added_effect_is_listed_against_a_role_that_allows_none() {
    let source = format!(
        "{FILE_ROLE}perform Writer for File {{ meta effect(\"filesystem\") verb write(abs self: File) -> Int {{ return self.value; }} }} verb main() {{ }}"
    );
    let (code, message) = semantic_error(&source);
    assert_eq!(code, "E1122");
    assert_eq!(
        message,
        "method `write` effects do not match role `Writer`: the role allows none, the implementation declares `filesystem`"
    );
}

#[test]
fn several_effects_are_listed_one_by_one() {
    let source = "struct File { value: Int, } role Writer { meta effect(\"filesystem\") verb write(abs self: Self) -> Int; } perform Writer for File { meta effect(\"filesystem\") meta effect(\"network\") verb write(abs self: File) -> Int { return self.value; } } verb main() { }";
    let (code, message) = semantic_error(source);
    assert_eq!(code, "E1122");
    assert_eq!(
        message,
        "method `write` effects do not match role `Writer`: the role allows `filesystem`, the implementation declares `filesystem`, `network`"
    );
}

#[test]
fn a_callee_without_a_contract_is_reported_under_the_call_budget() {
    let (code, message) = semantic_error(
        "verb helper() -> Int { return 0; } meta bounded(max_iterations: 4u32) verb main() -> Int { helper(); return 0; }",
    );
    assert_eq!(code, "E1130");
    assert_eq!(
        message,
        "bounded contract for `max_calls` cannot be proven: callee `helper` declares no bounded contract"
    );
}

#[test]
fn a_recursive_call_path_is_reported_in_words() {
    let (code, message) = semantic_error(
        "meta bounded(max_call_depth: 8u32) verb down(erg n: Int) -> Int { return down(n: erg n); } verb main() { }",
    );
    assert_eq!(code, "E1130");
    assert_eq!(
        message,
        "bounded contract for `max_call_depth` cannot be proven: the body has a recursive call path"
    );
}

#[test]
fn an_unbounded_loop_is_reported_in_words() {
    let (code, message) = semantic_error(
        "meta bounded(max_iterations: 100u32) verb scan(erg count: u32) -> Int { for erg index: u32 in 0u32..count { } return 0; } verb main() { }",
    );
    assert_eq!(code, "E1130");
    assert_eq!(
        message,
        "bounded contract for `max_iterations` cannot be proven: the body has an unbounded path"
    );
}

#[test]
fn a_numeric_overrun_keeps_the_limit_and_the_requirement() {
    let (code, message) = semantic_error(
        "meta bounded(max_iterations: 4u32) verb scan() -> Int { for erg index: u32 in 0u32..8u32 { } return 0; } verb main() { }",
    );
    assert_eq!(code, "E1130");
    assert_eq!(message, "bounded contract for `max_iterations` allows 4, but the body requires 8");
}
