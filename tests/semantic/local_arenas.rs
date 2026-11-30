//! An arena that a verb creates stays in that verb (ADR-0030, bug #143): its
//! storage is a slot of the verb's frame, so returning it, alone or inside a
//! value that holds it, or storing it into a place the caller owns is `E1077`.
//! An arena received as an `erg` or `dat` parameter is the caller's storage and
//! can be handed back.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ArenaHolderError, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Node { value: Int, } struct Hv { erg a: Arena[64], } \
struct Outer { erg inner: Hv, } \
verb pass(dat held: Arena[64]) -> Arena[64] { return held; } verb main() {} ";

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

/// The arena, holder and destination that the error of `verb_source` names.
fn escape_of(label: &str, verb_source: &str) -> (String, Option<String>, Option<String>) {
    let error = analyze_source(&format!("{PRELUDE}{verb_source}"))
        .expect_err(&format!("{label} must be rejected"));
    match error {
        SemanticErrorKind::ArenaHolder(ArenaHolderError::LocalArena(escape)) => {
            (escape.arena, escape.holder, escape.destination)
        }
        other => panic!("{label}: expected a local arena escape, found {other:?}"),
    }
}

fn names(
    arena: &str,
    holder: Option<&str>,
    destination: Option<&str>,
) -> (String, Option<String>, Option<String>) {
    (arena.to_owned(), holder.map(str::to_owned), destination.map(str::to_owned))
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_fresh_arena() {
    for (label, source) in [
        ("unbound", "verb f() -> Arena[64] { return Arena[64](); }"),
        ("grouped", "verb f() -> Arena[64] { return (Arena[64]()); }"),
    ] {
        assert_eq!(escape_of(label, source), names("Arena[64]()", None, None), "{label}");
    }
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_bound_local_arena() {
    let source = "verb f() -> Arena[64] { erg a = Arena[64](); return a; }";
    assert_eq!(escape_of("bound", source), names("a", None, None));
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_holder_that_holds_a_fresh_arena() {
    for (label, source, holder) in [
        ("literal", "verb f() -> Hv { return Hv { a: Arena[64](), }; }", "Hv { .. }"),
        (
            "nested",
            "verb f() -> Outer { return Outer { inner: Hv { a: Arena[64](), }, }; }",
            "Outer { .. }",
        ),
    ] {
        assert_eq!(escape_of(label, source), names("Arena[64]()", Some(holder), None), "{label}");
    }
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_bound_local_holder() {
    let source = "verb f() -> Hv { erg h = Hv { a: Arena[64](), }; return h; }";
    assert_eq!(escape_of("bound holder", source), names("h", None, None));
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_an_enum_payload_that_holds_a_fresh_arena() {
    for (label, source) in [
        ("holder", "verb f() -> Option[Hv] { return Option[Hv].Some(Hv { a: Arena[64](), }); }"),
        ("arena", "verb f() -> Option[Arena[64]] { return Option[Arena[64]].Some(Arena[64]()); }"),
    ] {
        let (arena, holder, destination) = escape_of(label, source);
        assert_eq!(arena, "Arena[64]()", "{label}");
        assert_eq!(holder.as_deref(), Some("Some(..)"), "{label}");
        assert_eq!(destination, None, "{label}");
    }
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_an_array_that_holds_a_local_holder() {
    let source = "verb f() -> Array[Hv, 2] { erg hs: Array[Hv, 2] = Array[Hv, 2](); \
        hs[0] = Hv { a: Arena[64](), }; return hs; }";
    assert_eq!(escape_of("array", source), names("hs", None, None));
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_returning_a_local_arena_that_a_call_hands_back() {
    let source = "verb f() -> Arena[64] { erg l = Arena[64](); return pass(held: dat l); }";
    assert_eq!(escape_of("through a call", source), names("l", Some("pass(..)"), None));
}

/// REQ-OWN-0001, BUG-0143
#[test]
fn rejects_storing_a_fresh_arena_into_a_place_the_caller_owns() {
    for (label, source, holder, destination) in [
        ("ins holder field", "verb f(ins h: Hv) { h.a = Arena[64](); }", None, "h.a"),
        (
            "ins nested field",
            "verb f(ins o: Outer) { o.inner.a = Arena[64](); }",
            None,
            "o.inner.a",
        ),
        (
            "erg holder field",
            "verb f(erg h: Hv) -> Hv { h.a = Arena[64](); return h; }",
            None,
            "h.a",
        ),
        (
            "ins holder whole",
            "verb f(ins h: Hv) { h = Hv { a: Arena[64](), }; }",
            Some("Hv { .. }"),
            "h",
        ),
        (
            "ins array element",
            "verb f(ins hs: Array[Hv, 2]) { hs[0] = Hv { a: Arena[64](), }; }",
            Some("Hv { .. }"),
            "hs[..]",
        ),
    ] {
        assert_eq!(
            escape_of(label, source),
            names("Arena[64]()", holder, Some(destination)),
            "{label}"
        );
    }
}

/// REQ-OWN-0001, REQ-OWN-0002, BUG-0143
#[test]
fn rejects_returning_a_parameter_that_was_given_a_local_arena() {
    for (label, source, arena) in [
        ("arena", "verb f(erg a: Arena[64]) -> Arena[64] { a = Arena[64](); return a; }", "a"),
        ("holder", "verb f(dat h: Hv) -> Hv { h = Hv { a: Arena[64](), }; return h; }", "h"),
    ] {
        assert_eq!(escape_of(label, source), names(arena, None, None), "{label}");
    }
}

/// REQ-OWN-0002, BUG-0143
#[test]
fn accepts_returning_an_arena_parameter_it_owns() {
    for (label, source) in [
        ("erg arena", "verb f(erg a: Arena[64]) -> Arena[64] { return a; }"),
        ("dat arena", "verb f(dat a: Arena[64]) -> Arena[64] { return a; }"),
        ("erg holder", "verb f(erg h: Hv) -> Hv { return h; }"),
        ("dat holder", "verb f(dat h: Hv) -> Hv { return h; }"),
        ("through a call", "verb f(dat a: Arena[64]) -> Arena[64] { return pass(held: dat a); }"),
    ] {
        analyze_source(&format!("{PRELUDE}{source}"))
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-OWN-0001, BUG-0143, REQ-CLEAN-0069
#[test]
fn accepts_an_arena_that_stays_in_its_verb() {
    for (label, source) in [
        (
            "local use",
            "verb f() -> Int { erg a = Arena[64](); erg n = place(arena: ins a, value: Node { value: 1, }); return n.value; }",
        ),
        (
            "local holder field",
            "verb f() -> Int { erg h = Hv { a: Arena[64](), }; h.a = Arena[64](); return 1; }",
        ),
        ("ins arena replaced", "verb f(ins a: Arena[64]) { a = Arena[64](); }"),
    ] {
        analyze_source(&format!("{PRELUDE}{source}"))
            .unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}
