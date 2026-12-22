//! What leaves a verb through the arms of a conditional (BUG-0287, GitHub issue #228): an arm
//! of an `if` or a `case` is judged as the expression that it yields is judged when it is
//! written alone, for every role of what the arm names, at every depth and in every place that
//! takes the value of the conditional.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{OwnershipState, SemanticError, SemanticModel, analyze};

const PRELUDE: &str = "struct Holder { erg buf: Buffer, } verb eat(dat b: Buffer) {} \
verb same(abs b: Buffer) -> abs Buffer { return b; } \
verb size(abs b: Buffer) -> Int { return buffer_length(buffer: abs b); } ";

/// The conditionals that yield `leaf` on one path and `other` on the others.
fn conditionals(leaf: &str, other: &str) -> Vec<String> {
    vec![
        format!("case flag {{ true => {leaf}, false => {other}, }}"),
        format!("if flag {{ {leaf} }} else {{ {other} }}"),
        format!("case flag {{ true => {{ println(int: 1); {leaf}; }}, false => {other}, }}"),
        format!("if flag {{ println(int: 1); {leaf} }} else {{ {other} }}"),
        format!(
            "if flag {{ case flag {{ true => {leaf}, false => {other}, }} }} else {{ {other} }}"
        ),
        format!(
            "case flag {{ true => if flag {{ {leaf} }} else {{ {other} }}, false => {other}, }}"
        ),
        format!(
            "case flag {{ true => {{ case flag {{ true => {leaf}, false => {other}, }}; }}, false => {other}, }}"
        ),
        format!(
            "case flag {{ true => {{ if flag {{ {leaf}; }} else {{ {other}; }} }}, false => {other}, }}"
        ),
        format!("if flag {{ {other} }} else if flag {{ {leaf} }} else {{ {other} }}"),
        format!("case flag {{ true => ({leaf}), false => {other}, }}"),
    ]
}

/// The places that take `value` as an owner: the result that the verb declares and its body.
fn places(value: &str) -> Vec<(&'static str, String)> {
    vec![
        ("Buffer", format!("return {value};")),
        ("Buffer", format!("erg got = {value}; return got;")),
        ("Int", format!("erg got = {value}; eat(b: dat got); return 1;")),
        ("Holder", format!("return Holder {{ buf: {value}, }};")),
        ("Option[Buffer]", format!("return Option[Buffer].Some({value});")),
        ("Buffer", format!("erg got = Buffer[1]; got = {value}; return got;")),
    ]
}

fn analyze_verb(
    parameters: &str,
    result: &str,
    body: &str,
) -> Result<SemanticModel, SemanticError> {
    let source = format!(
        "{PRELUDE}verb pick(erg flag: Bool, {parameters}) -> {result} {{ {body} }} verb main() {{}}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).unwrap_or_else(|error| panic!("{body}: {error:?}")))
}

/// The code and the message of the error of the verb.
fn rejection(parameters: &str, result: &str, body: &str) -> (String, String) {
    let error =
        analyze_verb(parameters, result, body).err().unwrap_or_else(|| panic!("accepted: {body}"));
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// Checks that every conditional that yields `leaf`, with the same leaf or a fresh buffer on
/// the other paths, is rejected in every owning place with the code that `leaf` gets there
/// when it is written alone.
fn judged_as_written_alone(parameters: &str, before: &str, leaf: &str) -> usize {
    let mut judged = 0;
    for (place, (result, alone)) in places(leaf).into_iter().enumerate() {
        let (expected, _) = rejection(parameters, result, &format!("{before}{alone}"));
        for other in [leaf, "Buffer[2]"] {
            for conditional in conditionals(leaf, other) {
                let (result, body) = places(&conditional).swap_remove(place);
                let (code, message) = rejection(parameters, result, &format!("{before}{body}"));
                assert!(matches!(code.as_str(), "E1082" | "E1018" | "E1019" | "E1010"), "{body}");
                // An assignment names the view that it would store with `E1010` when the view is
                // written alone and with `E1019` when an arm yields it; both say that the owner
                // cannot hold a view.
                let same = code == expected || (expected == "E1010" && code == "E1019");
                assert!(same, "{body}: {code} {message}, alone {expected}");
                judged += 1;
            }
        }
    }
    judged
}

/// The program of GitHub issue #228 and its `if` form.
/// BUG-0287, REQ-VIEW-0056
#[test]
fn a_returned_conditional_does_not_hand_a_loan_to_the_caller() {
    for body in ["return case flag { true => q, false => q, };", "return if flag { q } else { q };"]
    {
        let (code, message) = rejection("ins q: Buffer", "Buffer", body);
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("E1082", "exclusive loan `q` cannot escape its call scope")
        );
    }
}

/// BUG-0287, REQ-VIEW-0056
#[test]
fn a_loan_that_an_arm_yields_is_judged_as_the_loan_written_alone() {
    assert_eq!(judged_as_written_alone("ins q: Buffer", "", "q"), 120);
    let (code, _) = rejection("ins q: Buffer", "Buffer", "return q;");
    assert_eq!(code, "E1082");
}

/// A whole struct that is lent is a loan as a buffer is.
/// BUG-0287, REQ-VIEW-0056
#[test]
fn a_lent_struct_that_an_arm_yields_does_not_become_an_owner() {
    let (code, message) = rejection(
        "ins s: Holder",
        "Holder",
        "erg got = case flag { true => s, false => Holder { buf: Buffer[1], }, }; return got;",
    );
    assert_eq!(
        (code.as_str(), message.as_str()),
        ("E1082", "exclusive loan `s` cannot escape its call scope")
    );
}

/// A part of a lent or an observed participant leaves
/// through no arm, at any depth.
/// BUG-0287, REQ-OWN-0017, REQ-VIEW-0056
#[test]
fn a_part_of_a_participant_that_stays_with_the_caller_leaves_through_no_arm() {
    assert_eq!(judged_as_written_alone("ins s: Holder", "", "s.buf"), 120);
    assert_eq!(judged_as_written_alone("abs s: Holder", "", "s.buf"), 120);
    let nested = "erg got = if flag { case flag { true => s.buf, false => Buffer[2], } } \
                  else { Buffer[2] }; return got;";
    assert_eq!(rejection("ins s: Holder", "Buffer", nested).0, "E1082");
    assert_eq!(rejection("abs s: Holder", "Buffer", nested).0, "E1010");
}

/// An observed participant, a view that a binding holds and the `abs`
/// result of a call are views in every arm.
/// BUG-0287, REQ-VIEW-0094
#[test]
fn a_view_that_an_arm_yields_is_judged_as_the_view_written_alone() {
    assert_eq!(judged_as_written_alone("abs a: Buffer", "", "a"), 120);
    assert_eq!(judged_as_written_alone("dat own: Buffer", "abs v = ref own; ", "v"), 120);
    assert_eq!(judged_as_written_alone("ins q: Buffer", "", "same(b: abs q)"), 120);
}

/// An owner named in an arm of a conditional that is itself the value
/// of an arm leaves through it, so the verb does not release it as well.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_owner_leaves_through_an_arm_at_any_depth() {
    for other in ["own", "Buffer[2]"] {
        for conditional in conditionals("own", other) {
            for (result, body) in places(&conditional) {
                let model = analyze_verb("dat own: Buffer", result, &body)
                    .unwrap_or_else(|error| panic!("{body}: {error:?}"));
                // A returned conditional leaves the verb in each arm, so no state follows it.
                if body.starts_with("return if") || body.starts_with("return case") {
                    continue;
                }
                let own = model.bindings.iter().find(|binding| binding.name == "own").unwrap();
                assert_eq!(own.ownership, OwnershipState::Moved, "{body}");
            }
        }
    }
}

/// After such a conditional the owner is gone on every path.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_owner_that_left_through_a_nested_arm_is_not_used_again() {
    let (code, _) = rejection(
        "dat own: Buffer",
        "Buffer",
        "erg got = if flag { case flag { true => own, false => own, } } else { own }; \
         eat(b: dat own); return got;",
    );
    assert_eq!(code, "E1005");
}

/// What stays accepted beside the rule: a lent scalar
/// is a value, a conditional over loans can be observed, a statement `case` discards its arms,
/// and an arm that copies nothing out of the loan makes its own owner.
/// BUG-0287, REQ-VIEW-0056, REQ-COPY-0031
#[test]
fn the_neighbours_of_an_escaping_arm_are_accepted() {
    for (parameters, result, body) in [
        ("ins n: Int", "Int", "return if flag { n } else { 0 };"),
        ("ins n: Int", "Int", "erg got = case flag { true => n, false => 3, }; return got;"),
        (
            "ins q: Buffer, ins r: Buffer",
            "Int",
            "abs v = ref (if flag { q } else { r }); return size(b: abs v);",
        ),
        ("ins q: Buffer", "Int", "case flag { true => q, false => Buffer[1], }; return 1;"),
        ("ins q: Buffer", "Int", "if flag { q; } else { Buffer[1]; } return 1;"),
        (
            "ins q: Buffer",
            "Buffer",
            "erg mine = Buffer[7]; return case flag { true => mine, false => Buffer[1], };",
        ),
        ("ins s: Holder", "Int", "return if flag { size(b: abs s.buf) } else { 0 };"),
    ] {
        analyze_verb(parameters, result, body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}
