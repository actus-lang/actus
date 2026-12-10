//! BUG-0206: `meta realtime` refuses every recursive call path that a realtime
//! verb or performed method reaches, on the call graph that `meta bounded`
//! reads (src/semantic/analyzer/bounded/graph.rs), not only a direct call of
//! itself.

/// The code that analysing `source` reports, or `accepted`.
fn outcome(source: &str) -> String {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    match actus::semantic::analyze(&program) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

/// REQ-EFF-0005, BUG-0206
#[test]
fn two_realtime_verbs_that_call_each_other_are_rejected() {
    let source = "meta realtime verb f() -> Int { return g(); } \
         meta realtime verb g() -> Int { return f(); } verb main() -> Int { return 0; }";
    assert_eq!(outcome(source), "E1129");
}

/// The path leaves the realtime contract through `g` and comes back.
///
/// REQ-EFF-0005, BUG-0206
#[test]
fn a_realtime_verb_that_comes_back_through_a_plain_verb_is_rejected() {
    let source = "meta realtime verb f() -> Int { return g(); } \
         verb g() -> Int { return f(); } verb main() -> Int { return 0; }";
    assert_eq!(outcome(source), "E1129");
}

/// REQ-EFF-0005, BUG-0206
#[test]
fn a_realtime_verb_that_reaches_a_recursive_verb_is_rejected() {
    let source = "meta realtime verb f() -> Int { return g(); } \
         verb g() -> Int { return g(); } verb main() -> Int { return 0; }";
    assert_eq!(outcome(source), "E1129");
}

/// REQ-EFF-0005, BUG-0206
#[test]
fn a_realtime_verb_whose_calls_reach_no_cycle_is_accepted() {
    let source = "meta realtime verb f() -> Int { return g(); } \
         verb g() -> Int { return 1; } verb main() -> Int { return 0; }";
    assert_eq!(outcome(source), "accepted");
}

/// The cycle runs through the role methods `first` and `second`.
///
/// REQ-EFF-0005, BUG-0206
#[test]
fn a_realtime_role_method_in_a_cycle_of_role_methods_is_rejected() {
    let source = "struct S { v: Int, } \
         role Step { verb first(abs self: Self) -> Int; verb second(abs self: Self) -> Int; } \
         perform Step for S { meta realtime verb first(abs self: S) -> Int { \
         return second(self: abs self); } \
         verb second(abs self: S) -> Int { return first(self: abs self); } } \
         verb main() -> Int { return 0; }";
    assert_eq!(outcome(source), "E1129");
}
