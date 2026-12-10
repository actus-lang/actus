//! A binding declared in a branch of an `if` or a `case`, or in the body of a loop, ends with
//! that block and takes no part in the join of the paths; a view it holds ends there too, so the
//! owner it observed is mutable again on every path after the join (ADR-0016, bug #78). Before
//! ADR-0125 the view was still counted at the join, which then saw the owner frozen on one path
//! and mutable on the other and rejected the program with `E1061`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct S { n: Int, } struct V { abs b: Buffer, } struct H { erg b: Buffer, } \
verb first(abs a: Buffer) -> abs Buffer { return a; } \
verb len(abs b: Buffer) -> Int { return buffer_length(buffer: abs b); } ";

/// The code of analysing `body` in `main`, or `accepted`.
fn outcome(body: &str) -> String {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg a = Buffer[4]; erg b = Buffer[2]; erg c = true; \
         erg m = 1; {body} return 0; }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

/// A view declared in a branch, an `else if` branch, a `case` arm or a loop body ends with it:
/// the owner it observed is changed after the construct on every path.
///
/// REQ-OWN-0085, REQ-CLEAN-0003, REQ-VIEW-0071, BUG-0078
#[test]
fn a_view_declared_in_a_branch_ends_with_the_branch() {
    for (label, body) in [
        ("if", "if c { abs v = ref a; println(int: len(b: abs v)); } append(ins a, 1u8);"),
        (
            "if else",
            "if c { abs v = ref a; println(int: len(b: abs v)); } else { println(int: 0); } \
             append(ins a, 1u8);",
        ),
        (
            "else if",
            "if c { println(int: 0); } else if m == 1 { abs v = ref a; println(int: len(b: abs v)); } \
             append(ins a, 1u8);",
        ),
        (
            "case arm",
            "case m { 1 => { abs v = ref a; println(int: len(b: abs v)); }, \
             _ => { println(int: 0); }, }; append(ins a, 1u8);",
        ),
        (
            "views in both branches",
            "if c { abs v = ref a; println(int: len(b: abs v)); } \
             else { abs w = ref b; println(int: len(b: abs w)); } append(ins a, 1u8); append(ins b, 1u8);",
        ),
        (
            "view of a field",
            "erg h = H { b: Buffer[1], }; if c { abs v = ref h.b; println(int: len(b: abs v)); } \
             h.b = Buffer[2];",
        ),
        (
            "view of a struct",
            "erg s = S { n: 1, }; if c { abs v = ref s; println(int: v.n); } s.n = 2;",
        ),
        (
            "abs result",
            "if c { abs v = ref first(a: abs a); println(int: len(b: abs v)); } append(ins a, 1u8);",
        ),
        (
            "holder",
            "if c { erg h = V { b: a, }; println(int: len(b: abs h.b)); } append(ins a, 1u8);",
        ),
        (
            "fresh owner",
            "if c { abs v = ref Buffer[3]; println(int: len(b: abs v)); } append(ins a, 1u8);",
        ),
        (
            "branch value view",
            "if c { abs v = ref if c { ref a } else { ref b }; println(int: len(b: abs v)); } \
             append(ins a, 1u8); append(ins b, 1u8);",
        ),
        (
            "loop body",
            "for erg i in 0 .. 2 { abs v = ref a; println(int: len(b: abs v)); } append(ins a, 1u8);",
        ),
    ] {
        assert_eq!(outcome(body), "accepted", "{label}");
    }
}

/// A branch that leaves the verb or the loop while its view is live takes no part in the join
/// either: the path that continues finds the owner mutable.
///
/// REQ-OWN-0085, REQ-CLEAN-0025, BUG-0078
#[test]
fn a_branch_that_leaves_with_its_view_live_takes_no_part_in_the_join() {
    for (label, body) in [
        ("return", "if c { abs v = ref a; return len(b: abs v); } append(ins a, 1u8);"),
        (
            "break",
            "for erg i in 0 .. 3 { if i == 1 { abs v = ref a; println(int: len(b: abs v)); break; } } \
             append(ins a, 1u8);",
        ),
        (
            "continue",
            "for erg i in 0 .. 3 { if i == 1 { abs v = ref a; println(int: len(b: abs v)); continue; } \
             append(ins a, 1u8); }",
        ),
    ] {
        assert_eq!(outcome(body), "accepted", "{label}");
    }
}

/// What the rule does not cover stays rejected: the owner cannot change while the view of the
/// branch is live, a holder declared before the `if` keeps the view it took in a branch after
/// the join, and an `abs` binding whose branches mix a fresh owner and a view is rejected.
///
/// REQ-OWN-0085, REQ-VIEW-0069, REQ-VIEW-0094, REQ-CLEAN-0024, BUG-0078
#[test]
fn a_view_that_outlives_its_branch_still_freezes_its_owner() {
    for (label, body, code) in [
        (
            "inside the branch",
            "if c { abs v = ref a; drop(a); println(int: len(b: abs v)); }",
            "E1009",
        ),
        (
            "outer holder",
            "erg h = V { b: b, }; if c { h = V { b: a, }; } append(ins a, 1u8); \
             println(int: len(b: abs h.b));",
            "E1016",
        ),
        (
            "mixed fresh and view",
            "if c { abs v = ref if c { Buffer[1] } else { ref a }; println(int: len(b: abs v)); }",
            "E1061",
        ),
    ] {
        assert_eq!(outcome(body), code, "{label}");
    }
}
