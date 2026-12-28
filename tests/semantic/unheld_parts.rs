//! A view that is still there after the statement observes no part of a new value whose end acts
//! (REQ-VIEW-0127 in ADR-0046): the statement ends the whole value, and the view would outlive it.
use crate::explicit_receiver_parity::{assert_outcome, outcome};
use actus::diagnostics::render_semantic_error;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// A struct `Shelf` that holds `held` beside its parts and that `declared` may say more about, and
/// what observes a part of it. `body` is a part of a verb that can leave with a `Result`.
fn program(held: &str, declared: &str, body: &str) -> String {
    let (field, value) = held.split_once('=').unwrap_or(("", ""));
    format!(
        "struct Note {{ n: Int, }} struct Deep {{ note: Note, }} enum Fault {{ Bad, }} \
         struct Seen {{ abs p: Note, m: Int, }} struct Held {{ s: Seen, }} \
         enum Slot {{ Two(abs Note, Int), None, }} struct Title {{ abs p: String, }} \
         verb note(erg n: Int) -> Note {{ return Note {{ n: n, }}; }} \
         struct Shelf {{ note: Note, erg kept: Note, deep: Deep, row: Array[Note, 2], \
         o: Option[Note], n: Int, title: String, {field} }} {declared} \
         verb make() -> Shelf {{ return Shelf {{ note: note(n: 1), kept: note(n: 2), \
         deep: Deep {{ note: note(n: 3), }}, row: Array[Note, 2](), \
         o: Option[Note].Some(note(n: 4)), n: 5, title: \"t\", {value} }}; }} \
         verb many() -> Array[Shelf, 2] {{ erg a = Array[Shelf, 2](); a[0] = make(); return a; }} \
         verb load() -> Result[Shelf, Fault] {{ return Ok(make()); }} \
         verb ask(erg n: Int) -> Result[Int, Fault] {{ return Ok(n); }} \
         verb look(abs p: Note, erg m: Int) -> Int {{ return p.n + m; }} \
         verb go(erg k: Int, abs outer: Note, dat slots: Array[abs Note, 2]) -> Result[Int, Fault] \
         {{ erg own = note(n: 5); {body} return Ok(1); }} verb main() {{ }}"
    )
}

/// The wholes whose end acts: an owner in them, a contract, and a contract of a part.
const ENDS: [(&str, &str); 3] = [
    ("erg b: Buffer,=b: Buffer[2],", ""),
    ("", "perform Drop for Shelf { verb drop(ins self: Shelf) { } }"),
    (
        "erg e: End,=e: End { n: 1, },",
        "struct End { n: Int, } perform Drop for End { verb drop(ins self: End) { } }",
    ),
];

/// Who observes the part `@` after the statement, and the code of the rejection.
const OBSERVERS: [(&str, &str); 11] = [
    ("abs v = ref @; println(int: v.n);", "E1010"),
    ("abs v: Note = ref (@); println(int: v.n);", "E1010"),
    ("abs v = ref if k > 2 { @ } else { @ }; println(int: v.n);", "E1010"),
    ("abs v = ref if k > 2 { @ } else { own }; println(int: v.n);", "E1010"),
    ("erg s = Seen { p: @, m: 1, }; println(int: s.p.n);", "E1160"),
    ("erg s = Seen { p: ref @, m: ask(n: k)?, }; println(int: s.p.n);", "E1160"),
    ("erg s = Held { s: Seen { p: if k > 2 { @ } else { own }, m: 1, }, };", "E1160"),
    ("erg s = Slot.Two(@, 1);", "E1160"),
    ("erg s = Slot.Two(@, if k > 5 { return Ok(3); } else { 4 });", "E1160"),
    ("erg s = Seen { p: own, m: 1, }; s = Seen { p: @, m: 1, };", "E1160"),
    ("erg n = Seen { p: @, m: 1, }.m;", "E1160"),
];

/// Whether the arm of a conditional holds the value that `part` is a part of, because an index in the
/// arm can leave: a binding outlives the arm.
fn ends_in_arm(observer: &str, part: &str) -> bool {
    observer.contains("{ @ }") && (part.contains("return") || part.contains('?'))
}

/// REQ-VIEW-0127
/// GitHub issue #418
#[test]
fn a_view_that_outlives_a_part_of_a_new_value_is_rejected() {
    let parts = [
        "make().note",
        "make().kept",
        "(make()).deep.note",
        "make().row[1]",
        "make().row[if k > 5 { return Ok(9); } else { 0 }]",
        "many()[0].note",
        "many()[ask(n: 0)?].note",
        "(if k > 1 { make() } else { make() }).note",
    ];
    for part in parts {
        for (observer, code) in OBSERVERS {
            let body = observer.replace('@', part);
            let code = if ends_in_arm(observer, part) { "E1018" } else { code };
            for (held, declared) in ENDS {
                assert_outcome(&body, &program(held, declared, &body), code);
            }
        }
    }
    let element = "slots[0] = make().note;";
    for (held, declared) in ENDS {
        assert_outcome(element, &program(held, declared, element), "E1160");
        let title = "erg t = Title { p: make().title, };";
        assert_outcome(title, &program(held, declared, title), "E1160");
    }
}

/// What the rule leaves alone: a whole whose end does nothing, a payload that has an owner, a view
/// that ends with the statement, and a scalar.
/// REQ-VIEW-0127, REQ-CLEAN-0047, REQ-COPY-0031
/// GitHub issue #418
#[test]
fn a_part_is_observed_while_its_value_is_there() {
    let plain = ("", "");
    for part in ["make().note", "make().kept", "make().deep.note", "many()[ask(n: 0)?].note"] {
        for (observer, _) in OBSERVERS {
            let body = observer.replace('@', part);
            let expected = if ends_in_arm(observer, part) { "E1018" } else { "accepted" };
            assert_outcome(&body, &program(plain.0, plain.1, &body), expected);
        }
    }
    for (held, declared) in ENDS {
        for body in [
            "abs v = ref load()?.note; println(int: v.n);",
            "erg s = Seen { p: load()?.note, m: 1, }; println(int: s.p.n);",
            "erg shelf = make(); abs v = ref shelf.note; erg s = Seen { p: shelf.kept, m: v.n, };",
            "println(int: look(p: abs make().note, m: 1));",
            "println(int: look(p: abs make().kept, m: if k > 5 { return Ok(1); } else { 2 }));",
            "erg n = make().deep.note.n + many()[ask(n: 0)?].note.n;",
            "abs n = ref make().n; println(int: n);",
            "erg n = case abs many()[ask(n: 0)?].o { Option.Some(x) => x.n, Option.None => 0, };",
        ] {
            assert_outcome(body, &program(held, declared, body), "accepted");
        }
    }
}

/// A pattern that observes a part of a new value lends it to its arm, and the arm hands on neither
/// a view of it nor a holder of one.
/// REQ-VIEW-0127, REQ-VIEW-0024
#[test]
fn an_arm_hands_on_no_view_of_a_new_value() {
    let taken = "case abs many()[ask(n: 0)?].o";
    let seen = |p: &str| format!("Seen {{ p: {p}, m: 1, }}");
    for body in [
        format!("abs v = ref {taken} {{ Option.Some(x) => x, Option.None => outer, }};"),
        format!(
            "erg s = {taken} {{ Option.Some(x) => {}, Option.None => {}, }};",
            seen("x"),
            seen("outer")
        ),
        format!(
            "erg s = {}; s = {taken} {{ Option.Some(x) => {}, Option.None => {}, }};",
            seen("own"),
            seen("x"),
            seen("outer")
        ),
    ] {
        for (held, declared) in ENDS {
            assert_outcome(&body, &program(held, declared, &body), "E1018");
        }
        assert_outcome(&body, &program("", "", &body), "accepted");
    }
}

/// The type of a whole in a generic verb is judged by what may be given for its parameter.
/// REQ-VIEW-0127, REQ-CLEAN-0102
#[test]
fn a_part_of_a_generic_whole_is_judged_for_the_worst_case() {
    for (parameter, whole, expected) in [
        ("T", "T", "E1010"),
        ("T: Numeric", "T", "accepted"),
        ("T", "Int", "accepted"),
        ("T", "Buffer", "E1010"),
    ] {
        let value = match whole {
            "T" => "item",
            "Int" => "1",
            _ => "Buffer[1]",
        };
        let source = format!(
            "struct Note {{ n: Int, }} struct Cell[T] {{ note: Note, erg v: T, }} \
             verb cell[T](dat v: T) -> Cell[T] {{ return Cell[T] {{ note: Note {{ n: 1, }}, v: v, }}; }} \
             verb go[{parameter}](dat item: T) -> Int {{ \
             abs v = ref cell[{whole}](v: dat {value}).note; return v.n; }} verb main() {{ }}"
        );
        assert_eq!(outcome(&source), expected, "{parameter} {whole}");
    }
}

/// The message names the part, the whole value and who would observe the part, and never a binding
/// that the analysis made.
/// REQ-VIEW-0127, REQ-DIAG-0030
#[test]
fn the_message_names_the_part_and_the_value_that_ends() {
    for (body, part, observer) in [
        ("abs v = ref make().note;", "`make().note`", "`v`"),
        (
            "erg s = Seen { p: make().note, m: ask(n: k)?, };",
            "`make(..).note`",
            "the `abs` field `p` of `Seen`",
        ),
    ] {
        let source = program(ENDS[0].0, ENDS[0].1, body);
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "{errors:?}");
        let error = analyze(&parse(tokens).expect("the source parses")).expect_err(body);
        let message = render_semantic_error(&source, &error);
        for part in [
            &format!("{part} is a part of a new `Shelf` that no participant holds"),
            "the `Shelf` ends with this statement",
            &format!("{observer} would observe the part after it"),
            "bind the value to an `erg` binding first",
        ] {
            assert!(message.contains(part), "{body}: {part}: {message}");
        }
    }
}
