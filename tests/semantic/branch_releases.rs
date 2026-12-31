//! A participant that is handed over on one path only (ADR-0153): the explicit form, in which
//! every arm that stays hands the owner over or releases it with `drop`; the short form, which
//! means the explicit form; what a later use is told; and what the arms still have to agree on.

use actus::formatter::format_program;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{Analysis, CleanupAction, OwnershipState, SemanticError, analyze_program};

const PRELUDE: &str = "struct Pack { erg b: Buffer, erg c: Buffer, n: Int, } \
enum Mode { Fast, Slow, Idle, } enum Msg { Data(Buffer), Empty, } \
verb eat(dat b: Buffer) {} verb eat_pack(dat p: Pack) {} \
verb peek(abs b: Buffer) -> Int { return 1; } verb fill(ins b: Buffer) {} ";

/// The analysis of `body` in a verb that owns the buffers `data` and `spare` and the struct `p`,
/// was handed `given` and `held`, observes `seen` and was lent `lent`.
fn analysis(body: &str) -> Result<Analysis, SemanticError> {
    let source = format!(
        "{PRELUDE}verb run(erg k: Int, erg mode: Mode, abs seen: Buffer, ins lent: Buffer, \
         dat given: Buffer, erg held: Buffer) -> Int {{ erg data = Buffer[4]; erg spare = Buffer[2]; \
         erg p = Pack {{ b: Buffer[1], c: Buffer[1], n: 1, }}; {body} return 0; }} verb main() {{}}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze_program(&parse(tokens).unwrap_or_else(|error| panic!("{body}: {error:?}")))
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

/// The releases that the analysis wrote for `body`: the owner and the arm, in source order.
fn written(analysis: &Analysis) -> Vec<(String, usize)> {
    let mut releases = analysis.model().implied_releases.clone();
    releases.sort_by_key(|release| (release.conditional.start, release.arm));
    releases.into_iter().map(|release| (release.name, release.arm)).collect()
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

/// REQ-OWN-0109, REQ-OWN-0110
#[test]
fn the_explicit_form_is_accepted_and_nothing_is_written_for_it() {
    for body in [
        "if k == 1 { eat(b: dat data); } else { drop(data); }",
        "if k == 1 { drop(data); } else { eat(b: dat data); }",
        "if k == 1 { eat(b: dat data); } else if k == 2 { drop(data); } else { eat(b: dat data); }",
        "case abs mode { Mode.Fast => { eat(b: dat data); }, Mode.Slow => { drop(data); }, \
         Mode.Idle => { drop(data); }, };",
        "if k == 1 { if k == 2 { eat(b: dat data); } else { drop(data); } } else { drop(data); }",
        "if k == 1 { eat(b: dat data); } else if k == 2 { return 3; } else { drop(data); }",
        "erg n = if k == 1 { eat(b: dat data); 1 } else { drop(data); 2 };",
        "erg n = case abs mode { Mode.Fast => { drop(data); 1; }, \
         Mode.Slow => { eat(b: dat data); 2; }, Mode.Idle => { drop(data); 3; }, };",
    ] {
        let analysis = accepted(body);
        assert_eq!(written(&analysis), [], "{body}");
        assert_eq!(ownership_of(&analysis, "data"), OwnershipState::Moved, "{body}");
    }
}

/// A short form, its explicit form, and the releases that the short form writes.
type Forms = (&'static str, &'static str, &'static [(&'static str, usize)]);

/// The short form and the explicit form of each pair are one program after the analysis, with
/// one result: the statements stand where REQ-OWN-0111 puts them.
const FORMS: &[Forms] = &[
    (
        "if k == 1 { eat(b: dat data); }",
        "if k == 1 { eat(b: dat data); } else { drop(data); }",
        &[("data", 1)],
    ),
    (
        "if k == 1 { println(int: 8); } else { eat(b: dat data); }",
        "if k == 1 { println(int: 8); drop(data); } else { eat(b: dat data); }",
        &[("data", 0)],
    ),
    ("if k == 1 { drop(data); }", "if k == 1 { drop(data); } else { drop(data); }", &[("data", 1)]),
    (
        "if k == 1 { println(int: 1); } else if k == 2 { eat(b: dat data); }",
        "if k == 1 { println(int: 1); drop(data); } else if k == 2 { eat(b: dat data); } \
         else { drop(data); }",
        &[("data", 0), ("data", 1)],
    ),
    // One release of an `else if` is written in each of its arms that stay.
    (
        "if k == 1 { eat(b: dat data); } else if k == 2 { println(int: 4); } else { println(int: 5); }",
        "if k == 1 { eat(b: dat data); } else if k == 2 { println(int: 4); drop(data); } \
         else { println(int: 5); drop(data); }",
        &[("data", 1), ("data", 1)],
    ),
    (
        "if k == 1 { eat(b: dat data); } else if k == 2 { return 3; }",
        "if k == 1 { eat(b: dat data); } else if k == 2 { return 3; } else { drop(data); }",
        &[("data", 1)],
    ),
    (
        "case abs mode { Mode.Fast => { eat(b: dat data); }, Mode.Slow => { println(int: 2); }, \
         Mode.Idle => {}, };",
        "case abs mode { Mode.Fast => { eat(b: dat data); }, \
         Mode.Slow => { println(int: 2); drop(data); }, Mode.Idle => { drop(data); }, };",
        &[("data", 1), ("data", 2)],
    ),
    (
        "erg n = case abs mode { Mode.Fast => { eat(b: dat data); 1; }, Mode.Slow => 2, \
         Mode.Idle => { println(int: 3); 3; }, };",
        "erg n = case abs mode { Mode.Fast => { eat(b: dat data); 1; }, \
         Mode.Slow => { drop(data); 2; }, Mode.Idle => { println(int: 3); drop(data); 3; }, };",
        &[("data", 1), ("data", 2)],
    ),
    // An `if` statement that ends an arm of a `case` whose value is used is the value of the
    // arm: the release stands before the value of each of its arms.
    (
        "erg n = case abs mode { Mode.Fast => { if k == 1 { 1; } else if k == 2 { 5; } else { 2; } }, \
         Mode.Slow => { eat(b: dat data); 3; }, Mode.Idle => 4, };",
        "erg n = case abs mode { Mode.Fast => { if k == 1 { drop(data); 1; } \
         else if k == 2 { drop(data); 5; } else { drop(data); 2; } }, \
         Mode.Slow => { eat(b: dat data); 3; }, Mode.Idle => { drop(data); 4; }, };",
        &[("data", 0), ("data", 0), ("data", 0), ("data", 2)],
    ),
    // The last statement of an arm of a statement is no value, whatever its type.
    (
        "case abs mode { Mode.Fast => { peek(b: abs data); }, Mode.Slow => { eat(b: dat data); }, \
         Mode.Idle => {}, };",
        "case abs mode { Mode.Fast => { peek(b: abs data); drop(data); }, \
         Mode.Slow => { eat(b: dat data); }, Mode.Idle => { drop(data); }, };",
        &[("data", 0), ("data", 2)],
    ),
    (
        "if k == 1 { peek(b: abs data); } else { eat(b: dat data); }",
        "if k == 1 { peek(b: abs data); drop(data); } else { eat(b: dat data); }",
        &[("data", 0)],
    ),
    (
        "erg n = if k == 1 { eat(b: dat data); 1 } else { 2 };",
        "erg n = if k == 1 { eat(b: dat data); 1 } else { drop(data); 2 };",
        &[("data", 1)],
    ),
    (
        "if k == 1 { if k == 2 { eat(b: dat data); } }",
        "if k == 1 { if k == 2 { eat(b: dat data); } else { drop(data); } } else { drop(data); }",
        &[("data", 1), ("data", 1)],
    ),
    (
        "if k == 1 { eat(b: dat data); eat(b: dat spare); }",
        "if k == 1 { eat(b: dat data); eat(b: dat spare); } else { drop(spare); drop(data); }",
        &[("data", 1), ("spare", 1)],
    ),
    (
        "if k == 1 { eat(b: dat data); } else { erg local = Buffer[2]; println(int: 8); }",
        "if k == 1 { eat(b: dat data); } else { erg local = Buffer[2]; println(int: 8); drop(data); }",
        &[("data", 1)],
    ),
    (
        "if k == 1 { eat_pack(p: dat p); } else { erg part = p.b; }",
        "if k == 1 { eat_pack(p: dat p); } else { erg part = p.b; drop(p); }",
        &[("p", 1)],
    ),
    (
        "for erg i in 0..3 { erg local = Buffer[2]; if i == 1 { eat(b: dat local); } }",
        "for erg i in 0..3 { erg local = Buffer[2]; if i == 1 { eat(b: dat local); } \
         else { drop(local); } }",
        &[("local", 1)],
    ),
];

/// REQ-OWN-0111, REQ-OWN-0112
#[test]
fn the_short_form_is_judged_as_the_explicit_form() {
    for (short, explicit, releases) in FORMS {
        let (short_analysis, explicit_analysis) = (accepted(short), accepted(explicit));
        let expected =
            releases.iter().map(|(name, arm)| ((*name).to_owned(), *arm)).collect::<Vec<_>>();
        let mut found = written(&short_analysis);
        found.sort();
        assert_eq!(found, expected, "{short}");
        assert_eq!(written(&explicit_analysis), [], "{explicit}");
        assert_eq!(
            format_program(short_analysis.program()),
            format_program(explicit_analysis.program()),
            "{short}"
        );
        assert_eq!(outcome_of(&short_analysis), outcome_of(&explicit_analysis), "{short}");
    }
}

/// Every statement that was written is a `drop` of the model, like one of the
/// source, and nothing is left to release for the owner at the end of the verb.
/// REQ-OWN-0112
#[test]
fn a_written_release_is_a_drop_of_the_model() {
    let analysis = accepted("if k == 1 { eat(b: dat data); } else { println(int: 8); }");
    let model = analysis.model();
    let data = model.bindings.iter().position(|binding| binding.name == "data").unwrap();
    let drops = model.explicit_drops.iter().filter(|drop| drop.binding_index == data).count();
    assert_eq!(drops, 1);
    let released_by_a_scope = model.cleanup_plans.iter().flat_map(|plan| &plan.actions).any(
        |action| matches!(action, CleanupAction::DropBinding { binding_index } if *binding_index == data),
    );
    assert!(!released_by_a_scope, "{:?}", model.cleanup_plans);
}

/// REQ-OWN-0116
#[test]
fn a_later_use_is_told_that_no_path_holds_the_owner() {
    let said = |construct: &str| {
        format!(
            "use of `data` after {construct} that handed it over on one path and released it on \
             another: no path holds `data` here"
        )
    };
    let conditionals = [
        ("if k == 1 { eat(b: dat data); }", "an `if`"),
        ("if k == 1 { eat(b: dat data); } else { drop(data); }", "an `if`"),
        (
            "case abs mode { Mode.Fast => { eat(b: dat data); }, Mode.Slow => {}, Mode.Idle => {}, };",
            "a `case`",
        ),
        (
            "case abs mode { Mode.Fast => { eat(b: dat data); }, Mode.Slow => { drop(data); }, \
             Mode.Idle => { drop(data); }, };",
            "a `case`",
        ),
        // The owner that a conditional inside an arm ended apart is still ended apart outside.
        (
            "if k == 1 { if k == 2 { eat(b: dat data); } else { drop(data); } } \
             else { eat(b: dat data); }",
            "an `if`",
        ),
    ];
    let uses = [
        "eat(b: dat data);",
        "drop(data);",
        "erg n = peek(b: abs data);",
        "fill(b: ins data);",
        "abs view = ref data;",
        "erg other = data;",
    ];
    for (conditional, construct) in conditionals {
        for later in uses {
            let body = format!("{conditional} {later}");
            assert_eq!(rejection(&body), ("E1173".to_owned(), said(construct)), "{body}");
        }
        // An assignment gives the owner a value again.
        let revived = format!("{conditional} data = Buffer[2]; eat(b: dat data);");
        assert_eq!(ownership_of(&accepted(&revived), "data"), OwnershipState::Moved, "{revived}");
    }
}

/// An owner that every arm ended the same way is moved, or dropped, as before.
/// REQ-OWN-0116
#[test]
fn an_owner_that_every_arm_ended_the_same_way_keeps_its_own_message() {
    for (body, code) in [
        ("if k == 1 { eat(b: dat data); } else { eat(b: dat data); } eat(b: dat data);", "E1005"),
        ("if k == 1 { drop(data); } else { drop(data); } eat(b: dat data);", "E1006"),
        // The short form of an arm that drops releases on the other arm too.
        ("if k == 1 { drop(data); } eat(b: dat data);", "E1006"),
        ("if k == 1 { drop(data); } drop(data);", "E1007"),
    ] {
        assert_eq!(rejection(body).0, code, "{body}");
    }
}

/// REQ-OWN-0113
#[test]
fn a_release_that_drop_rejects_there_rejects_the_conditional() {
    let said = |name: &str, place: &str, reason: &str| {
        format!(
            "the branches of this `if` leave `{name}` in different states: handed over or released \
             on one path, still held on another, where `drop({name});` {place} is \
             rejected: {reason}; write `drop({name});` on that path where it is allowed"
        )
    };
    let arena = "erg a = Arena[64](); ";
    let placed =
        "erg x = place(arena: ins a, value: dat Pack { b: Buffer[1], c: Buffer[1], n: 1, });";
    let (at_end, before_value) = ("at the end of the path", "before the value of the path");
    for (body, name, place, reason) in [
        // A view that the arm declared is live where the arm ends.
        (
            "if k == 1 { eat(b: dat data); } else { abs view = ref data; println(int: peek(b: abs view)); }"
                .to_owned(),
            "data",
            at_end,
            "cannot drop frozen binding `data`",
        ),
        // The value of the arm is evaluated after the release.
        (
            "erg n = if k == 1 { eat(b: dat data); 1 } else { peek(b: abs data) };".to_owned(),
            "data",
            before_value,
            "use of dropped binding `data`",
        ),
        // An owner that the arm placed in the arena is live where the arm ends.
        (
            format!("{arena}if k == 1 {{ drop(a); }} else {{ {placed} }}"),
            "a",
            at_end,
            "cannot move or drop arena `a` while reference `x` is live",
        ),
    ] {
        assert_eq!(rejection(&body), ("E1061".to_owned(), said(name, place, reason)), "{body}");
    }
    // The release written where it is allowed is accepted, in both forms.
    for body in [
        "if k == 1 { eat(b: dat data); } else { { abs view = ref data; println(int: peek(b: abs view)); } }"
            .to_owned(),
        "erg n = if k == 1 { eat(b: dat data); 1 } else { erg count = peek(b: abs data); drop(data); count };"
            .to_owned(),
        format!("{arena}if k == 1 {{ drop(a); }} else {{ {placed} drop(x); }}"),
        format!("{arena}{placed} if k == 1 {{ drop(x); drop(a); }}"),
    ] {
        accepted(&body);
    }
}

/// The explicit form of a rejected short form is rejected by the rule of `drop`
/// itself, so the short form accepts nothing that the explicit form rejects.
/// REQ-OWN-0113
#[test]
fn the_explicit_form_of_a_rejected_short_form_is_rejected_by_the_drop() {
    let arena = "erg a = Arena[64](); ";
    let placed =
        "erg x = place(arena: ins a, value: dat Pack { b: Buffer[1], c: Buffer[1], n: 1, });";
    for (body, code) in [
        (
            "if k == 1 { eat(b: dat data); } else { abs view = ref data; \
             println(int: peek(b: abs view)); drop(data); }"
                .to_owned(),
            "E1009",
        ),
        (
            "erg n = if k == 1 { eat(b: dat data); 1 } else { drop(data); peek(b: abs data) };"
                .to_owned(),
            "E1006",
        ),
        (format!("{arena}if k == 1 {{ drop(a); }} else {{ {placed} drop(a); }}"), "E1079"),
    ] {
        assert_eq!(rejection(&body).0, code, "{body}");
    }
}

/// REQ-OWN-0114
#[test]
fn the_rule_reaches_every_owner_that_the_verb_holds_and_names() {
    for (body, releases) in [
        ("if k == 1 { eat(b: dat given); }", vec![("given", 1)]),
        ("if k == 1 { eat(b: dat held); }", vec![("held", 1)]),
        ("if k == 1 { eat(b: dat data); }", vec![("data", 1)]),
        (
            "erg m = Msg.Data(Buffer[2]); case dat m { Msg.Data(buffer) => { \
             if k == 1 { eat(b: dat buffer); } }, Msg.Empty => {}, };",
            vec![("buffer", 1)],
        ),
    ] {
        let expected =
            releases.into_iter().map(|(name, arm)| (name.to_owned(), arm)).collect::<Vec<_>>();
        assert_eq!(written(&accepted(body)), expected, "{body}");
    }
    // What the verb only observes, or was lent, is never handed over.
    assert_eq!(rejection("if k == 1 { eat(b: dat seen); }").0, "E1010");
    assert_eq!(rejection("if k == 1 { eat(b: dat lent); }").0, "E1082");
    // A scalar is a value: nothing is written for it.
    let (code, message) = rejection("erg n = 3; if k == 1 { drop(n); }");
    assert_eq!(code, "E1061");
    assert!(message.ends_with("dropped on one path, still owned on another"), "{message}");
}

/// REQ-OWN-0115
#[test]
fn the_arms_still_agree_on_the_parts_of_an_owner() {
    for (body, states) in [
        ("if k == 1 { erg part = p.b; }", "partly moved on one path, still owned on another"),
        (
            "if k == 1 { erg part = p.b; } else { erg part = p.c; }",
            "partly moved on one path, partly moved on another",
        ),
    ] {
        let (code, message) = rejection(body);
        assert_eq!(code, "E1061", "{body}");
        assert!(message.ends_with(states), "{body}: {message}");
    }
    // An arm that ends the whole owner makes the arm that holds a part release the rest.
    let analysis = accepted("if k == 1 { erg part = p.b; } else { eat_pack(p: dat p); }");
    assert_eq!(written(&analysis), [("p".to_owned(), 0)]);
    let model = analysis.model();
    let p = model.bindings.iter().rposition(|binding| binding.name == "p").unwrap();
    let rest = model.explicit_drops.iter().find(|drop| drop.binding_index == p).unwrap();
    assert_eq!(rest.moved_fields, ["b"]);
}

/// A conditional in a loop is joined by the rule; what it leaves is
/// judged by the loop, and the paths that leave a loop still have to agree.
/// REQ-OWN-0115, REQ-OWN-0050
#[test]
fn a_loop_still_judges_what_a_conditional_in_its_body_leaves() {
    for (body, code) in [
        ("for erg i in 0..3 { if i == 1 { eat(b: dat data); } }", "E1005"),
        ("for erg i in 0..3 { if i == 1 { eat(b: dat data); break; } }", "E1061"),
        ("loop { if k == 1 { eat(b: dat data); break; } else { drop(data); break; } }", "E1061"),
        ("loop { if k == 1 { eat(b: dat data); } break; } eat(b: dat data);", "E1173"),
    ] {
        assert_eq!(rejection(body).0, code, "{body}");
    }
    accepted("for erg i in 0..3 { if i == 1 { eat(b: dat data); } data = Buffer[1]; }");
}

/// An arm that leaves takes no part in the join, so nothing is
/// written into it and it keeps the exit list of its own.
/// REQ-OWN-0115, REQ-OWN-0097
#[test]
fn nothing_is_written_into_an_arm_that_leaves() {
    for body in [
        "if k == 1 { eat(b: dat data); return 1; }",
        "if k == 1 { return 1; } else { eat(b: dat data); return 2; }",
        "case abs mode { Mode.Fast => { eat(b: dat data); return 1; }, Mode.Slow => { return 2; }, \
         Mode.Idle => {}, };",
        "loop { if k == 1 { eat(b: dat data); break; } else { eat(b: dat data); break; } }",
    ] {
        assert_eq!(written(&accepted(body)), [], "{body}");
    }
}

/// The operand of a `?` that is the value of an arm is evaluated after the release that stands
/// before the value, so it cannot read the owner: the short form is rejected like the explicit
/// one, and like the same arm without a `?`.
/// REQ-OWN-0113
#[test]
fn a_try_in_the_value_of_an_arm_cannot_read_the_owner_that_is_released() {
    let verbs = "verb tried(erg n: Int) -> Result[Int, Int] { return Ok(n); } \
                 verb outer(erg k: Int, dat data: Buffer) -> Result[Int, Int] { ";
    let value = "peek(b: abs data)";
    for (body, code) in [
        (
            format!(
                "erg n = case k {{ 1 => {{ eat(b: dat data); 1; }}, _ => tried(n: {value})?, }};"
            ),
            "E1061",
        ),
        (
            format!("erg n = if k == 1 {{ eat(b: dat data); 1 }} else {{ tried(n: {value})? }};"),
            "E1061",
        ),
        (format!("erg n = if k == 1 {{ eat(b: dat data); 1 }} else {{ {value} }};"), "E1061"),
        (
            format!(
                "erg n = if k == 1 {{ eat(b: dat data); 1 }} else {{ drop(data); tried(n: {value})? }};"
            ),
            "E1006",
        ),
    ] {
        let source = format!("{PRELUDE}{verbs}{body} return Ok(n); }} verb main() {{}}");
        let (tokens, _) = scan(&source);
        let error = analyze_program(&parse(tokens).unwrap()).expect_err(&body);
        assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), code, "{body}");
    }
}
