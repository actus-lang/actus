//! A branch `ref x` observes `x`, which keeps its owner, so it is a view (ADR-0146 [B7],
//! REQ-OWN-0005, bug #217): an `if` or `case` value with such a branch is rejected in every owner
//! position with `E1019`, and an `abs` binding or an `abs` field that holds it freezes `x`.

const PRELUDE: &str = "struct Held { abs b: Buffer, } struct Owned { erg b: Buffer, } \
verb make() -> Buffer { return Buffer[3]; } ";

/// A program whose verb `run` owns `a` and `b`, has a `flag` and a count `n`, and runs `body`.
fn in_run(body: &str) -> String {
    format!(
        "{PRELUDE}verb run(erg flag: Bool) {{ erg a = make(); erg b = make(); erg n = 4; \
         {body} }} verb main() {{ run(flag: true); }}"
    )
}

/// The code and the message of the diagnostic that analysing `source` reports.
fn rejection(source: &str) -> (String, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    let error = actus::semantic::analyze(&program).expect_err("the program should be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

fn assert_rejected(cases: &[(&str, &str, &str)]) {
    for (body, code, message) in cases {
        let (found_code, found_message) = rejection(&in_run(body));
        assert_eq!((found_code.as_str(), found_message.as_str()), (*code, *message), "{body}");
    }
}

/// An owner never receives a `ref` branch: on that path it would own a buffer that `a` keeps,
/// and both would release it.
///
/// REQ-VIEW-0094, REQ-OWN-0005, BUG-0217
#[test]
fn an_owner_of_an_if_or_case_with_a_ref_branch_is_rejected() {
    let message = "invalid owner initializer `ref a`";
    assert_rejected(&[
        ("erg x = if flag { make() } else { ref a }; drop(x);", "E1019", message),
        ("erg x = if flag { ref a } else { ref b }; drop(x);", "E1019", message),
        ("erg x = case flag { true => ref a, false => make(), }; drop(x);", "E1019", message),
        ("erg held = Owned { b: if flag { ref a } else { make() }, };", "E1019", message),
    ]);
}

/// An `abs` binding or an `abs` field of `ref` branches freezes each owner it may observe.
///
/// REQ-VIEW-0094, REQ-VIEW-0002, BUG-0217
#[test]
fn a_holder_of_ref_branches_freezes_every_owner_they_observe() {
    let message = "cannot drop frozen binding `a`";
    assert_rejected(&[
        (
            "abs view = ref if flag { ref a } else { ref b }; drop(a); println(int: view[0]);",
            "E1009",
            message,
        ),
        (
            "erg held = Held { b: if flag { ref b } else { ref a }, }; drop(a); \
             println(int: held.b[0]);",
            "E1009",
            message,
        ),
    ]);
}

/// A `ref` of a scalar is a value (ADR-0126), and a holder of `ref` branches only observes.
///
/// REQ-VIEW-0094, BUG-0217
#[test]
fn ref_branches_held_by_a_view_or_of_a_scalar_are_accepted() {
    for body in [
        "abs view = ref if flag { ref a } else { ref b }; println(int: view[0]);",
        "erg held = Held { b: if flag { ref a } else { ref b }, }; println(int: held.b[0]);",
        "erg count = if flag { ref n } else { 1 }; println(int: count);",
    ] {
        crate::explicit_receiver_parity::assert_outcome(body, &in_run(body), "accepted");
    }
}

/// An arm that is a block lends its owner like an arm that is one expression: the owner is
/// frozen while the view lives, a fresh value beside it still disagrees with it, and an owner of
/// the `case` still takes the value.
///
/// REQ-VIEW-0118, REQ-VIEW-0094, REQ-VIEW-0002
#[test]
fn a_block_arm_of_an_observed_case_freezes_the_owner_that_it_names() {
    assert_rejected(&[(
        "abs view = ref case flag { true => { a; }, false => { b; }, }; drop(a); \
         println(int: view[0]);",
        "E1009",
        "cannot drop frozen binding `a`",
    )]);
    for body in [
        "abs view = ref case flag { true => { a; }, false => { make(); }, }; println(int: view[0]);",
        "abs view = ref case flag { true => { if n == 4 { a; } else { make(); } }, false => { b; }, }; \
         println(int: view[0]);",
    ] {
        assert_eq!(rejection(&in_run(body)).0, "E1061", "{body}");
    }
    let moved =
        "erg x = case flag { true => { a; }, false => { b; }, }; drop(x); println(int: a[0]);";
    assert_eq!(rejection(&in_run(moved)).0, "E1173", "{moved}");
    let used = "{ abs view = ref case flag { true => { a; }, false => { b; }, }; println(int: view[0]); } \
                drop(a);";
    crate::explicit_receiver_parity::assert_outcome(used, &in_run(used), "accepted");
}

/// A view of an element of an array of views or of `own` freezes `own` for as long as it
/// lives, and an owner takes no page out of such an element.
///
/// REQ-CG-0088, REQ-VIEW-0002, REQ-VIEW-0094
/// GitHub issue #402
#[test]
fn an_arm_that_names_an_element_view_freezes_the_owner_beside_it() {
    let program = |body: &str| {
        format!(
            "struct Page {{ n: Int, }} verb look(abs pages: Array[abs Page, 2], erg flag: Bool) \
             {{ erg own = Page {{ n: 1, }}; {body} }} verb main() {{ }}"
        )
    };
    let view = "abs view = ref if flag { pages[0] } else { own };";
    let ended = program(&format!("{{ {view} println(int: view.n); }} own.n = 2; drop(own);"));
    let (tokens, _) = actus::lexer::scan(&ended);
    let parsed = actus::parser::parse(tokens).expect("the program should parse");
    actus::semantic::analyze(&parsed).expect("the view has ended with its block");
    for (body, code) in [
        (format!("{view} drop(own); println(int: view.n);"), "E1009"),
        (format!("{view} own.n = 2; println(int: view.n);"), "E1035"),
        ("erg taken = if flag { pages[0] } else { own };".to_owned(), "E1027"),
    ] {
        assert_eq!(rejection(&program(&body)).0, code, "{body}");
    }
}
