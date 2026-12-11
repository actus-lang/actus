//! A value field is part of its struct, not a participant of its own (ADR-0046 2.1): a move-only
//! value read out of it by value is rejected with `E1010`, and the message names the path, the
//! struct and the declaration that would let the field be handed on (bug #251). An `erg` field
//! can be moved out, and the owner it leaves partly moved can be given a whole new value by an
//! assignment, which releases the fields it still owns (ADR-0132, bug #251).
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct I { n: Int, } enum E { A(Int), B(Int), } \
struct VI { p: I, q: I, } struct VB { p: Buffer, q: Buffer, } struct VE { p: E, q: E, } \
struct VR { p: Result[Int, Int], q: Result[Int, Int], } struct VH { h: VB, } \
struct P { erg p: Buffer, erg q: Buffer, } struct H { erg h: P, erg z: Buffer, } \
verb take(dat b: Buffer) -> Int { return buffer_length(buffer: abs b); } \
verb take_p(dat x: P) -> Int { return 0; } ";

/// The code and message of analysing `body` in `main`, or `accepted`.
fn outcome(body: &str) -> (String, String) {
    let source = format!("{PRELUDE}verb main() -> Int {{ {body} return 0; }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => ("accepted".to_owned(), String::new()),
        Err(error) => {
            let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
            (diagnostic.code().to_owned(), diagnostic.message().to_owned())
        }
    }
}

/// A swap through value fields of a struct, a `Buffer`, an enum and a `Result` stays rejected,
/// and the message says that the field leaves only with its struct and how to declare it.
///
/// REQ-OWN-0084, REQ-DIAG-0023, BUG-0251
#[test]
fn a_swap_through_value_fields_is_rejected_with_the_field_named() {
    for (label, body, message) in [
        (
            "struct",
            "erg x = VI { p: I { n: 1, }, q: I { n: 2, }, }; x = VI { p: x.q, q: x.p, };",
            "`x.q` is a value field of `VI`: it leaves only with the whole `VI`; \
             declare it `erg q: I` to hand it on",
        ),
        (
            "buffer",
            "erg x = VB { p: Buffer[1], q: Buffer[2], }; x = VB { p: x.q, q: x.p, };",
            "`x.q` is a value field of `VB`: it leaves only with the whole `VB`; \
             declare it `erg q: Buffer` to hand it on",
        ),
        (
            "enum",
            "erg x = VE { p: E.A(1), q: E.B(2), }; x = VE { p: x.q, q: x.p, };",
            "`x.q` is a value field of `VE`: it leaves only with the whole `VE`; \
             declare it `erg q: E` to hand it on",
        ),
        (
            "result",
            "erg x = VR { p: Ok(1), q: Err(2), }; x = VR { p: x.q, q: x.p, };",
            "`x.q` is a value field of `VR`: it leaves only with the whole `VR`; \
             declare it `erg q: Result[Int, Int]` to hand it on",
        ),
    ] {
        assert_eq!(outcome(body), ("E1010".to_owned(), message.to_owned()), "{label}");
    }
}

/// Every other move out of a value field names the path it reads, a nested one included.
///
/// REQ-OWN-0084, REQ-DIAG-0023, BUG-0251
#[test]
fn every_move_out_of_a_value_field_names_its_path() {
    for (label, body, path) in [
        ("binding", "erg x = VB { p: Buffer[1], q: Buffer[2], }; erg a = x.q;", "x.q"),
        ("dat argument", "erg x = VB { p: Buffer[1], q: Buffer[2], }; take(b: dat x.p);", "x.p"),
        (
            "nested",
            "erg y = VH { h: VB { p: Buffer[1], q: Buffer[2], }, }; erg a = y.h.q;",
            "y.h.q",
        ),
    ] {
        let (code, message) = outcome(body);
        assert_eq!(code, "E1010", "{label}");
        assert!(message.starts_with(&format!("`{path}` is a value field of `VB`")), "{label}");
    }
}

/// An owner whose `erg` fields were moved out takes a whole new value by assignment, and is
/// whole again afterwards.
///
/// REQ-OWN-0049, REQ-CLEAN-0085, BUG-0251
#[test]
fn a_partly_moved_owner_can_be_assigned_a_whole_value() {
    for (label, body) in [
        (
            "swap through locals",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg a = x.q; erg b = x.p; \
             x = P { p: a, q: b, }; take_p(x: dat x);",
        ),
        (
            "one field moved",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg a = x.q; \
             x = P { p: Buffer[3], q: a, }; take_p(x: dat x);",
        ),
        (
            "nested field moved",
            "erg y = H { h: P { p: Buffer[1], q: Buffer[2], }, z: Buffer[3], }; erg a = y.h.q; \
             y = H { h: P { p: Buffer[4], q: a, }, z: Buffer[5], };",
        ),
        (
            "in a loop",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; for erg i in 0 .. 2 { erg a = x.q; \
             x = P { p: Buffer[3], q: a, }; }",
        ),
    ] {
        assert_eq!(outcome(body).0, "accepted", "{label}: {:?}", outcome(body));
    }
}

/// What the assignment of a partly moved owner does not allow stays rejected: a read of the
/// whole owner before it, a view of a field of it (a frozen owner cannot be assigned, and a field
/// that left cannot be viewed), and branches that disagree before the join.
///
/// REQ-OWN-0049, REQ-OWN-0050, REQ-VIEW-0047, REQ-VIEW-0101, BUG-0251
#[test]
fn a_partly_moved_owner_is_still_not_read_frozen_or_joined_in_two_states() {
    for (label, body, code) in [
        (
            "whole read before",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg a = x.q; take_p(x: dat x);",
            "E1005",
        ),
        (
            "view of the field that stays",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg a = x.q; abs v = ref x.p; \
             x = P { p: Buffer[3], q: a, };",
            "E1011",
        ),
        (
            "view of the field that left",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg a = x.q; abs v = ref x.q;",
            "E1005",
        ),
        (
            "frozen before the move",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; abs v = ref x; \
             x = P { p: Buffer[3], q: Buffer[4], };",
            "E1011",
        ),
        (
            "join",
            "erg x = P { p: Buffer[1], q: Buffer[2], }; erg c = true; \
             if c { erg a = x.q; take(b: dat a); } x = P { p: Buffer[3], q: Buffer[4], };",
            "E1061",
        ),
    ] {
        assert_eq!(outcome(body).0, code, "{label}: {:?}", outcome(body));
    }
}
