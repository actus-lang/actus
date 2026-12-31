//! A conditional that stands as an operand (BUG-0287, ADR-0153): the condition of an `if` or
//! of an `else if`, the subject of a `case`, an index, an operand of an operator, and a field
//! or a payload of a value that an expression statement builds. Its value is used there, so its
//! arms are values: an owner that an arm yields is handed over at that place, and the short
//! form of such a conditional writes its release before the value of the arm. A conditional
//! that is a statement has no value, so its release is the last thing the arm does.

use actus::formatter::format_program;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    Analysis, CleanupAction, OwnershipState, ReleasePlace, SemanticError, analyze_program,
};

const PRELUDE: &str = "struct Holder { erg buf: Buffer, id: Int, } \
struct Box2 { erg h: Holder, n: Int, } struct Seen { abs g: Holder, n: Int, } \
enum Wrap { Full(Holder), Empty, } \
verb mk(erg n: Int) -> Holder { return Holder { buf: Buffer[8], id: n, }; } \
verb eath(dat h: Holder) {} verb same(dat h: Holder) -> Holder { return h; } \
verb hid(abs h: Holder) -> Int { return h.id; } ";

/// Declarations for the rules of a value that is no owner: a `Result`, a result that must be
/// used, and payloads that take them.
const VALUES: &str = "enum Fail { Bad, } enum Carry { Num(Int), Res(Result[Int, Fail]), } \
verb count(erg k: Int) -> Result[Int, Fail] { return Result[Int, Fail].Ok(k); } \
meta must_use(\"use it\") verb must(erg k: Int) -> Int { return k; } ";

/// The analysis of `body` in a verb that was handed the holders `p` and `q` and the number `k`,
/// after the declarations `declarations`.
fn analysis_after(declarations: &str, body: &str) -> Result<Analysis, SemanticError> {
    let source = format!(
        "{PRELUDE}{declarations}verb run(dat p: Holder, dat q: Holder, erg k: Int) -> Int {{ \
         {body} return 0; }} verb main() {{}}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze_program(&parse(tokens).unwrap_or_else(|error| panic!("{body}: {error:?}")))
}

fn analysis(body: &str) -> Result<Analysis, SemanticError> {
    analysis_after("", body)
}

/// The code of the error of `body` after the declarations `VALUES`, or `ok`.
fn value_code(body: &str) -> String {
    match analysis_after(VALUES, body) {
        Ok(_) => "ok".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

fn accepted(body: &str) -> Analysis {
    analysis(body).unwrap_or_else(|error| panic!("{body}: {error:?}"))
}

/// The code and the message of the error of `body`.
fn rejection(body: &str) -> (String, String) {
    let error = analysis(body).err().unwrap_or_else(|| panic!("accepted: {body}"));
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// The releases that the analysis wrote for `body`: the owner, the arm and the place.
fn written(analysis: &Analysis) -> Vec<(String, usize, ReleasePlace)> {
    let releases = &analysis.model().implied_releases;
    releases.iter().map(|release| (release.name.clone(), release.arm, release.place)).collect()
}

fn ownership_of(analysis: &Analysis, name: &str) -> OwnershipState {
    let bindings = &analysis.model().bindings;
    bindings.iter().find(|binding| binding.name == name).expect(name).ownership.clone()
}

/// What an analysis says without the places of the source: the state of every binding, the
/// owners that `drop` statements release, and the releases of every scope.
type Outcome = (Vec<(String, OwnershipState)>, Vec<(usize, Vec<String>)>, Vec<Vec<CleanupAction>>);

fn outcome_of(analysis: &Analysis) -> Outcome {
    let model = analysis.model();
    (
        model.bindings.iter().map(|b| (b.name.clone(), b.ownership.clone())).collect(),
        model.explicit_drops.iter().map(|d| (d.binding_index, d.moved_fields.clone())).collect(),
        model.cleanup_plans.iter().map(|plan| plan.actions.clone()).collect(),
    )
}

const ELSE_IF: &str = "condition of an else if";

/// The statements in which `value`, a `Holder`, stands as an operand: none of them binds it.
/// In the `else if`, the path that skips the operand releases `p` itself.
fn operand_places(value: &str) -> Vec<(&'static str, String)> {
    let boxed = format!("(Box2 {{ h: {value}, n: 1, }})");
    vec![
        ("condition of an if", format!("if {boxed}.n == 1 {{ println(int: 55); }}")),
        (
            ELSE_IF,
            format!("if k == 7 {{ drop(p); }} else if {boxed}.n == 1 {{ println(int: 55); }}"),
        ),
        (
            "subject of a case statement",
            format!("case {boxed}.n {{ 1 => {{ println(int: 55); }}, _ => {{}}, }};"),
        ),
        (
            "index",
            format!(
                "erg cells: Array[Int, 4] = Array[Int, 4](); \
                 if cells[{boxed}.n] == 0 {{ println(int: 55); }}"
            ),
        ),
        ("operand of an operator", format!("if 0 - {boxed}.n < 0 {{ println(int: 55); }}")),
        ("operand of a negation", format!("if !({boxed}.n == 1) {{ println(int: 55); }}")),
        ("operand of a cast", format!("if ({boxed}.n as i64) == 1i64 {{ println(int: 55); }}")),
        ("left operand of &&", format!("if {boxed}.n == 1 && k > 0 {{ println(int: 55); }}")),
        (
            "condition in a loop",
            format!("loop {{ if {boxed}.n == 1 {{ println(int: 55); }} break; }}"),
        ),
        ("field read that is a statement", format!("{boxed}.n;")),
        ("field of a struct that is a statement", format!("Box2 {{ h: {value}, n: 1, }};")),
        ("payload of a constructor that is a statement", format!("Wrap.Full({value});")),
    ]
}

/// The conditionals that yield the owner `p` on one path and a fresh holder on the other, and
/// whether the arm that makes the fresh holder is a block of an `if` (the place of its release).
const ONE_ARM: &[(&str, ReleasePlace)] = &[
    ("case k { 1 => p, _ => mk(n: 5), }", ReleasePlace::BeforeArmValue),
    ("case k { 1 => { println(int: 7); p; }, _ => { mk(n: 5); }, }", ReleasePlace::BeforeValue),
    ("if k == 1 { p } else { mk(n: 5) }", ReleasePlace::BeforeValue),
    (
        "if k == 1 { println(int: 7); p } else { println(int: 8); mk(n: 5) }",
        ReleasePlace::BeforeValue,
    ),
];

/// The conditionals that yield the owner `p` on every path.
const EVERY_ARM: &[&str] = &[
    "case k { 1 => p, _ => p, }",
    "case k { 1 => { println(int: 7); p; }, _ => { p; }, }",
    "if k == 1 { p } else { p }",
];

/// An owner that one arm of an operand yields is handed over there and released before the
/// value of the other arm; the verb does not hold it afterwards.
/// BUG-0287, REQ-OWN-0017, REQ-TYPE-0019, REQ-OWN-0111, REQ-OWN-0116
#[test]
fn an_owner_that_one_arm_of_an_operand_yields_is_handed_over_there() {
    for (conditional, place) in ONE_ARM {
        for (name, statement) in operand_places(conditional) {
            let analysis = accepted(&statement);
            assert_eq!(written(&analysis), [("p".to_owned(), 1, *place)], "{name}: {statement}");
            assert_eq!(ownership_of(&analysis, "p"), OwnershipState::Moved, "{name}: {statement}");
            let later = format!("{statement} eath(h: dat p);");
            assert_eq!(rejection(&later).0, "E1173", "{name}: {later}");
        }
    }
}

/// An owner that every arm of an operand yields is handed over on every path: nothing is
/// written, and a later use is a use of a moved owner.
/// BUG-0287, REQ-OWN-0017, REQ-TYPE-0019
#[test]
fn an_owner_that_every_arm_of_an_operand_yields_is_moved() {
    for conditional in EVERY_ARM {
        for (name, statement) in operand_places(conditional) {
            let analysis = accepted(&statement);
            assert_eq!(written(&analysis), [], "{name}: {statement}");
            assert_eq!(ownership_of(&analysis, "p"), OwnershipState::Moved, "{name}: {statement}");
            // In the `else if`, another path released the owner.
            let code = if name == ELSE_IF { "E1173" } else { "E1005" };
            let later = format!("{statement} eath(h: dat p);");
            assert_eq!(rejection(&later).0, code, "{name}: {later}");
        }
    }
}

/// The operand is judged as the same conditional that a binding takes first.
/// BUG-0287, REQ-OWN-0017
#[test]
fn an_operand_is_judged_as_the_conditional_that_is_bound_first() {
    for conditional in
        ONE_ARM.iter().map(|(conditional, _)| *conditional).chain(EVERY_ARM.iter().copied())
    {
        let operand = accepted(&format!("if (Box2 {{ h: {conditional}, n: 1, }}).n == 1 {{ }}"));
        let bound = accepted(&format!(
            "erg made = Box2 {{ h: {conditional}, n: 1, }}; if made.n == 1 {{ }}"
        ));
        assert_eq!(written(&operand), written(&bound), "{conditional}");
        assert_eq!(ownership_of(&operand, "p"), ownership_of(&bound, "p"), "{conditional}");
    }
}

/// A short form that stands as an operand, its explicit form, and the places of the releases
/// that the short form writes.
type Forms = (&'static str, &'static str, &'static [(&'static str, usize, ReleasePlace)]);

const OPERAND_FORMS: &[Forms] = &[
    (
        "if (case k { 1 => { eath(h: dat p); 1; }, _ => { 2; }, }) == 1 { println(int: 55); }",
        "if (case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); 2; }, }) == 1 { println(int: 55); }",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
    (
        "if k == 7 { drop(p); } else if (case k { 1 => { eath(h: dat p); 1; }, _ => 2, }) == 1 { }",
        "if k == 7 { drop(p); } else if (case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); 2; }, }) == 1 { }",
        &[("p", 1, ReleasePlace::BeforeArmValue)],
    ),
    (
        "case (case k { 1 => { eath(h: dat p); 1; }, _ => { 2; }, }) { 1 => { println(int: 55); }, _ => {}, };",
        "case (case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); 2; }, }) { 1 => { println(int: 55); }, _ => {}, };",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
    (
        "erg cells: Array[Int, 4] = Array[Int, 4](); \
         if cells[case k { 1 => { eath(h: dat p); 1; }, _ => { 2; }, }] == 0 { }",
        "erg cells: Array[Int, 4] = Array[Int, 4](); \
         if cells[case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); 2; }, }] == 0 { }",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
    (
        "if 0 - (case k { 1 => { eath(h: dat p); 1; }, _ => { 2; }, }) < 0 { }",
        "if 0 - (case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); 2; }, }) < 0 { }",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
    (
        "loop { if (case k { 1 => { eath(h: dat q); 1; }, _ => { 2; }, }) == 1 { } break; }",
        "loop { if (case k { 1 => { eath(h: dat q); 1; }, _ => { drop(q); 2; }, }) == 1 { } break; }",
        &[("q", 1, ReleasePlace::BeforeValue)],
    ),
    (
        "if (if k == 1 { eath(h: dat p); 1 } else { 2 }) == 1 { println(int: 55); }",
        "if (if k == 1 { eath(h: dat p); 1 } else { drop(p); 2 }) == 1 { println(int: 55); }",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
    // The value of the arm is read from another owner after the release.
    (
        "if (case k { 1 => { erg t = same(h: dat p); t.id; }, _ => { q.id; }, }) == 41 { }",
        "if (case k { 1 => { erg t = same(h: dat p); t.id; }, _ => { drop(p); q.id; }, }) == 41 { }",
        &[("p", 1, ReleasePlace::BeforeValue)],
    ),
];

/// The short form of a conditional that stands as an operand is its explicit form: one program
/// after the analysis, with one result, and the release stands before the value of the arm.
/// BUG-0287, REQ-OWN-0111, REQ-OWN-0112, REQ-OWN-0113
#[test]
fn the_short_form_of_an_operand_is_judged_as_its_explicit_form() {
    for (short, explicit, releases) in OPERAND_FORMS {
        let (short_analysis, explicit_analysis) = (accepted(short), accepted(explicit));
        let expected = releases
            .iter()
            .map(|(name, arm, place)| ((*name).to_owned(), *arm, *place))
            .collect::<Vec<_>>();
        assert_eq!(written(&short_analysis), expected, "{short}");
        assert_eq!(written(&explicit_analysis), [], "{explicit}");
        assert_eq!(
            format_program(short_analysis.program()),
            format_program(explicit_analysis.program()),
            "{short}"
        );
        assert_eq!(outcome_of(&short_analysis), outcome_of(&explicit_analysis), "{short}");
    }
}

/// An arm of an operand whose value reads the owner after the release is rejected in both
/// forms, the short form at the conditional with the reason of the `drop`.
/// BUG-0287, REQ-OWN-0113
#[test]
fn an_operand_whose_value_reads_the_released_owner_is_rejected_in_both_forms() {
    let short = "if (case k { 1 => { eath(h: dat p); 1; }, _ => { p.id; }, }) == 1 { }";
    let explicit = "if (case k { 1 => { eath(h: dat p); 1; }, _ => { drop(p); p.id; }, }) == 1 { }";
    let (code, message) = rejection(short);
    assert_eq!(code, "E1061", "{message}");
    assert!(
        message.ends_with(
            "where `drop(p);` before the value of the path is rejected: use of dropped binding \
             `p`; write `drop(p);` on that path where it is allowed"
        ),
        "{message}"
    );
    assert_eq!(rejection(explicit).0, "E1006");
}

/// A `case` statement whose arms are written as one expression: the arms yield nothing, so the
/// release is the last statement of the arm, after the expression, as in the block spelling.
/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn an_expression_arm_of_a_case_statement_is_released_after_its_expression() {
    let short = "case k { 1 => eath(h: dat p), _ => println(int: hid(h: abs p)), };";
    let blocks = "case k { 1 => { eath(h: dat p); }, _ => { println(int: hid(h: abs p)); }, };";
    let explicit =
        "case k { 1 => eath(h: dat p), _ => { println(int: hid(h: abs p)); drop(p); }, };";
    let analysis = accepted(short);
    assert_eq!(written(&analysis), [("p".to_owned(), 1, ReleasePlace::AfterArmExpression)]);
    assert_eq!(written(&accepted(blocks)), [("p".to_owned(), 1, ReleasePlace::EndOfBlock)]);
    let explicit_analysis = accepted(explicit);
    assert_eq!(written(&explicit_analysis), []);
    assert_eq!(format_program(analysis.program()), format_program(explicit_analysis.program()));
    assert_eq!(outcome_of(&analysis), outcome_of(&explicit_analysis));
    // The one expression of an arm of a `case` whose value is used is the value of the arm.
    let valued = "erg n = case k { 1 => { eath(h: dat p); 1; }, _ => hid(h: abs q), };";
    assert_eq!(written(&accepted(valued)), [("p".to_owned(), 1, ReleasePlace::BeforeArmValue)]);
    let read = "erg n = case k { 1 => { eath(h: dat p); 1; }, _ => hid(h: abs p), };";
    let (code, message) = rejection(read);
    assert_eq!(code, "E1061", "{message}");
    assert!(message.contains("`drop(p);` before the value of the path is rejected"), "{message}");
}

/// A short form whose holding arm yields a value that keeps a view of the owner is rejected at
/// the conditional, with the reason of the `drop` that stands before that value; the explicit
/// form is rejected by the `drop` itself.
/// REQ-OWN-0113
#[test]
fn a_value_that_views_the_released_owner_rejects_the_conditional() {
    let said = |construct: &str| {
        format!(
            "the branches of this `{construct}` leave `p` in different states: handed over or \
             released on one path, still held on another, where `drop(p);` before the value of \
             the path is rejected: use of dropped binding `p`; write `drop(p);` on that path \
             where it is allowed"
        )
    };
    for (body, construct) in [
        (
            "erg s = if k == 1 { eath(h: dat p); Seen { g: q, n: 1, } } else { Seen { g: p, n: 2, } }; \
             println(int: s.n);",
            "if",
        ),
        (
            "erg s = case k { 1 => { eath(h: dat p); Seen { g: q, n: 1, }; }, \
             _ => Seen { g: p, n: 2, }, }; println(int: s.n);",
            "case",
        ),
        (
            "erg s = Seen { g: if k == 1 { eath(h: dat p); q } else { p }, n: 1, }; \
             println(int: s.n);",
            "if",
        ),
    ] {
        assert_eq!(rejection(body), ("E1061".to_owned(), said(construct)), "{body}");
    }
    let explicit = "erg s = if k == 1 { eath(h: dat p); Seen { g: q, n: 1, } } \
                    else { drop(p); Seen { g: p, n: 2, } }; println(int: s.n);";
    assert_eq!(rejection(explicit).0, "E1006");
}

/// A fault that the program has in both of its forms is reported as it is, also when a short
/// form stands before it: a later use, a fault of another kind, and the rule of a loop.
/// REQ-OWN-0113, REQ-OWN-0116, REQ-OWN-0050
#[test]
fn a_fault_behind_a_short_form_is_reported_as_it_is() {
    for (body, code) in [
        ("if k == 1 { eath(h: dat p); } eath(h: dat p);", "E1173"),
        ("if k == 1 { eath(h: dat p); } erg n: Bool = 3;", "E1027"),
        ("if k == 1 { eath(h: dat p); } eath(h: dat missing);", "E1003"),
        ("for erg i in 0..3 { if i == 1 { eath(h: dat p); } }", "E1005"),
    ] {
        assert_eq!(rejection(body).0, code, "{body}");
    }
}

/// The arms of an operand are values for every rule of a value: a result that must be used is
/// used there, and an arm without a value is rejected as in a binding. The arms of a
/// conditional that is a statement are still discards.
/// BUG-0287, REQ-TYPE-0019
#[test]
fn the_arms_of_an_operand_are_values_for_every_rule() {
    for body in [
        "if (case k { 1 => { must(k: 1); }, _ => { must(k: 2); }, }) == 1 { }",
        "Box2 { h: mk(n: 1), n: case k { 1 => { must(k: 1); }, _ => { must(k: 2); }, }, };",
        "Carry.Res(case k { 1 => { count(k: 1); }, _ => { count(k: 2); }, });",
        "Carry.Res(case k { 1 => count(k: 1), _ => count(k: 2), });",
        "if (case k { 1 => { case k { 1 => { must(k: 1); }, _ => { must(k: 2); }, }; }, \
         _ => { 3; }, }) == 1 { }",
    ] {
        assert_eq!(value_code(body), "ok", "{body}");
    }
    for body in [
        "if (if k == 1 { 1 }) == 1 { }",
        "if (case k { 1 => { println(int: 1); }, _ => { 2; }, }) == 2 { }",
        "case (case k { 1 => { println(int: 1); }, _ => { 2; }, }) { 2 => {}, _ => {}, };",
        "Carry.Num(case k { 1 => { println(int: 1); }, _ => { 2; }, });",
    ] {
        assert_eq!(value_code(body), "E1025", "{body}");
    }
    for body in [
        "case k { 1 => { must(k: 1); }, _ => { must(k: 2); }, };",
        "(case k { 1 => { must(k: 1); }, _ => { must(k: 2); }, });",
        "if k == 1 { must(k: 1); } else if k == 2 { must(k: 2); } else { must(k: 3); }",
        "if (case k { 1 => { if k == 1 { must(k: 1); } 4; }, _ => { 3; }, }) == 1 { }",
    ] {
        assert_eq!(value_code(body), "E1120", "{body}");
    }
}

/// The arm of a condition or an operand that stays hands a value over, which is judged as before.
///
/// REQ-TYPE-0077
#[test]
fn a_condition_and_an_operand_with_an_arm_that_stays_have_its_type() {
    for (body, expected) in [
        ("erg r: Int = if (if k == 1 { 1 } else { return 3; }) { 4 } else { 5 };", "E1063"),
        ("erg r = !(if k == 1 { 1 } else { return 3; });", "E1025"),
        ("erg r = ~(if k == 1 { true } else { return 3; });", "E1025"),
        ("erg r = -%(if k == 1 { return 3; } else { true });", "E1025"),
        (
            "erg r: Int = if (if k == 1 { return 1; } else { return 3; }) { 4 } else { true };",
            "E1025",
        ),
    ] {
        assert_eq!(value_code(body), expected, "{body}");
    }
}

/// An operand of two that leaves on every path hands nothing over, and the operator judges the
/// other one beside a value that it takes.
/// GitHub issue #379
/// REQ-TYPE-0077
#[test]
fn an_operator_judges_the_operand_beside_one_that_leaves() {
    for (body, expected) in [
        ("erg r = k + L;", "ok"),
        ("erg r = L + 7u8;", "ok"),
        ("erg r: Bool = (L + k) < 3;", "ok"),
        ("erg r: Int = (L + 1) + k;", "ok"),
        ("erg r = 1.5 < L;", "ok"),
        ("erg r = L << 3;", "ok"),
        ("erg r: Int = L << L;", "ok"),
        ("erg r = true && L;", "ok"),
        ("erg r = L + true;", "E1025"),
        ("erg r = 1.5 + L;", "E1025"),
        ("erg r = k && L;", "E1025"),
        ("erg r = L < true;", "E1025"),
        ("erg r = L << k;", "E1025"),
        ("erg r = L << -1;", "E1093"),
        ("erg r = L + 99999999999;", "E1068"),
        ("erg r: u8 = L + 300;", "E1068"),
        ("erg r: u8 = L + k;", "E1140"),
    ] {
        let body = body.replace('L', "(if k == 1 { return 1; } else { return 3; })");
        assert_eq!(value_code(&body), expected, "{body}");
    }
}
