//! A pattern mirrors the constructor on a payload slot of the type `Void`
//! (ADR-0154): the slot holds no participant, so a pattern writes no
//! sub-pattern for it, and a sub-pattern written for it is `E1141`. A place of
//! the type `Void` holds nothing either, so reading it as a value is `E1141`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "enum Done { Yes(Void), No, } \
enum Held[T] { Full(T), Empty, } \
enum Pair { Both(Void, Int), One(Int), } \
enum Mid[T] { Three(Int, T, String), Nil, } \
enum Named { Rec { a: Void, b: Int }, Nil, } \
struct Hollow { v: Void, n: Int, } \
verb finish() -> Result[Void, String] { return Ok(); } \
verb sink(dat v: Void) { } ";

/// The code, the message and the source text of the first error of `body` after the prelude,
/// or `None` if it is accepted.
fn analyze_body(body: &str) -> Option<(String, String, String)> {
    let source = format!("{PRELUDE}{body}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        let span = rendered.span();
        (
            rendered.code().to_owned(),
            rendered.message().to_owned(),
            source[span.start..span.end].to_owned(),
        )
    })
}

fn main_with(statements: &str) -> String {
    format!("verb main() -> Int {{ {statements} return 0; }}")
}

fn accepts(body: &str) {
    assert_eq!(analyze_body(body), None, "{body}");
}

/// Asserts that `body` is rejected with `code`, at the source text `text`, with a message
/// that holds `part`.
fn rejects(body: &str, code: &str, text: &str, part: &str) {
    let (found, message, at) =
        analyze_body(body).unwrap_or_else(|| panic!("{body}: must be rejected"));
    assert_eq!((found.as_str(), at.as_str()), (code, text), "{body}: {message}");
    assert!(message.contains(part), "{body}: {message}");
}

/// Asserts that `body` is rejected with `E1141` at `written`, the sub-pattern of the slot
/// `slot` of `variant`.
fn rejects_sub_pattern(body: &str, variant: &str, slot: &str, written: &str) {
    let part = format!(
        "payload `{slot}` of `{variant}` has the type `Void` and holds nothing, so a pattern has \
nothing to observe, bind or take there; remove this sub-pattern"
    );
    rejects(body, "E1141", written, &part);
}

const READ: &str = "this place has the type `Void` and holds nothing";

/// REQ-TYPE-0058
#[test]
fn a_pattern_writes_no_sub_pattern_for_a_void_slot() {
    accepts(&main_with(
        "erg r = finish(); erg n: Int = case dat r { Result.Ok() => 1, Result.Err(_) => 2, };",
    ));
    accepts(&main_with(
        "erg o: Option[Void] = Option[Void].Some(); \
erg n: Int = case abs o { Option.Some() => 1, Option.None => 2, };",
    ));
    accepts(&main_with(
        "erg d = Done.Yes(); erg n: Int = case dat d { Done.Yes() => 1, Done.No => 2, };",
    ));
    accepts(&main_with(
        "erg h: Held[Void] = Held[Void].Full(); \
erg n: Int = case dat h { Held.Full() => 1, Held.Empty => 2, };",
    ));
    accepts(&main_with(
        "erg r: Result[Int, Void] = Err(); \
erg n: Int = case dat r { Result.Ok(n) => n, Result.Err() => 2, };",
    ));
}

/// REQ-TYPE-0058
#[test]
fn the_sub_patterns_of_a_variant_stand_for_its_slots_that_hold_something() {
    accepts(&main_with(
        "erg p = Pair.Both(3); erg n: Int = case dat p { Pair.Both(n) => n, Pair.One(n) => n, };",
    ));
    accepts(&main_with(
        "erg m: Mid[Void] = Mid[Void].Three(4, \"abc\"); \
erg n: Int = case dat m { Mid.Three(n, text) => n, Mid.Nil => 0, };",
    ));
    accepts(&main_with(
        "erg m: Mid[Int] = Mid[Int].Three(4, 5, \"abc\"); \
erg n: Int = case dat m { Mid.Three(n, k, text) => n + k, Mid.Nil => 0, };",
    ));
    accepts(&main_with(
        "erg r = Named.Rec(b: 6); erg n: Int = case dat r { Named.Rec(b: n) => n, Named.Nil => 0, };",
    ));
}

/// REQ-TYPE-0058
#[test]
fn a_guard_stands_on_a_pattern_without_a_sub_pattern() {
    accepts(&main_with(
        "erg r = finish(); erg k: Int = 2; \
erg n: Int = case abs r { Result.Ok() if k > 1 => 1, Result.Ok() => 3, Result.Err(_) => 2, };",
    ));
    accepts(&main_with(
        "erg p = Pair.Both(3); erg k: Int = 2; \
erg n: Int = case abs p { Pair.Both(n) if n > k => n, Pair.Both(n) => 0, Pair.One(n) => n, };",
    ));
}

/// REQ-DIAG-0032
#[test]
fn a_sub_pattern_written_for_a_void_slot_is_rejected_where_it_stands() {
    let result = |pattern: &str| {
        main_with(&format!(
            "erg r = finish(); erg n: Int = case dat r {{ {pattern} => 1, Result.Err(_) => 2, }};"
        ))
    };
    rejects_sub_pattern(&result("Result.Ok(_)"), "Result.Ok", "0", "_");
    rejects_sub_pattern(&result("Result.Ok(done)"), "Result.Ok", "0", "done");
    rejects_sub_pattern(
        &main_with(
            "erg o: Option[Void] = Option[Void].Some(); \
erg n: Int = case abs o { Option.Some(_) => 1, Option.None => 2, };",
        ),
        "Option.Some",
        "0",
        "_",
    );
    rejects_sub_pattern(
        &main_with(
            "erg d = Done.Yes(); erg n: Int = case dat d { Done.Yes(_) => 1, Done.No => 2, };",
        ),
        "Done.Yes",
        "0",
        "_",
    );
    rejects_sub_pattern(
        &main_with(
            "erg h: Held[Void] = Held[Void].Full(); \
erg n: Int = case dat h { Held.Full(held) => 1, Held.Empty => 2, };",
        ),
        "Held.Full",
        "0",
        "held",
    );
}

/// REQ-DIAG-0032
#[test]
fn a_sub_pattern_for_a_void_slot_beside_other_slots_is_rejected() {
    rejects_sub_pattern(
        &main_with(
            "erg p = Pair.Both(3); erg n: Int = case dat p { Pair.Both(_, n) => n, Pair.One(n) => n, };",
        ),
        "Pair.Both",
        "0",
        "_",
    );
    rejects_sub_pattern(
        &main_with(
            "erg m: Mid[Void] = Mid[Void].Three(4, \"abc\"); \
erg n: Int = case dat m { Mid.Three(n, gap, text) => n, Mid.Nil => 0, };",
        ),
        "Mid.Three",
        "1",
        "gap",
    );
    rejects_sub_pattern(
        &main_with(
            "erg r = Named.Rec(b: 6); \
erg n: Int = case dat r { Named.Rec(a: _, b: n) => n, Named.Nil => 0, };",
        ),
        "Named.Rec",
        "a",
        "a: _",
    );
}

/// REQ-TYPE-0058
#[test]
fn the_count_of_sub_patterns_leaves_out_the_void_slots() {
    let count = |expected: usize, found: usize| format!("expected {expected}, found {found}");
    rejects(
        &main_with(
            "erg p = Pair.Both(3); erg n: Int = case dat p { Pair.Both() => 1, Pair.One(n) => n, };",
        ),
        "E1041",
        "Pair.Both()",
        &count(1, 0),
    );
    rejects(
        &main_with(
            "erg r = finish(); erg n: Int = case dat r { Result.Ok(_, _) => 1, Result.Err(_) => 2, };",
        ),
        "E1041",
        "Result.Ok(_, _)",
        &count(0, 2),
    );
    rejects(
        &main_with(
            "erg h: Held[Int] = Held[Int].Full(1); \
erg n: Int = case dat h { Held.Full() => 1, Held.Empty => 2, };",
        ),
        "E1041",
        "Held.Full()",
        &count(1, 0),
    );
    rejects(
        &main_with(
            "erg r = finish(); erg n: Int = case dat r { Result.Ok => 1, Result.Err(_) => 2, };",
        ),
        "E1048",
        "Result.Ok",
        "expected `Result.Ok()`, found `Result.Ok`",
    );
}

/// A variant with named fields mirrors its constructor. The
/// pattern of fields that are all `Void` is the empty parentheses, a named pattern leaves the
/// name of a `Void` field out, and another number of sub-patterns is `E1041`.
/// REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn a_named_payload_is_matched_as_it_is_built() {
    let hollow = "enum N { Rec { a: Void, b: Void }, Nil, } ";
    accepts(&format!(
        "{hollow}{}",
        main_with("erg n: N = N.Rec(); erg k: Int = case dat n { N.Rec() => 3, N.Nil => 1, };")
    ));
    rejects(
        &format!(
            "{hollow}{}",
            main_with("erg n: N = N.Rec(); erg k: Int = case dat n { N.Rec => 3, N.Nil => 1, };")
        ),
        "E1048",
        "N.Rec",
        "expected `N.Rec()`, found `N.Rec`",
    );
    accepts(&main_with(
        "erg r: Named = Named.Rec(b: 6); \
erg k: Int = case dat r { Named.Rec(b: x) => x, Named.Nil => 1, };",
    ));
    rejects(
        &main_with(
            "erg r: Named = Named.Rec(b: 6); \
erg k: Int = case dat r { Named.Rec() => 3, Named.Nil => 1, };",
        ),
        "E1041",
        "Named.Rec()",
        "expected 1, found 0",
    );
    rejects(
        &main_with("erg r: Named = Named.Rec(); return 1;"),
        "E1041",
        "Named.Rec()",
        "expected 1, found 0",
    );
    rejects_sub_pattern(
        &main_with(
            "erg r: Named = Named.Rec(b: 6); \
erg k: Int = case dat r { Named.Rec(a: y, b: x) => x, Named.Nil => 1, };",
        ),
        "Named.Rec",
        "a",
        "a: y",
    );
}

/// REQ-TYPE-0058
#[test]
fn a_pattern_without_a_sub_pattern_covers_its_variant() {
    rejects(
        &main_with("erg r = finish(); erg n: Int = case dat r { Result.Err(_) => 2, };"),
        "E1045",
        "case dat r { Result.Err(_) => 2, }",
        "missing: Ok",
    );
    rejects(
        &main_with(
            "erg r = finish(); \
erg n: Int = case dat r { Result.Ok() => 1, Result.Ok() => 3, Result.Err(_) => 2, };",
        ),
        "E1047",
        "Result.Ok()",
        "duplicate pattern `Result.Ok`",
    );
}

/// A generic verb is written once: its pattern has the sub-pattern of the slot of its type
/// parameter, whatever type an instance gives the parameter.
///
/// REQ-TYPE-0058, REQ-CG-0057
#[test]
fn a_generic_verb_writes_the_sub_pattern_of_a_slot_of_its_type_parameter() {
    accepts(
        "verb is_full[T](abs h: Held[T]) -> Bool { \
return case abs h { Held.Full(_) => true, Held.Empty => false, }; } \
verb main() -> Int { erg h: Held[Void] = Held[Void].Full(); \
if is_full[Void](h: abs h) { return 1; } return 0; }",
    );
}

/// REQ-OWN-0118, REQ-DIAG-0033
#[test]
fn a_place_of_the_type_void_is_not_read_as_a_value() {
    let array = "erg a: Array[Void, 2] = Array[Void, 2](); ";
    rejects(&main_with(&format!("{array}erg x = a[0];")), "E1141", "a[0]", READ);
    rejects(
        &format!("verb look(abs h: Hollow) {{ erg x = h.v; }} {}", main_with("")),
        "E1141",
        "h.v",
        READ,
    );
    rejects(
        &format!("verb pass(dat w: Void) {{ sink(v: dat w); }} {}", main_with("")),
        "E1141",
        "w",
        READ,
    );
    rejects(
        &format!("verb keep(abs w: Void) {{ erg c = w; }} {}", main_with("")),
        "E1141",
        "w",
        READ,
    );
    rejects(
        &format!(
            "verb step() -> Result[Int, String] {{ erg x = finish()?; return Ok(1); }} {}",
            main_with("")
        ),
        "E1141",
        "finish()?",
        READ,
    );
}

/// The value of an arm is handed on by its conditional: a place of the type `Void` is no value
/// of an arm, in an `if` as in a `case`, written as the arm, as the end of a block arm, or as
/// the end of an `if` that ends a block arm, and in every place that receives the conditional.
///
/// REQ-OWN-0118, REQ-DIAG-0033
#[test]
fn a_place_of_the_type_void_is_not_the_value_of_an_arm() {
    let conditionals = [
        "if h.n == 0 { h.v } else { 1 }",
        "if h.n == 0 { 1 } else { h.v }",
        "if h.n == 0 { h.v } else if h.n == 1 { 2 } else { 1 }",
        "if h.n == 0 { h.v } else { h.v }",
        "case h.n { 0 => h.v, _ => 1, }",
        "case h.n { 0 => 1, _ => h.v, }",
        "case h.n { 0 => { h.v; }, _ => 1, }",
        "case h.n { 0 => { if h.n == 0 { h.v; } else { 1; } }, _ => 1, }",
        "case h.n { 0 => h.v, _ => h.v, }",
    ];
    for conditional in conditionals {
        for receiver in [
            format!("erg x: Int = {conditional}; return x;"),
            format!("erg x = {conditional}; return 0;"),
            format!("erg x: Int = 0; x = {conditional}; return x;"),
            format!("return {conditional};"),
        ] {
            let body =
                format!("verb look(abs h: Hollow) -> Int {{ {receiver} }} {}", main_with(""));
            rejects(&body, "E1141", "h.v", READ);
        }
    }
}

/// An arm of a conditional that is a statement hands nothing on, so the place that ends it
/// is read by nothing.
///
/// REQ-OWN-0118
#[test]
fn a_place_of_the_type_void_that_ends_an_arm_of_a_statement_is_accepted() {
    for statement in [
        "if h.n == 0 { h.v; } else { 1; }",
        "case h.n { 0 => { h.v; }, _ => { 1; }, };",
        "case h.n { 0 => h.v, _ => h.v, };",
    ] {
        accepts(&format!(
            "verb look(abs h: Hollow) -> Int {{ {statement} return 0; }} {}",
            main_with("")
        ));
    }
}

/// What the rule leaves alone: a declaration that names `Void`, and a `?` statement whose
/// payload nothing takes.
///
/// REQ-OWN-0118
#[test]
fn a_place_of_the_type_void_that_nothing_reads_is_accepted() {
    accepts(&main_with("erg a: Array[Void, 2] = Array[Void, 2]();"));
    accepts(&format!("verb look(abs h: Hollow) -> Int {{ return h.n; }} {}", main_with("")));
    accepts(&format!(
        "verb step() -> Result[Int, String] {{ finish()?; return Ok(1); }} {}",
        main_with("")
    ));
}
