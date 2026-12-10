//! A call `name(self: ROLE x, ...)` resolves to the verb or role method whose
//! `self` parameter takes the type of `x` (ADR-0134).

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, SemanticModel, analyze};

fn analyze_source(source: &str) -> Result<SemanticModel, SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

const COUNTER: &str = "role Counter { verb bump(ins self: Self) -> Int; } \
struct C { n: Int, } \
perform Counter for C { verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } } ";

const FILE: &str = "struct File { value: Int, } \
role Reader { verb peek(abs self: Self) -> Int; } \
role Eater { verb eat(dat self: Self) -> Int; } \
role Writer { verb write(abs self: Self) -> Int; } \
perform Reader for File { verb peek(abs self: File) -> Int { return self.value; } } \
perform Eater for File { verb eat(dat self: File) -> Int { return self.value; } } \
perform Writer for File { verb write(abs self: File) -> Int { return self.value; } } ";

/// REQ-TYPE-0012
#[test]
fn resolves_an_ins_receiver_to_the_method_of_a_perform() {
    let source = format!(
        "{COUNTER}verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: ins c); }}"
    );
    let model = analyze_source(&source).expect("the performed method should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert_eq!(model.receiver_calls[0].callee, "bump");
    assert_eq!(model.reachable_performances.len(), 1);
    assert_eq!(model.reachable_performances[0].role_name, "Counter");
    assert_eq!(model.reachable_performances[0].target_type, "C");
}

/// REQ-TYPE-0012
#[test]
fn resolves_an_abs_receiver_to_the_method_of_a_perform() {
    let source = format!(
        "{FILE}verb main() -> Int {{ erg file = File {{ value: 1, }}; return peek(self: abs file); }}"
    );
    let model = analyze_source(&source).expect("the abs method should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert_eq!(model.reachable_performances[0].method_name, "peek");
}

/// REQ-TYPE-0012
#[test]
fn resolves_a_dat_receiver_to_the_method_of_a_perform_and_moves_the_owner() {
    let source = format!(
        "{FILE}verb main() -> Int {{ erg file = File {{ value: 1, }}; return eat(self: dat file); }}"
    );
    let model = analyze_source(&source).expect("the dat method should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert!(matches!(model.bindings[0].ownership, actus::semantic::OwnershipState::Moved));
}

/// REQ-TYPE-0012
#[test]
fn resolves_a_generic_receiver_to_the_method_of_its_bound_role() {
    let source = format!(
        "{COUNTER}verb via[T: Counter](ins item: T) -> Int {{ return bump(self: ins item); }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; return via(item: ins c); }}"
    );
    let model = analyze_source(&source).expect("the bound method should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert_eq!(model.receiver_calls[0].callee, "bump");
}

/// REQ-TYPE-0012
#[test]
fn resolves_a_dynamic_receiver_to_the_method_of_its_role() {
    let source = format!(
        "{FILE}verb send(abs writer: dynamic Writer) -> Int {{ return write(self: abs writer); }} \
         verb main() -> Int {{ erg file = File {{ value: 1, }}; return send(writer: ref file); }}"
    );
    let model = analyze_source(&source).expect("the dynamic method should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert_eq!(model.receiver_calls[0].callee, "write");
    assert!(
        model.reachable_performances.iter().any(|performance| performance.method_name == "write")
    );
}

/// REQ-TYPE-0012
#[test]
fn keeps_a_plain_verb_with_that_first_parameter_an_ordinary_call() {
    let source = "struct C { n: Int, } verb bump(ins self: C) -> Int { self.n = self.n + 1; return self.n; } \
                  verb main() -> Int { erg c = C { n: 1, }; return bump(self: ins c); }";
    let model = analyze_source(source).expect("the plain verb should resolve");
    assert!(model.receiver_calls.is_empty());
}

/// REQ-TYPE-0012
#[test]
fn selects_the_role_method_when_the_plain_verb_takes_another_type() {
    let source = format!(
        "{COUNTER}struct D {{ n: Int, }} verb bump(ins self: D) -> Int {{ return 0; }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: ins c); }}"
    );
    let model = analyze_source(&source).expect("the method of the performed type should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
}

/// REQ-TYPE-0012
#[test]
fn rejects_a_call_when_no_verb_or_method_takes_the_type() {
    let source = format!(
        "{COUNTER}struct D {{ n: Int, }} verb main() -> Int {{ erg d = D {{ n: 1, }}; return bump(self: ins d); }}"
    );
    let error = analyze_source(&source).expect_err("no method takes D");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownVerb { ref name } if name == "bump"));
}

/// REQ-TYPE-0012
#[test]
fn rejects_an_unknown_name_with_a_self_argument() {
    let source = format!(
        "{COUNTER}verb main() -> Int {{ erg c = C {{ n: 1, }}; return missing(self: ins c); }}"
    );
    let error = analyze_source(&source).expect_err("no verb is named `missing`");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownVerb { ref name } if name == "missing"));
}

/// REQ-TYPE-0012
#[test]
fn checks_the_written_receiver_role_against_the_method() {
    let source = format!(
        "{COUNTER}verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: abs c); }}"
    );
    let error = analyze_source(&source).expect_err("an abs receiver does not satisfy `ins self`");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidArgumentRole { ref callee, ref parameter }
            if callee == "bump" && parameter == "self"
    ));
}

/// REQ-TYPE-0012
#[test]
fn rejects_a_receiver_with_no_role_written_for_an_ins_method() {
    let source =
        format!("{COUNTER}verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: c); }}");
    let error = analyze_source(&source).expect_err("an owner is not lent without `ins`");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidArgumentRole { ref callee, .. } if callee == "bump"
    ));
}

fn ambiguous_candidates(source: &str) -> (String, Vec<String>) {
    let error = analyze_source(source).expect_err("the call should be ambiguous");
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1153");
    match error.kind {
        SemanticErrorKind::AmbiguousReceiverCall { callee, candidates } => (callee, candidates),
        other => panic!("expected AmbiguousReceiverCall, found {other:?}"),
    }
}

/// REQ-TYPE-0012
#[test]
fn rejects_a_call_that_a_plain_verb_and_a_role_method_both_take() {
    let source = format!(
        "{COUNTER}verb bump(ins self: C) -> Int {{ return 0; }} \
         verb main() -> Int {{ erg c = C {{ n: 1, }}; return bump(self: ins c); }}"
    );
    let (callee, candidates) = ambiguous_candidates(&source);
    assert_eq!(callee, "bump");
    assert_eq!(candidates, ["verb `bump`", "role `Counter` performed for `C`"]);
}

/// REQ-TYPE-0012
#[test]
fn rejects_a_call_that_two_performed_roles_both_take() {
    let source = "struct C { n: Int, } \
        role Left { verb ping(abs self: Self) -> Int; } role Right { verb ping(abs self: Self) -> Int; } \
        perform Left for C { verb ping(abs self: C) -> Int { return 1; } } \
        perform Right for C { verb ping(abs self: C) -> Int { return 2; } } \
        verb main() -> Int { erg c = C { n: 1, }; return ping(self: abs c); }";
    let (callee, candidates) = ambiguous_candidates(source);
    assert_eq!(callee, "ping");
    assert_eq!(candidates, ["role `Left` performed for `C`", "role `Right` performed for `C`"]);
}

/// REQ-TYPE-0012
#[test]
fn rejects_a_call_that_two_bound_roles_of_a_generic_receiver_both_take() {
    let source = "role Left { verb ping(abs self: Self) -> Int; } \
        role Right { verb ping(abs self: Self) -> Int; } \
        verb through[T: Left + Right](abs item: T) -> Int { return ping(self: abs item); }";
    let (callee, candidates) = ambiguous_candidates(source);
    assert_eq!(callee, "ping");
    assert_eq!(candidates, ["role `Left` that bounds `T`", "role `Right` that bounds `T`"]);
}
