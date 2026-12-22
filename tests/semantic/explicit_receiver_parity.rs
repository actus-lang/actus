//! Parity of the explicit receiver call `verb(self: ROLE x, ...)` with the
//! method form `x.verb(...)` for the moves, roles and loans of the receiver
//! (ADR-0134, step B0). Each program is written only in the explicit form and
//! must give the outcome that the method form gave on the commit that
//! recorded the audit: the same diagnostic code, or acceptance. The method
//! form is deleted by step C, so these tests keep the checks that its separate
//! path performed.

use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The diagnostic code that analysing `source` reports, or `accepted`.
pub fn outcome(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("the program should parse");
    match analyze(&program) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => semantic_diagnostic(&error).code().to_owned(),
    }
}

/// Asserts the outcome of `source`.
pub fn assert_outcome(label: &str, source: &str, expected: &str) {
    assert_eq!(outcome(source), expected, "{label}");
}

const OPS: &str = "struct File { value: Int, } \
role Ops { verb peek(abs self: Self) -> Int; verb eat(dat self: Self) -> Int; \
verb bump(ins self: Self) -> Int; verb reset(ins self: Self); \
verb mix(ins self: Self, ins other: File) -> Int; } \
perform Ops for File { \
verb peek(abs self: File) -> Int { return self.value; } \
verb eat(dat self: File) -> Int { return self.value; } \
verb bump(ins self: File) -> Int { self.value = self.value + 1; return self.value; } \
verb reset(ins self: File) { self.value = 0; } \
verb mix(ins self: File, ins other: File) -> Int { return self.value; } } \
verb plain_eat(dat self: File) -> Int { return self.value; } \
verb plain_mix(ins self: File, ins other: File) -> Int { return self.value; } ";

/// Wraps `body` in a `main` that owns the files `f` and `g`.
fn in_main(body: &str) -> String {
    format!(
        "{OPS}verb main() -> Int {{ erg f = File {{ value: 1, }}; \
         erg g = File {{ value: 2, }}; {body} return 0; }}"
    )
}

/// REQ-OWN-0004
#[test]
fn a_dat_receiver_is_moved_for_the_rest_of_the_verb() {
    assert_outcome(
        "performed",
        &in_main("erg x: Int = eat(self: dat f); erg y: Int = bump(self: ins f);"),
        "E1005",
    );
    assert_outcome(
        "plain",
        &in_main("erg x: Int = plain_eat(self: dat f); erg y: Int = bump(self: ins f);"),
        "E1005",
    );
}

/// REQ-OWN-0004
#[test]
fn a_dat_receiver_cannot_be_dropped_or_moved_twice() {
    assert_outcome("drop", &in_main("erg x: Int = eat(self: dat f); drop(f);"), "E1005");
    assert_outcome(
        "twice",
        &in_main("erg x: Int = eat(self: dat f); erg y: Int = eat(self: dat f);"),
        "E1005",
    );
}

/// REQ-OWN-0004
#[test]
fn dat_receivers_of_two_owners_are_accepted() {
    assert_outcome(
        "two owners",
        &in_main("erg x: Int = eat(self: dat f); erg y: Int = eat(self: dat g);"),
        "accepted",
    );
}

/// REQ-OWN-0014
#[test]
fn a_dat_receiver_moved_in_a_loop_body_is_rejected() {
    assert_outcome("performed", &in_main("loop { erg x: Int = eat(self: dat f); }"), "E1005");
    assert_outcome("plain", &in_main("loop { erg x: Int = plain_eat(self: dat f); }"), "E1005");
}

/// REQ-OWN-0016, REQ-OWN-0116
#[test]
fn a_dat_receiver_moved_on_one_branch_is_rejected_after_the_join() {
    assert_outcome(
        "one branch",
        &in_main("if true { erg x: Int = eat(self: dat f); } erg y: Int = bump(self: ins f);"),
        "E1173",
    );
    assert_outcome(
        "both branches",
        &in_main(
            "if true { erg x: Int = eat(self: dat f); } else { erg x: Int = eat(self: dat f); } \
             erg y: Int = bump(self: ins f);",
        ),
        "E1005",
    );
}

/// REQ-VIEW-0053
#[test]
fn an_ins_receiver_cannot_alias_another_ins_argument() {
    assert_outcome("performed", &in_main("erg x: Int = mix(self: ins f, other: ins f);"), "E1065");
    assert_outcome(
        "plain",
        &in_main("erg x: Int = plain_mix(self: ins f, other: ins f);"),
        "E1065",
    );
    assert_outcome(
        "distinct owners",
        &in_main("erg x: Int = mix(self: ins f, other: ins g);"),
        "accepted",
    );
}

/// REQ-VIEW-0048
#[test]
fn an_ins_receiver_cannot_be_lent_from_an_abs_binding() {
    let source = format!(
        "{OPS}verb take(abs f: File) -> Int {{ return bump(self: ins f); }} \
         verb main() -> Int {{ erg f = File {{ value: 1, }}; return take(f: abs f); }}"
    );
    assert_outcome("abs binding", &source, "E1016");
}

/// REQ-VIEW-0001
#[test]
fn a_receiver_cannot_be_lent_or_moved_while_a_view_of_it_is_live() {
    assert_outcome(
        "ins",
        &in_main("abs v = ref f; erg x: Int = bump(self: ins f); erg y: Int = peek(self: abs v);"),
        "E1016",
    );
    assert_outcome(
        "dat",
        &in_main("abs v = ref f; erg x: Int = eat(self: dat f); erg y: Int = peek(self: abs v);"),
        "E1011",
    );
}

/// REQ-VIEW-0054
#[test]
fn an_ins_receiver_must_be_a_binding_not_a_call_result() {
    let source = format!(
        "{OPS}verb mk() -> File {{ return File {{ value: 1, }}; }} \
         verb main() -> Int {{ erg x: Int = bump(self: ins mk()); return 0; }}"
    );
    assert_outcome("call result", &source, "E1016");
}

/// REQ-OWN-0038
#[test]
fn a_fresh_value_is_accepted_as_a_dat_receiver() {
    assert_outcome(
        "struct literal",
        &in_main("erg x: Int = eat(self: dat File { value: 3, });"),
        "accepted",
    );
    let source = format!(
        "{OPS}verb mk() -> File {{ return File {{ value: 1, }}; }} \
         verb main() -> Int {{ erg x: Int = eat(self: dat mk()); return 0; }}"
    );
    assert_outcome("call result", &source, "accepted");
}

/// REQ-TYPE-0013
#[test]
fn a_dynamic_receiver_must_be_an_abs_binding() {
    let source = format!(
        "{OPS}verb send(erg w: dynamic Ops) -> Int {{ return peek(self: abs w); }} \
         verb main() -> Int {{ erg f = File {{ value: 1, }}; return send(w: dat f); }}"
    );
    assert_outcome("erg dynamic", &source, "E1089");
}

/// The result of a role method is a value of its declared type.
#[test]
fn the_result_of_a_role_method_has_its_declared_type() {
    assert_outcome("mismatch", &in_main("erg b: Bool = bump(self: ins f);"), "E1027");
}

/// A role method without a result gives no value.
#[test]
fn a_role_method_without_a_result_is_not_a_value() {
    assert_outcome("void", &in_main("erg x: Int = reset(self: ins f);"), "E1141");
}

/// The result of a role method takes part in typed expressions like any call.
#[test]
fn the_result_of_a_role_method_is_checked_in_operators_and_conditions() {
    let source = format!(
        "{OPS}verb main() -> Int {{ erg f = File {{ value: 1, }}; abs v = ref f; {{}} return 0; }}"
    );
    let with = |body: &str| source.replace("{}", body);
    assert_outcome("not a Bool", &with("erg b: Bool = peek(self: abs v) + 1;"), "E1027");
    assert_outcome("as a condition", &with("if peek(self: abs v) { }"), "E1063");
    assert_outcome(
        "mixed operands",
        &with("erg b: Bool = true; erg x: Int = peek(self: abs v) + b;"),
        "E1025",
    );
    assert_outcome("comparison", &with("erg b: Bool = peek(self: abs v) == 1;"), "accepted");
}
