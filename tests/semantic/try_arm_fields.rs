//! A conditional with a `?` in an arm that is the value of a field or a payload stays where the
//! program wrote it (ADR-0146, bug #217), so the field rule sees each arm: an arm whose value is a
//! `?` makes a fresh owner, which an `abs` field rejects with `E1160` (ADR-0046, REQ-VIEW-0098).
//! A `?` that is the whole value of the field is owned by its generated binding and accepted.

const PRELUDE: &str = "struct Held { abs b: Buffer, } struct Owned { erg b: Buffer, } \
enum Slot { Kept(abs Buffer), Empty, } \
verb make() -> Buffer { return Buffer[3]; } \
verb check() -> Result[Int, Int] { return Ok(1); } \
verb make_result() -> Result[Buffer, Int] { return Ok(Buffer[2]); } ";

/// A program whose verb `run` owns `a` and `b`, has a `flag`, may use `?`, and runs `body`.
fn in_run(body: &str) -> String {
    format!(
        "{PRELUDE}verb run(erg flag: Bool) -> Result[Int, Int] {{ erg a = make(); \
         erg b = make(); {body} return Ok(0); }} \
         verb main() -> Int {{ erg result = run(flag: true); \
         return case result {{ Result.Ok(n) => n, Result.Err(e) => e, }}; }}"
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

/// The `E1160` message (without its help line) for the `?` payload of `make_result` held by `holder`.
fn fresh_try_message(holder: &str) -> String {
    format!(
        "{holder} only observes a value that another owner keeps, but the `?` payload of the call \
         to `make_result` makes a fresh owner: no participant would own it, so nothing would \
         release it"
    )
}

/// An arm whose value is a `?` makes a fresh owner, beside a view or beside another fresh owner.
///
/// REQ-VIEW-0098, REQ-CLEAN-0047, REQ-CLEAN-0048, BUG-0217
#[test]
fn a_try_in_an_arm_of_an_abs_field_or_payload_is_a_fresh_owner() {
    let field = fresh_try_message("the `abs` field `b` of `Held`");
    let payload = fresh_try_message("the `abs` payload of `Slot.Kept`");
    for (body, message) in [
        ("erg held = Held { b: if flag { make_result()? } else { ref a }, };", &field),
        ("erg held = Held { b: if flag { make_result()? } else { make() }, };", &field),
        ("erg held = Held { b: case flag { true => make_result()?, false => ref a, }, };", &field),
        ("erg slot = Slot.Kept(if flag { ref a } else { make_result()? });", &payload),
    ] {
        let (code, found) = rejection(&in_run(body));
        assert_eq!((code.as_str(), found.as_str()), ("E1160", message.as_str()), "{body}");
    }
}

/// A `?` that is the whole value of a field, a `?` in an arm whose branches all yield views, and a
/// `?` in an arm of an owning field are accepted.
///
/// REQ-VIEW-0098, REQ-CLEAN-0047, BUG-0217
#[test]
fn a_try_owned_by_its_binding_or_beside_views_only_is_accepted_in_a_field() {
    for body in [
        "erg held = Held { b: make_result()?, }; println(int: held.b[0]);",
        "erg held = Held { b: if flag { check()?; ref a } else { ref b }, }; \
         println(int: held.b[0]);",
        "erg owned = Owned { b: if flag { make_result()? } else { make() }, }; \
         println(int: owned.b[0]);",
    ] {
        crate::explicit_receiver_parity::assert_outcome(body, &in_run(body), "accepted");
    }
}
