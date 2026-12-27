//! A slot that observes takes an owner and a view of its type, however the slot is declared
//! (ADR-0046, GitHub issue #382): a field written with `abs`, and a field of a type parameter
//! that is given `abs Page`.
use crate::explicit_receiver_parity::assert_outcome;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const DECLARED: &str = "struct Page { b: Buffer, n: Int, } struct Seen { abs v: Page, } \
struct Cell[T] { v: T, } struct Own[T] { erg v: T, } struct Nest[T] { c: Cell[T], } \
struct Text { abs b: Buffer, } \
verb mk() -> Page { return Page { b: Buffer[4], n: 1, }; } \
verb eat(dat p: Page) -> Int { return p.n; } \
verb same(abs p: Page) -> abs Page { return p; } \
verb set[T](ins c: Cell[T], dat n: Option[T]) { \
case dat n { Option.Some(v) => { c.v = v; }, Option.None => { }, }; } \
verb hold[T](dat n: Option[T]) -> Int { case dat n { \
Option.Some(v) => { erg c = Cell[T] { v: v, }; return 1; }, Option.None => { return 0; }, }; } ";

/// The code of analysing `body` in a verb that observes the array `pages` of views, or `accepted`.
fn outcome(body: &str) -> String {
    let source = format!(
        "{DECLARED}verb run(abs pages: Array[abs Page, 2], abs texts: Array[abs Buffer, 2], \
         erg q: Bool) {{ erg p = mk(); erg o = mk(); {body} }} verb main() {{ }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

/// The sources that a slot of a page observes, and the slots: the declared `abs` field, the field
/// of a type parameter and the same field one struct deeper.
/// REQ-VIEW-0124
/// GitHub issue #382
#[test]
fn a_slot_that_observes_takes_an_owner_and_a_view() {
    let sources = [
        "p",
        "(p)",
        "pages[0]",
        "same(p: abs p)",
        "if q { p } else { o }",
        "(Seen { v: p, }).v",
        "if q { pages[0] } else { p }",
    ];
    for source in sources {
        for slot in [
            "Seen { v: # }",
            "Cell[abs Page] { v: # }",
            "Nest[abs Page] { c: Cell[abs Page] { v: # } }",
        ] {
            let body =
                format!("erg h = {}; println(int: 1);", slot.replace('#', &format!("{source},")));
            assert_eq!(outcome(&body), "accepted", "{body}");
        }
    }
    for body in ["erg t = Text { b: texts[0], };", "erg t = Cell[abs Buffer] { v: texts[1], };"] {
        assert_eq!(outcome(body), "accepted", "{body}");
    }
}

/// What a slot observes is frozen while its holder lives, and neither moved nor changed, and the
/// slot is assigned no other participant. It keeps no owner that nobody holds.
/// REQ-VIEW-0124, REQ-VIEW-0011, REQ-VIEW-0098, REQ-VIEW-0122
/// GitHub issue #382
#[test]
fn a_slot_of_a_type_parameter_freezes_what_it_observes() {
    for (body, code) in [
        ("erg h = Cell[abs Page] { v: p, }; eat(p: dat p);", "E1011"),
        ("erg h = Cell[abs Page] { v: if q { p } else { o }, }; eat(p: dat o);", "E1011"),
        ("erg h = Cell[abs Page] { v: p, }; append(handle: ins p.b, byte: 1u8);", "E1016"),
        ("{ erg h = Cell[abs Page] { v: p, }; } eat(p: dat p);", "accepted"),
        ("if q { erg h = Cell[abs Page] { v: p, }; } eat(p: dat p);", "accepted"),
        ("erg h = Cell[abs Page] { v: mk(), };", "E1160"),
        ("erg h = Cell[abs Page] { v: p, }; h.v = o;", "E1095"),
        ("erg h = Cell[abs Page] { v: p, }; append(handle: ins h.v.b, byte: 1u8);", "E1095"),
        ("erg h = Cell[abs Page] { v: p, }; eat(p: dat h.v);", "E1010"),
        ("erg h = Own[abs Page] { v: p, };", "E1033"),
        ("erg h = Cell[Page] { v: p, }; eat(p: dat p);", "E1005"),
    ] {
        assert_eq!(outcome(body), code, "{body}");
    }
}

/// A comparison observes both of its sides, so a slot that a type argument makes observing takes
/// part as a field that is written with `abs` does. What makes two types different stays so.
/// REQ-VIEW-0125
#[test]
fn a_slot_that_observes_is_compared_as_a_field_written_with_abs() {
    for (holder, place) in [
        ("erg h = Mark { v: s, };", "h.v"),
        ("erg h = Cell[abs Side] { v: s, };", "h.v"),
        ("erg h = Nest[abs Side] { c: Cell[abs Side] { v: s, }, };", "h.c.v"),
    ] {
        for (comparison, expected) in [
            ("# == Side.Left", "accepted"),
            ("Side.Left != #", "accepted"),
            ("# == s", "accepted"),
            ("s == #", "accepted"),
            ("# == #", "accepted"),
            ("(#) == (Mark { v: s, }).v", "accepted"),
            ("# == Turn.Left", "E1025"),
            ("# == 0", "E1025"),
            ("# < Side.Right", "E1025"),
            ("# == hand(s: dat s)", "E1011"),
        ] {
            let source = format!(
                "enum Side {{ Left, Right, }} enum Turn {{ Left, Right, }} \
                 struct Mark {{ abs v: Side, }} struct Cell[T] {{ v: T, }} \
                 struct Nest[T] {{ c: Cell[T], }} \
                 verb hand(dat s: Side) -> Side {{ return s; }} \
                 verb main() {{ erg s = Side.Left; {holder} erg same = {}; }}",
                comparison.replace('#', place)
            );
            assert_outcome(&format!("{holder} {comparison}"), &source, expected);
        }
    }
}

/// A field that owns takes no part of a place that only observes it, whichever type it has and
/// whichever arm of a conditional gives the part.
/// REQ-OWN-0132
#[test]
fn a_field_that_owns_takes_no_part_that_is_only_observed() {
    let page = "erg c = Cell[abs Page] { v: p, };";
    let text = "erg b = Buffer[4]; erg c = Cell[abs Buffer] { v: b, };";
    for (kept, part) in [(page, "c.v"), (page, "pages[0]"), (text, "c.v"), (text, "texts[0]")] {
        let (owned, fresh) = if kept == page { ("Page", "mk()") } else { ("Buffer", "Buffer[4]") };
        let observed = format!("abs {owned}");
        for source in [
            part.to_owned(),
            format!("({part})"),
            format!("if q {{ {part} }} else {{ {part} }}"),
            format!("if q {{ {part} }} else {{ {fresh} }}"),
            format!("case q {{ true => {fresh}, false => {part}, }}"),
        ] {
            for slot in
                [format!("Own[{owned}]"), format!("Own[{observed}]"), format!("Cell[{owned}]")]
            {
                let body = format!("{kept} erg h = {slot} {{ v: {source}, }};");
                assert_eq!(outcome(&body), "E1033", "{body}");
            }
        }
        let body = format!("{kept} erg h = Cell[{observed}] {{ v: {part}, }};");
        assert_eq!(outcome(&body), "accepted", "{body}");
        let body = format!("erg h = Own[{owned}] {{ v: {fresh}, }};");
        assert_eq!(outcome(&body), "accepted", "{body}");
    }
}

/// A slot that observes hands its participant to nobody: `erg` takes as little from it as `dat`,
/// whichever way leads to the slot and whichever action asks.
/// REQ-OWN-0135
/// GitHub issue #393
#[test]
fn an_argument_takes_nothing_out_of_a_slot_that_observes() {
    let actions = [
        "verb act(WORD p: TYPE) { }",
        "verb act[T](WORD p: T) { }",
        "verb act[T: Act](WORD p: T) { }",
    ];
    let slots = [
        ("erg c = Cell[abs TYPE] { v: p, };", "c.v"),
        ("erg c = Cell[abs TYPE] { v: p, };", "(c.v)"),
        ("erg c = Nest[abs TYPE] { c: Cell[abs TYPE] { v: p, }, };", "c.c.v"),
        ("", "Cell[abs TYPE] { v: p, }.v"),
        ("", "seen[0]"),
        ("", "cells[0].v"),
    ];
    for (owned, fresh) in [("Page", "mk()"), ("Buffer", "Buffer[4]")] {
        for action in actions {
            for (holder, slot) in slots {
                for word in ["erg", "dat"] {
                    let source = format!(
                        "{DECLARED}role Act {{ verb go(abs self: Self); }} \
                         perform Act for TYPE {{ verb go(abs self: TYPE) {{ }} }} {action} \
                         verb run(erg seen: Array[abs TYPE, 2], erg cells: Array[Cell[abs TYPE], 2]) \
                         {{ erg p = {fresh}; {holder} act(p: WORD {slot}); }} verb main() {{ }}"
                    );
                    let source = source.replace("WORD", word).replace("TYPE", owned);
                    assert_outcome(&source, &source, "E1010");
                }
            }
        }
    }
}

/// The way to a role method and the `?` ask the same question, and what only observes is accepted.
/// REQ-OWN-0135
/// GitHub issue #393
#[test]
fn a_method_and_a_question_mark_take_nothing_out_of_a_slot_that_observes() {
    let page = "erg c = Cell[abs Page] { v: p, };";
    let result = "erg r = Result[Page, Fault].Ok(mk()); \
                  erg c = Cell[abs Result[Page, Fault]] { v: r, };";
    for (holder, action, expected) in [
        (page, "end(self: erg c.v);", "E1010"),
        (page, "erg n = c; end(self: erg n.v);", "E1010"),
        (page, "erg q = Cell[abs Page] { v: c.v, }; end(self: erg q.v);", "E1010"),
        (page, "for erg i: Int in 0..2 { end(self: erg c.v); }", "E1010"),
        (page, "look(p: abs c.v);", "accepted"),
        (page, "end(self: erg p);", "E1016"),
        ("erg c = Own[Page] { v: p, };", "end(self: erg c.v);", "accepted"),
        (result, "erg q = c.v?;", "E1010"),
        (result, "look(p: abs c.v?);", "E1010"),
        ("erg c = Result[Page, Fault].Ok(mk());", "erg q = c?;", "accepted"),
    ] {
        let source = format!(
            "{DECLARED}enum Fault {{ Bad, }} role End {{ verb end(erg self: Self); }} \
             perform End for Page {{ verb end(erg self: Page) {{ }} }} verb look(abs p: Page) {{ }} \
             verb run() -> Result[Int, Fault] {{ erg p = mk(); {holder} {action} return Ok(1); }} \
             verb main() {{ }}"
        );
        assert_outcome(&source, &source, expected);
    }
}

/// A generic verb builds a holder that observes when it is given a view, and cannot assign to its
/// slot what somebody else owns.
/// REQ-VIEW-0124, REQ-OWN-0129
/// GitHub issue #382
#[test]
fn a_generic_verb_builds_the_slot_that_its_type_gives() {
    for (body, code) in [
        ("hold[abs Page](n: dat Option[abs Page].Some(p));", "accepted"),
        ("hold[Page](n: dat Option[Page].Some(p));", "accepted"),
        (
            "erg c = Cell[abs Page] { v: p, }; set[abs Page](c: ins c, n: dat Option[abs Page].Some(o));",
            "E1025",
        ),
        (
            "erg c = Cell[Page] { v: p, }; set[Page](c: ins c, n: dat Option[Page].Some(o));",
            "accepted",
        ),
    ] {
        assert_eq!(outcome(body), code, "{body}");
    }
}
