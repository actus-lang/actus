//! Every `Result` and every `Option` is implicitly must-use (ADR-0090, REQ-TYPE-0018 to
//! REQ-TYPE-0022): a statement that discards one is `E1120`, the explicit discard is
//! `drop(call);`, and the tail of an arm whose value is used is the value, not a discard.

use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, UnhandledCarrier, analyze};

/// Declarations that the programs below call: a `Result`, an `Option`, a generic `Result` and a
/// verb that is marked `meta must_use`.
const PRELUDE: &str = "struct Holder { erg bytes: Buffer, } \
verb parse(dat x: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(x); } \
verb first(dat x: Int) -> Option[Int] { return Option[Int].Some(x); } \
verb wrap[T](dat x: T) -> Result[T, Int] { return Result[T, Int].Ok(x); } \
verb make() -> Result[Holder, Int] { return Result[Holder, Int].Ok(Holder { bytes: Buffer[8], }); } \
meta must_use(\"check the status\") verb status() -> Int { return 0; } \
meta must_use(\"look at the outcome\") verb marked(dat x: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(x); } ";

fn analyze_body(declarations: &str, body: &str) -> Result<(), SemanticError> {
    let source = format!("{PRELUDE}{declarations} verb main() -> Int {{ {body} return 0; }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("the program should parse")).map(|_| ())
}

fn rejected(declarations: &str, body: &str) -> SemanticError {
    analyze_body(declarations, body).expect_err("the program should be rejected")
}

fn assert_ignored(error: &SemanticError, carrier: UnhandledCarrier, callee: Option<&str>) {
    assert!(
        matches!(
            &error.kind,
            SemanticErrorKind::UnhandledValueIgnored(value)
                if value.carrier == carrier && value.callee.as_deref() == callee
        ),
        "{error:?}"
    );
    assert_eq!(semantic_diagnostic(error).code(), "E1120");
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_discarded_result_is_rejected_with_a_builtin_reason() {
    let error = rejected("", "parse(x: dat 1);");
    assert_ignored(&error, UnhandledCarrier::Result, Some("parse"));
    let message = semantic_diagnostic(&error).message().to_owned();
    assert!(message.contains("a `Result` carries an error that must be handled"), "{message}");
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_discarded_option_is_rejected() {
    let error = rejected("", "first(x: dat 1);");
    assert_ignored(&error, UnhandledCarrier::Option, Some("first"));
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_discarded_generic_result_is_rejected() {
    let error = rejected("", "wrap[Int](x: dat 1);");
    assert_ignored(&error, UnhandledCarrier::Result, Some("wrap[Int]"));
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_discarded_result_binding_and_constructor_are_rejected() {
    let binding = rejected("", "erg r = parse(x: dat 1); r;");
    assert_ignored(&binding, UnhandledCarrier::Result, None);
    let constructor = rejected("", "Result[Int, Int].Ok(1);");
    assert_ignored(&constructor, UnhandledCarrier::Result, None);
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_verb_marked_must_use_keeps_its_own_reason() {
    let error = rejected("", "marked(x: dat 1);");
    assert!(
        matches!(
            &error.kind,
            SemanticErrorKind::MustUseIgnored { callee, reason }
                if callee == "marked" && reason == "look at the outcome"
        ),
        "{error:?}"
    );
    let error = rejected("", "status();");
    assert!(matches!(&error.kind, SemanticErrorKind::MustUseIgnored { .. }), "{error:?}");
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn a_used_result_is_accepted() {
    analyze_body("", "erg r = parse(x: dat 1); drop(r);").expect("a bound result");
    analyze_body(
        "",
        "erg r = first(x: dat 1); return case dat r { Option.Some(v) => v, Option.None => 0, };",
    )
    .expect("a returned case over a binding");
}

/// REQ-TYPE-0018, BUG-0155
#[test]
fn the_try_operator_handles_a_result_that_the_verb_can_propagate() {
    let declarations =
        "verb forward() -> Result[Int, Int] { parse(x: dat 1)?; return Result[Int, Int].Ok(2); }";
    analyze_body(declarations, "").expect("`f()?;` handles the result");
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_of_a_call_discards_its_result_explicitly() {
    analyze_body("", "drop(parse(x: dat 1));").expect("drop of a Result");
    analyze_body("", "drop(first(x: dat 1));").expect("drop of an Option");
    analyze_body("", "drop(wrap[Int](x: dat 1));").expect("drop of a generic Result");
    analyze_body("", "drop(make());").expect("drop of a Result that holds an owned value");
    analyze_body("", "drop(Result[Int, Int].Ok(1));").expect("drop of a constructor");
    analyze_body("", "drop(Buffer[8]);").expect("drop of a buffer literal");
    analyze_body("", "drop(Holder { bytes: Buffer[8], });").expect("drop of a struct literal");
    analyze_body("", "drop(Result[Int, Int].Ok(1));").expect("drop of a constructor");
    analyze_body("", "drop(Buffer[8]);").expect("drop of a buffer literal");
    analyze_body("", "drop(Holder { bytes: Buffer[8], });").expect("drop of a struct literal");
    analyze_body("", "drop(marked(x: dat 1));")
        .expect("drop counts as the use of a must-use result");
    analyze_body("", "drop(status());").expect("drop counts as the use of a must-use status");
}

/// REQ-TYPE-0020, REQ-CLEAN-0034, BUG-0155
#[test]
fn drop_of_a_binding_keeps_its_meaning() {
    analyze_body("", "erg buffer: Buffer = Buffer[4]; drop(buffer);").expect("drop of a binding");
    let error = rejected("", "erg buffer: Buffer = Buffer[4]; drop(buffer); drop(buffer);");
    assert!(matches!(&error.kind, SemanticErrorKind::DoubleDrop { name } if name == "buffer"));
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_does_not_accept_a_value_that_is_not_fresh() {
    for body in ["drop(1);", "erg r = parse(x: dat 1); drop(r.x);", "drop(1 + 2);"] {
        let source = format!("{PRELUDE} verb main() -> Int {{ {body} return 0; }}");
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty());
        assert!(parse(tokens).is_err(), "`{body}` must not parse");
    }
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn the_tail_of_an_arm_of_a_used_case_is_its_value() {
    let declarations = "verb arm() -> Result[Int, Int] { erg r = parse(x: dat 1); \
return case dat r { Result.Ok(v) => { erg doubled = v + v; parse(x: dat doubled); }, \
Result.Err(e) => Result[Int, Int].Err(e), }; }";
    analyze_body(declarations, "").expect("the tail of a returned case is its value");
    let bound = "verb bound() -> Int { erg r = parse(x: dat 1); \
erg out = case dat r { Result.Ok(v) => parse(x: dat v), Result.Err(e) => parse(x: dat e), }; \
return case dat out { Result.Ok(v) => v, Result.Err(e) => e, }; }";
    analyze_body(bound, "").expect("an arm that is an expression of a bound case is its value");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn a_case_that_is_the_tail_of_an_arm_whose_value_is_used_is_that_value() {
    let declarations = "verb nested() -> Int { erg r = parse(x: dat 1); erg k = parse(x: dat 2); \
erg out = case dat r { Result.Ok(v) => { case abs k { Result.Ok(w) => parse(x: dat 1), \
Result.Err(e) => parse(x: dat 2), }; }, Result.Err(e) => parse(x: dat 3), }; drop(out); return 0; }";
    analyze_body(declarations, "").expect("the tail case is the value of the arm");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn the_tail_of_a_branch_of_a_used_if_is_its_value() {
    let declarations = "verb pick(dat x: Int) -> Result[Int, Int] { \
return if x > 0 { parse(x: dat x) } else { parse(x: dat 3); }; }";
    analyze_body(declarations, "").expect("the tails of a returned if are its value");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn a_case_statement_discards_the_result_of_an_arm() {
    let expression_arm = rejected(
        "",
        "erg r = parse(x: dat 1); case dat r { Result.Ok(v) => parse(x: dat v), Result.Err(e) => parse(x: dat e), };",
    );
    assert_ignored(&expression_arm, UnhandledCarrier::Result, Some("parse"));
    let block_arm = rejected(
        "",
        "erg r = parse(x: dat 1); case dat r { Result.Ok(v) => { parse(x: dat v); }, Result.Err(e) => { erg z = e; }, };",
    );
    assert_ignored(&block_arm, UnhandledCarrier::Result, Some("parse"));
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn an_if_statement_discards_the_result_of_a_branch() {
    let error = rejected("", "if true { parse(x: dat 1); }");
    assert_ignored(&error, UnhandledCarrier::Result, Some("parse"));
    analyze_body("", "if true { drop(parse(x: dat 1)); }").expect("an explicit discard");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn a_statement_in_the_middle_of_an_arm_is_still_a_discard() {
    let declarations = "verb arm() -> Result[Int, Int] { erg r = parse(x: dat 1); \
return case dat r { Result.Ok(v) => { parse(x: dat v); parse(x: dat v); }, \
Result.Err(e) => Result[Int, Int].Err(e), }; }";
    let error = rejected(declarations, "");
    assert_ignored(&error, UnhandledCarrier::Result, Some("parse"));
}

/// REQ-TYPE-0022, BUG-0155
#[test]
fn console_calls_have_no_value_and_are_not_affected() {
    analyze_body("", "println(int: 1); print(int: 2); eprintln(int: 3); eprint(int: 4); flush();")
        .expect("console statements carry no value");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn the_tail_of_a_used_arm_is_its_value_for_a_verb_marked_must_use_too() {
    let declarations = "verb tails(dat x: Int) -> Int { \
erg picked = if x > 0 { status() } else { 0 }; \
erg r = parse(x: dat x); \
erg out = case dat r { Result.Ok(v) => { erg a = v; status(); }, Result.Err(e) => e, }; \
return picked + out; } \
verb tails_result(dat x: Int) -> Result[Int, Int] { \
return if x > 0 { marked(x: dat x) } else { marked(x: dat 2); }; }";
    analyze_body(declarations, "").expect("a must-use tail of a used arm is its value");
}

/// REQ-TYPE-0019, BUG-0155
#[test]
fn a_statement_case_or_if_still_discards_a_must_use_call_in_an_arm() {
    let case_statement = rejected(
        "",
        "erg r = parse(x: dat 1); case dat r { Result.Ok(v) => { status(); }, Result.Err(e) => { erg z = e; }, };",
    );
    assert!(
        matches!(&case_statement.kind, SemanticErrorKind::MustUseIgnored { callee, .. } if callee == "status")
    );
    let if_statement = rejected("", "if true { status(); }");
    assert!(
        matches!(&if_statement.kind, SemanticErrorKind::MustUseIgnored { callee, .. } if callee == "status")
    );
}

/// Wraps `statement` in each block that a statement `case`, a statement `if` and a loop nested
/// in an arm give it, with `marked` (a `Result`) and `index` (an `Int`) in scope.
fn in_statement_blocks(statement: &str) -> Vec<String> {
    let step = "verb step() -> Result[Int, Int] { return Result[Int, Int].Ok(0); } \
struct Slot { erg field: Result[Int, Int], } \
meta must_use(\"look at the outcome\") verb keep(dat x: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(x); } ";
    let arm = format!("erg marked = step(); {statement}");
    let bodies = [
        format!("case dat created {{ Option.None => {{}}, Option.Some(index) => {{ {arm} }}, }};"),
        format!("drop(created); erg index = 3; if true {{ {arm} }}"),
        format!(
            "case dat created {{ Option.None => {{}}, Option.Some(index) => {{ loop {{ {arm} break; }} }}, }};"
        ),
    ];
    bodies
        .iter()
        .map(|body| {
            format!(
                "{step} verb nested() -> Int {{ erg created: Option[Int] = Option[Int].Some(4); \
erg result: Result[Int, Int] = Result[Int, Int].Err(0); \
erg slot = Slot {{ field: Result[Int, Int].Ok(1), }}; {body} \
return case dat result {{ Result.Ok(value) => value, Result.Err(code) => code, }}; }}"
            )
        })
        .collect()
}

const MARKED_CASE: &str = "case dat marked { Result.Err(_) => Result[Int, Int].Err(1), \
Result.Ok(_) => Result[Int, Int].Ok(index), }";

/// REQ-TYPE-0019, BUG-0173
#[test]
fn an_assigned_case_inside_a_statement_block_is_a_used_value() {
    for declarations in in_statement_blocks(&format!("result = {MARKED_CASE};")) {
        analyze_body(&declarations, "").expect("an assigned case is a used value");
    }
}

/// REQ-TYPE-0019, BUG-0173
#[test]
fn a_bound_case_inside_a_statement_block_is_a_used_value() {
    for declarations in in_statement_blocks(&format!("erg bound = {MARKED_CASE}; result = bound;"))
    {
        analyze_body(&declarations, "").expect("a bound case is a used value");
    }
}

/// REQ-TYPE-0019, BUG-0173
#[test]
fn a_case_assigned_to_a_field_inside_a_statement_block_is_a_used_value() {
    for declarations in in_statement_blocks(&format!("slot.field = {MARKED_CASE};")) {
        analyze_body(&declarations, "").expect("a case assigned to a field is a used value");
    }
}

/// REQ-TYPE-0019, BUG-0173
#[test]
fn an_assigned_case_of_must_use_calls_inside_a_statement_block_is_a_used_value() {
    let marked_arms = "case dat marked { Result.Err(_) => keep(x: dat 1), \
Result.Ok(_) => keep(x: dat index), }";
    for declarations in in_statement_blocks(&format!("result = {marked_arms};")) {
        analyze_body(&declarations, "").expect("the arms of an assigned case are its value");
    }
}

/// REQ-TYPE-0019, BUG-0173
#[test]
fn a_returned_case_inside_a_statement_block_is_a_used_value() {
    let returned = "return case dat marked { Result.Err(_) => 1, Result.Ok(_) => index, };";
    for declarations in in_statement_blocks(returned) {
        analyze_body(&declarations, "").expect("a returned case is a used value");
    }
}

/// REQ-TYPE-0019, BUG-0173
#[test]
fn a_statement_in_a_statement_block_is_still_a_discard() {
    let nested_case = format!("{MARKED_CASE};");
    for declarations in in_statement_blocks(&nested_case) {
        let error = rejected(&declarations, "");
        assert_ignored(&error, UnhandledCarrier::Result, None);
    }
    for declarations in in_statement_blocks("step(); drop(marked);") {
        let error = rejected(&declarations, "");
        assert_ignored(&error, UnhandledCarrier::Result, Some("step"));
    }
}

/// An `if` whose value no place takes discards what its arms end in, whether it stands in
/// parentheses as a statement or ends an arm of a `case` statement, at every depth.
/// REQ-TYPE-0019
#[test]
fn an_if_that_nothing_receives_discards_the_value_of_each_arm() {
    let arms = |value: &str| format!("if n > 2 {{ {value} }} else {{ {value} }}");
    for (value, carrier, callee) in [
        ("parse(x: dat 1)", UnhandledCarrier::Result, Some("parse")),
        ("first(dat 1)", UnhandledCarrier::Option, Some("first")),
        ("Option[Int].None", UnhandledCarrier::Option, None),
        ("held", UnhandledCarrier::Result, None),
    ] {
        let value = value.replace("first(dat 1)", "first(x: dat 1)");
        let plain = arms(&value);
        for discarded in [
            format!("({plain});"),
            format!("case n {{ 3 => {plain}, _ => {{ }}, }};"),
            format!("case n {{ 3 => {{ ({plain}); }}, _ => {{ }}, }};"),
            format!("(if n > 5 {{ ({plain}) }} else {{ ({plain}) }});"),
            format!("(if n > 5 {{ {value} }} else {plain});"),
        ] {
            let body = format!("erg n = 3; erg held = parse(x: dat 4); {discarded}");
            assert_ignored(&rejected("", &body), carrier, callee);
        }
        let owner = if value == "held" { "" } else { "drop(held); " };
        let used = format!(
            "erg n = 3; erg held = parse(x: dat 4); {owner}erg kept = {plain}; drop(kept);"
        );
        analyze_body("", &used).unwrap_or_else(|error| panic!("{used}: {error:?}"));
    }
    let marked = rejected("", &format!("erg n = 3; ({});", arms("status()")));
    assert_eq!(semantic_diagnostic(&marked).code(), "E1120");
    analyze_body("", &format!("erg n = 3; ({});", arms("n + 1"))).expect("a number may be dropped");
}
