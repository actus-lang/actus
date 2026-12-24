//! A payload slot of the type `Void` holds nothing (ADR-0154): a constructor
//! writes no argument for it, and an argument written for it is `E1141`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "verb complete() -> Void { } verb quiet() { } \
enum Done { Yes(Void), No, } \
enum Held[T] { Full(T), Empty, } \
enum Pair { Both(Void, Int), One(Int), } \
enum Mid[T] { Three(Int, T, String), Nil, } \
enum Named { Rec { a: Void, b: Int }, Nil, } \
enum GNamed[T] { Rec { a: T, b: Int }, Nil, } ";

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
        let text = source[span.start..span.end].to_owned();
        (rendered.code().to_owned(), rendered.message().to_owned(), text)
    })
}

fn main_with(statements: &str) -> String {
    format!("verb main() -> Int {{ {statements} return 0; }}")
}

fn accepts(body: &str) {
    assert_eq!(analyze_body(body), None, "{body}");
}

/// Asserts that `body` is rejected with `E1141` at `argument`, written for the slot `slot` of
/// `variant`.
fn rejects_slot_argument(body: &str, variant: &str, slot: &str, argument: &str) {
    let (code, message, text) =
        analyze_body(body).unwrap_or_else(|| panic!("{body}: must be rejected"));
    let expected = format!(
        "payload `{slot}` of `{variant}` has the type `Void` and holds nothing, so no argument \
is written for it; remove this argument"
    );
    assert_eq!((code.as_str(), message.as_str(), text.as_str()), ("E1141", &*expected, argument));
}

/// Asserts that `body` is rejected with `E1141` at `written`, the sub-pattern written for the
/// slot `slot` of `variant`.
fn rejects_slot_pattern(body: &str, variant: &str, slot: &str, written: &str) {
    let (code, message, text) =
        analyze_body(body).unwrap_or_else(|| panic!("{body}: must be rejected"));
    let expected = format!(
        "payload `{slot}` of `{variant}` has the type `Void` and holds nothing, so a pattern has \
nothing to observe, bind or take there; remove this sub-pattern"
    );
    assert_eq!((code.as_str(), message.as_str(), text.as_str()), ("E1141", &*expected, written));
}

/// Asserts that `body` is rejected with `E1141` at the call `call` of the verb `verb`, which
/// has no result.
fn rejects_call(body: &str, verb: &str, call: &str) {
    let (code, message, text) =
        analyze_body(body).unwrap_or_else(|| panic!("{body}: must be rejected"));
    assert_eq!((code.as_str(), text.as_str()), ("E1141", call), "{body}: {message}");
    assert!(message.starts_with(&format!("`{verb}` returns nothing")), "{body}: {message}");
}

fn rejects_count(body: &str, variant: &str, expected: usize, found: usize) {
    let (code, message, _) =
        analyze_body(body).unwrap_or_else(|| panic!("{body}: must be rejected"));
    let text = format!("wrong argument count for `{variant}`: expected {expected}, found {found}");
    assert_eq!((code.as_str(), message.as_str()), ("E1041", text.as_str()), "{body}");
}

/// REQ-TYPE-0057
#[test]
fn a_constructor_of_a_result_or_an_option_writes_no_argument_for_a_void_payload() {
    accepts("verb main() -> Result[Void, String] { return Result[Void, String].Ok(); }");
    accepts("verb main() -> Result[Int, Void] { return Result[Int, Void].Err(); }");
    accepts(&main_with("erg o: Option[Void] = Option[Void].Some(); drop(o);"));
    accepts(&main_with("erg o = Option[Option[Void]].Some(Option[Void].Some()); drop(o);"));
}

/// A contextual `Ok` or `Err` is built at the type of its place.
/// REQ-TYPE-0057
#[test]
fn a_contextual_ok_or_err_writes_no_argument_for_a_void_payload() {
    accepts("verb main() -> Result[Void, String] { return Ok(); }");
    accepts("verb main() -> Result[Int, Void] { return Err(); }");
    accepts(
        "verb main(abs c: Bool) -> Result[Void, Int] { return if c { Ok() } else { Err(2) }; }",
    );
    accepts(&main_with("erg r: Result[Void, Int] = Err(1); r = Ok(); drop(r);"));
}

/// REQ-TYPE-0057
#[test]
fn a_constructor_of_a_declared_enum_writes_no_argument_for_a_void_slot() {
    accepts(&main_with("erg d: Done = Done.Yes(); drop(d);"));
    accepts(&main_with("erg p: Pair = Pair.Both(3); drop(p);"));
    accepts(&main_with("erg n: Named = Named.Rec(b: 3); drop(n);"));
}

/// A slot written as a type parameter holds nothing in the type that gives the parameter `Void`,
/// and takes its argument in every other one.
/// REQ-TYPE-0057
#[test]
fn a_slot_of_a_type_parameter_that_is_void_takes_no_argument() {
    accepts(&main_with("erg h: Held[Void] = Held[Void].Full(); drop(h);"));
    accepts(&main_with("erg m: Mid[Void] = Mid[Void].Three(4, \"abc\"); drop(m);"));
    accepts(&main_with("erg g: GNamed[Void] = GNamed[Void].Rec(b: 4); drop(g);"));
    accepts(&main_with("erg h: Held[Int] = Held[Int].Full(1); drop(h);"));
    accepts(&main_with("erg m: Mid[Int] = Mid[Int].Three(4, 5, \"abc\"); drop(m);"));
    accepts(
        "verb wrap[T](dat t: T) -> Held[T] { return Held[T].Full(t); } \
verb main() -> Int { erg h = wrap[Int](t: dat 3); drop(h); return 0; }",
    );
    rejects_count(&main_with("erg h: Held[Int] = Held[Int].Full();"), "Held.Full", 1, 0);
}

/// A variant with a payload is written with parentheses, also where no slot takes an argument, as
/// its pattern is; one that takes arguments is told how many, and one without a payload has none.
/// REQ-TYPE-0071
#[test]
fn a_constructor_of_a_void_payload_is_written_with_empty_parentheses() {
    for (enum_type, variant) in [
        ("Done", "Yes"),
        ("Held[Void]", "Full"),
        ("Option[Void]", "Some"),
        ("Result[Void, Int]", "Ok"),
        ("Result[Int, Void]", "Err"),
    ] {
        let written = format!("{enum_type}.{variant}");
        let (code, message, at) = analyze_body(&main_with(&format!("erg d = {written}; drop(d);")))
            .unwrap_or_else(|| panic!("{written}: must be rejected"));
        let expected = format!(
            "variant `{written}` has a payload that takes no argument; write `{written}()`"
        );
        assert_eq!((code.as_str(), &message, &at), ("E1041", &expected, &written));
        accepts(&main_with(&format!("erg d = {written}(); drop(d);")));
    }
    rejects_count(&main_with("erg p = Pair.Both; drop(p);"), "Pair.Both", 1, 0);
    accepts(&main_with("erg d = Done.No; erg o = Option[Void].None; drop(d); drop(o);"));
}

/// REQ-TYPE-0057, REQ-DIAG-0031
#[test]
fn an_argument_written_for_a_void_slot_is_rejected() {
    rejects_slot_argument(
        "verb main() -> Result[Void, String] { return Result[Void, String].Ok(1); }",
        "Result.Ok",
        "0",
        "1",
    );
    rejects_slot_argument(
        "verb main() -> Result[Void, String] { return Ok(1); }",
        "Result.Ok",
        "0",
        "1",
    );
    rejects_slot_argument(
        &main_with("erg o = Option[Void].Some(true);"),
        "Option.Some",
        "0",
        "true",
    );
    rejects_slot_argument(&main_with("erg d = Done.Yes(7);"), "Done.Yes", "0", "7");
    rejects_slot_argument(&main_with("erg h = Held[Void].Full(7);"), "Held.Full", "0", "7");
    rejects_slot_argument(&main_with("erg p = Pair.Both(1, 2);"), "Pair.Both", "0", "1");
    rejects_slot_argument(
        &main_with("erg m = Mid[Void].Three(4, 5, \"abc\");"),
        "Mid.Three",
        "1",
        "5",
    );
    rejects_slot_argument(&main_with("erg n = Named.Rec(a: 1, b: 3);"), "Named.Rec", "a", "1");
}

/// The argument that names a `Void` slot is the fault, also when the number of the arguments
/// fits neither the slots that hold something nor all of them.
///
/// REQ-DIAG-0031
#[test]
fn an_argument_that_names_a_void_slot_is_rejected_whatever_their_number_is() {
    let wide = "enum Wide { Rec { a: Int, b: Void, c: Void }, }";
    let body = |arguments: &str| {
        format!("{wide} verb main() -> Int {{ erg w = Wide.Rec({arguments}); return 0; }}")
    };
    for arguments in ["c: 5, a: 1", "a: 1, c: 5", "c: 5"] {
        rejects_slot_argument(&body(arguments), "Wide.Rec", "c", "5");
    }
    rejects_call(&body("c: quiet(), a: 1"), "quiet", "quiet()");
    rejects_count(&body("a: 1, a: 2"), "Wide.Rec", 1, 2);
}

/// A `Void` payload has nothing that a pattern could bind, so no binding of it reaches a
/// constructor: the sub-pattern is rejected where it is written.
///
/// REQ-TYPE-0058, REQ-DIAG-0032
#[test]
fn a_binding_of_a_void_payload_written_for_a_void_slot_is_rejected() {
    rejects_slot_pattern(
        "verb pass(dat o: Option[Void]) -> Result[Void, Int] { return case dat o { \
Option.Some(held) => Result[Void, Int].Ok(held), Option.None => Result[Void, Int].Err(1), }; } \
verb main() -> Int { return 0; }",
        "Option.Some",
        "0",
        "held",
    );
}

/// A call of a verb without a result hands nothing over, so it is no argument, for a slot of the
/// type `Void` as for any other.
/// REQ-TYPE-0057, REQ-OWN-0106
#[test]
fn a_call_without_a_result_written_for_a_void_slot_is_rejected() {
    let ok = "verb main() -> Result[Void, String] { return Result[Void, String].Ok(complete()); }";
    rejects_call(ok, "complete", "complete()");
    rejects_call(
        "verb main() -> Result[Void, String] { return Result[Void, String].Ok(quiet()); }",
        "quiet",
        "quiet()",
    );
    rejects_call(
        "verb main() -> Result[Void, String] { return Ok(complete()); }",
        "complete",
        "complete()",
    );
    rejects_call(&main_with("erg o = Option[Void].Some(complete());"), "complete", "complete()");
    rejects_call(
        &main_with("erg o = Option[Void].Some(println(int: 1));"),
        "println",
        "println(int: 1)",
    );
    rejects_call(&main_with("erg d = Done.Yes(complete());"), "complete", "complete()");
    rejects_call(&main_with("erg h = Held[Void].Full(complete());"), "complete", "complete()");
    rejects_call(&main_with("erg p = Pair.Both(complete(), 3);"), "complete", "complete()");
    rejects_call(&main_with("erg n = Named.Rec(a: complete(), b: 3);"), "complete", "complete()");
}

/// The arguments a variant takes are counted without its `Void` slots.
/// REQ-TYPE-0057
#[test]
fn the_argument_count_of_a_variant_leaves_out_its_void_slots() {
    rejects_count(&main_with("erg p = Pair.Both();"), "Pair.Both", 1, 0);
    rejects_count(&main_with("erg p = Pair.Both(1, 2, 3);"), "Pair.Both", 1, 3);
    rejects_count(&main_with("erg d = Done.Yes(1, 2);"), "Done.Yes", 0, 2);
    rejects_count(&main_with("erg n = Named.Rec();"), "Named.Rec", 1, 0);
    rejects_count(&main_with("erg o = Option[Int].Some();"), "Option.Some", 1, 0);
}
