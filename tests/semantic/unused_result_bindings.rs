//! A binding that holds a `Result` or an `Option` and that nothing uses is `E1120`
//! (ADR-0090, REQ-TYPE-0023): the value was produced and nobody took part in its outcome.

use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, UnhandledCarrier, analyze};

/// Declarations that the programs below call: a `Result`, an `Option`, a generic `Result`, a
/// verb of each role that takes a `Result`, and a verb marked `meta must_use`.
const PRELUDE: &str = "\
verb parse(dat x: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(x); } \
verb first(dat x: Int) -> Option[Int] { return Option[Int].Some(x); } \
verb wrap[T](dat x: T) -> Result[T, Int] { return Result[T, Int].Ok(x); } \
verb look(abs r: Result[Int, Int]) -> Int { return 0; } \
verb lend(ins r: Result[Int, Int]) -> Int { return 0; } \
verb take(dat r: Result[Int, Int]) -> Int { return 0; } \
meta must_use(\"check the status\") verb status() -> Int { return 0; } ";

fn analyze_body(declarations: &str, body: &str) -> Result<(), SemanticError> {
    let source = format!("{PRELUDE}{declarations} verb main() -> Int {{ {body} return 0; }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("the program should parse")).map(|_| ())
}

fn rejected(body: &str) -> SemanticError {
    analyze_body("", body).expect_err("the program should be rejected")
}

fn assert_unused_binding(error: &SemanticError, carrier: UnhandledCarrier, binding: &str) {
    let SemanticErrorKind::UnhandledValueIgnored(value) = &error.kind else {
        panic!("not an unhandled value: {error:?}");
    };
    assert_eq!(value.carrier, carrier, "{error:?}");
    assert_eq!(value.unused_binding.as_ref().map(|unused| unused.name.as_str()), Some(binding));
    assert_eq!(semantic_diagnostic(error).code(), "E1120");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_result_binding_is_rejected_with_a_builtin_reason() {
    let error = rejected("erg r = parse(x: dat 1);");
    assert_unused_binding(&error, UnhandledCarrier::Result, "r");
    let message = semantic_diagnostic(&error).message().to_owned();
    assert!(message.contains("binding `r`") && message.contains("never used"), "{message}");
    assert!(message.contains("a `Result` carries an error that must be handled"), "{message}");
}

/// REQ-TYPE-0023, REQ-OWN-0066
#[test]
fn the_name_of_a_binding_does_not_say_who_declares_it() {
    let error = rejected("erg __actus_generated_0 = parse(x: dat 1);");
    assert_unused_binding(&error, UnhandledCarrier::Result, "__actus_generated_0");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_option_binding_is_rejected() {
    let error = rejected("erg o = first(x: dat 1);");
    assert_unused_binding(&error, UnhandledCarrier::Option, "o");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_generic_result_binding_is_rejected() {
    let error = rejected("erg w = wrap[Int](x: dat 1);");
    assert_unused_binding(&error, UnhandledCarrier::Result, "w");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_binding_with_a_declared_type_or_a_constructor_is_rejected() {
    let declared = rejected("erg r: Result[Int, Int] = parse(x: dat 1);");
    assert_unused_binding(&declared, UnhandledCarrier::Result, "r");
    let constructor = rejected("erg c = Result[Int, Int].Ok(1);");
    assert_unused_binding(&constructor, UnhandledCarrier::Result, "c");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_binding_in_a_nested_scope_is_rejected_at_its_declaration() {
    let error = rejected("if true { erg r = parse(x: dat 1); }");
    assert_unused_binding(&error, UnhandledCarrier::Result, "r");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_that_is_read_or_given_to_drop_is_used() {
    analyze_body("", "erg r = parse(x: dat 1); drop(r);").expect("drop is the explicit discard");
    analyze_body("", "erg o = first(x: dat 1); drop(o);").expect("drop of an option");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_passed_in_each_role_is_used() {
    analyze_body("", "erg r = parse(x: dat 1); look(r: abs r);").expect("abs argument");
    analyze_body("", "erg r = parse(x: dat 1); lend(r: ins r);").expect("ins argument");
    analyze_body("", "erg r = parse(x: dat 1); take(r: dat r);").expect("dat argument");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_that_is_matched_returned_or_propagated_is_used() {
    analyze_body(
        "",
        "erg r = parse(x: dat 1); return case dat r { Result.Ok(v) => v, Result.Err(e) => e, };",
    )
    .expect("a case over the binding");
    analyze_body(
        "verb pass() -> Result[Int, Int] { erg r = parse(x: dat 1); return r; }",
        "drop(pass());",
    )
    .expect("a returned binding");
    analyze_body(
        "verb forward() -> Result[Int, Int] { erg r = parse(x: dat 1); r?; \
return Result[Int, Int].Ok(2); }",
        "drop(forward());",
    )
    .expect("a binding used with `?`");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_used_in_one_branch_only_is_not_reported() {
    analyze_body("", "erg r = parse(x: dat 1); if true { look(r: abs r); }")
        .expect("the use is counted over the whole scope, not per path");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_that_is_assigned_from_or_assigned_to_counts_as_mentioned() {
    analyze_body("", "erg r = parse(x: dat 1); erg s = r; drop(s);").expect("assigned from");
    analyze_body("", "erg r = parse(x: dat 1); r = parse(x: dat 2); drop(r);")
        .expect("assigned to, and used afterwards");
    analyze_body("", "erg r = parse(x: dat 1); r = parse(x: dat 2);")
        .expect("a replaced value is not examined: the name is mentioned");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn a_binding_of_any_other_type_is_unchanged() {
    analyze_body("", "erg n: Int = 5;").expect("an unused scalar");
    analyze_body("", "erg buffer: Buffer = Buffer[4];").expect("an unused buffer");
    analyze_body("", "erg code = status();")
        .expect("the value of a must-use verb that is not a Result is not examined");
}

/// REQ-TYPE-0023, BUG-0155
#[test]
fn an_unused_binding_of_a_verb_marked_must_use_that_returns_a_result_is_rejected() {
    let declarations = "meta must_use(\"look at the outcome\") verb marked() -> Result[Int, Int] { \
return Result[Int, Int].Ok(1); }";
    let error = analyze_body(declarations, "erg m = marked();").expect_err("an unused result");
    assert_unused_binding(&error, UnhandledCarrier::Result, "m");
}
