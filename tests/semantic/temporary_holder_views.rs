//! A view held by a temporary ends when the temporary ends (ADR-0046 2.3, bug #101). A struct
//! literal or an enum constructor that holds an `abs` view, or a call result that can hold one,
//! and that no binding, field or element receives, is handed to a call with `dat` or `erg`, or
//! discarded by its statement. Before the fix the source it observed stayed frozen until the end
//! of the block, although no participant observed it after the call or the statement.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct V { abs b: Buffer, } struct V2 { abs b: Buffer, erg c: Buffer, } \
enum S { Held(abs Buffer), Empty, } struct O { erg v: Option[V], } \
verb len(dat v: V) -> Int { return buffer_length(buffer: abs v.b); } \
verb count(dat s: S) -> Int { return case s { S.Held(b) => buffer_length(buffer: abs b), \
S.Empty => 0, }; } \
verb wrap(abs b: Buffer) -> V { return V { b: b, }; } \
verb grow(ins b: Buffer) -> Int { append(ins b, 1u8); return buffer_length(buffer: abs b); } \
verb both(dat v: V, ins x: Buffer) -> Int { append(ins x, 1u8); return buffer_length(buffer: abs v.b); } ";

/// [`outcome_of`] after the prelude alone.
fn outcome(body: &str) -> String {
    outcome_of(PRELUDE, body)
}

/// The code of analysing `body` in `main` after the declarations `declared`, or `accepted`.
fn outcome_of(declared: &str, body: &str) -> String {
    let source = format!(
        "{declared}verb main() -> Int {{ erg a = Buffer[4]; erg c = true; {body} return 0; }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    match analyze(&parse(tokens).expect("source should parse")) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
    }
}

/// The view of a temporary holder ends after the call that takes the holder with `dat`, or at
/// the end of the statement that discards it, so the owner it observed can change after it.
///
/// REQ-VIEW-0099, REQ-VIEW-0020, REQ-VIEW-0023, BUG-0101
#[test]
fn the_view_of_a_temporary_ends_with_the_temporary() {
    for (label, body) in [
        ("dat literal", "println(int: len(v: dat V { b: a, })); append(ins a, 1u8);"),
        ("drop after", "erg n = len(v: dat V { b: a, }); drop(a); println(int: n);"),
        ("discarded literal", "V { b: a, }; append(ins a, 1u8);"),
        ("enum payload", "println(int: count(s: dat S.Held(a))); append(ins a, 1u8);"),
        ("call result", "println(int: len(v: dat wrap(b: abs a))); append(ins a, 1u8);"),
        (
            "loop body",
            "for erg i in 0 .. 3 { println(int: len(v: dat V { b: a, })); append(ins a, 1u8); }",
        ),
        ("if condition", "if len(v: dat V { b: a, }) > 0 { append(ins a, 1u8); }"),
        ("same statement", "println(int: len(v: dat V { b: a, }) + grow(b: ins a));"),
    ] {
        assert_eq!(outcome(body), "accepted", "{label}");
    }
}

/// A view that a binding, a field or an element receives, or that is still live in the same
/// call, keeps its source frozen, and so does a holder binding that is handed on.
///
/// REQ-VIEW-0099, REQ-VIEW-0023, REQ-VIEW-0020, REQ-VIEW-0011, BUG-0101
#[test]
fn a_view_that_a_holder_receives_keeps_its_source_frozen() {
    for (label, body, code) in [
        (
            "binding",
            "erg h = V { b: a, }; append(ins a, 1u8); println(int: len(v: dat h));",
            "E1016",
        ),
        (
            "field",
            "erg o = O { v: Option[V].None, }; o.v = Option[V].Some(V { b: a, }); append(ins a, 1u8);",
            "E1016",
        ),
        ("call result binding", "erg h = wrap(b: abs a); append(ins a, 1u8);", "E1016"),
        ("same call", "println(int: both(v: dat V { b: a, }, x: ins a));", "E1016"),
        ("same literal", "erg h = V2 { b: a, c: a, };", "E1011"),
        (
            "moved holder",
            "erg h = V { b: a, }; println(int: len(v: dat h)); append(ins a, 1u8);",
            "E1016",
        ),
        (
            "outer binding",
            "erg d = Buffer[1]; erg h = V { b: d, }; if c { h = V { b: a, }; } append(ins a, 1u8);",
            "E1016",
        ),
    ] {
        assert_eq!(outcome(body), code, "{label}");
    }
}

/// An action of the language that gives a number, like `append`, ends the views of the temporaries
/// in its arguments as a verb that gives a number does. The storage of `raw_slice` is still
/// observed after the action.
///
/// REQ-VIEW-0099
#[test]
fn the_number_that_an_action_of_the_language_gives_keeps_no_view() {
    for (body, expected) in [
        ("erg n = append(ins d, wrap(b: abs a).b[0]); a[0] = 1u8;", "accepted"),
        ("erg n = 0; n = append(ins d, wrap(b: abs a).b[0]); a[0] = 1u8;", "accepted"),
        ("erg n = append(ins d, wrap(b: abs a).b[0]) + 1; a[0] = 1u8;", "accepted"),
        ("erg h = wrap(b: abs a); erg n = append(ins d, h.b[0]); a[0] = 1u8;", "E1011"),
        ("abs s = ref raw_slice(buffer: abs a, start: 0, length: 1); a[0] = 1u8;", "E1011"),
    ] {
        assert_eq!(outcome(&format!("erg d = Buffer[1]; {body}")), expected, "{body}");
    }
}

/// A number that is read through a view is a value: once it is read, the temporary that held the
/// view has ended, and nothing observes the source. A part that is no scalar is still observed.
///
/// REQ-VIEW-0099
/// GitHub issue #369
#[test]
fn a_number_read_through_a_view_holds_no_view() {
    for (body, expected) in [
        ("erg n = wrap(b: abs a).b[0]; a[0] = 1u8;", "accepted"),
        ("erg n = V { b: a, }.b[0]; append(ins a, n);", "accepted"),
        ("erg n = 0u8; n = wrap(b: abs a).b[0]; a[0] = n;", "accepted"),
        ("erg k = Buffer[wrap(b: abs a).b[0] as Int]; drop(a);", "accepted"),
        ("if wrap(b: abs a).b[0] == 0u8 { a[0] = 1u8; }", "accepted"),
        ("erg n = wrap(b: abs a).b[grow(b: ins a)];", "E1016"),
        ("erg h = wrap(b: abs a); erg n = h.b[0]; a[0] = 1u8;", "E1011"),
        ("abs s = ref wrap(b: abs a).b; erg n = s[0]; a[0] = 1u8;", "E1011"),
        ("erg h = V2 { b: a, c: Buffer[wrap(b: abs a).b[0] as Int], }; a[0] = 1u8;", "E1011"),
    ] {
        assert_eq!(outcome(body), expected, "{body}");
    }
}

/// An owner that is taken out of a temporary holds the views that its own type can hold: a buffer
/// holds none, and a `Seen` one of a page and none of a buffer. What it observes stays frozen.
///
/// REQ-VIEW-0123, REQ-VIEW-0104
/// GitHub issue #380
#[test]
fn an_owner_taken_out_of_a_temporary_holds_the_views_of_its_type() {
    let declared = "struct Page { n: Int, } struct Seen { abs page: Page, erg note: Buffer, } \
        struct Rest { abs b: Buffer, erg own: Buffer, erg seen: Seen, erg v: V, } \
        verb rest(abs b: Buffer, abs p: Page) -> Rest { return Rest { b: b, own: Buffer[1], \
        seen: Seen { page: p, note: Buffer[1], }, v: V { b: b, }, }; } \
        verb seen(abs p: Page) -> Seen { erg local = Buffer[1]; \
        return rest(b: abs local, p: abs p).PART; } \
        verb end(dat b: Buffer) -> Int { return 1; } \
        verb take(dat b: Buffer, erg n: Int) -> Int { return n; } \
        verb look(abs b: Buffer, erg n: Int) -> Int { return n; } ";
    let act = |part: &str, body: &str| {
        let verbs = declared.replace("PART", part);
        outcome_of(&format!("{verbs}{PRELUDE}"), &format!("erg p = Page {{ n: 1, }}; {body}"))
    };
    for (body, expected) in [
        ("erg x = rest(b: abs a, p: abs p).own; a[0] = 1u8; p.n = 2; drop(x);", "accepted"),
        ("erg x = rest(b: abs a, p: abs p).seen; a[0] = 1u8; drop(x);", "accepted"),
        ("erg x = rest(b: abs a, p: abs p).seen; p.n = 2; drop(x);", "E1035"),
        ("erg x = rest(b: abs a, p: abs p).seen.note; p.n = 2; drop(x);", "accepted"),
        ("erg x = rest(b: abs a, p: abs p).v; a[0] = 1u8;", "E1011"),
        ("erg x = Buffer[1]; x = rest(b: abs a, p: abs p).own; drop(a);", "accepted"),
        (
            "erg x = Option[Buffer].Some(rest(b: abs a, p: abs p).own); drop(a); drop(x);",
            "accepted",
        ),
        ("erg x = V2 { b: a, c: rest(b: abs a, p: abs p).own, }; a[0] = 1u8;", "E1011"),
        ("erg n = take(b: dat rest(b: abs a, p: abs p).own, n: end(b: dat a));", "accepted"),
        ("erg n = look(b: abs rest(b: abs a, p: abs p).own, n: end(b: dat a));", "E1011"),
        ("erg k = rest(b: abs a, p: abs p); erg x = k.own; a[0] = 1u8;", "E1011"),
    ] {
        assert_eq!(act("seen", body), expected, "{body}");
    }
    assert_eq!(act("seen.note", ""), "E1026", "another type is returned");
    let kept = declared.replace("-> Seen", "-> V").replace("PART", "v");
    assert_eq!(outcome_of(&format!("{kept}{PRELUDE}"), ""), "E1018", "a view of a local");
}

/// A generic verb does not know which views the type can hold that a type parameter is given, so
/// a part that is or owns a value of it keeps what the temporary observes. A part of a type that
/// the verb knows keeps only what its type can hold.
///
/// REQ-VIEW-0123
/// GitHub issue #380
#[test]
fn a_part_of_a_type_parameter_keeps_what_its_temporary_observes() {
    let declared = "struct Page { n: Int, } struct Cell[T] { erg v: T, } \
        struct Tag[T] { erg own: T, erg cell: Cell[T], erg some: Option[T], erg note: Buffer, \
        abs p: Page, } struct Sees[T] { erg note: Buffer, abs v: T, } \
        verb tag[T](dat x: T, dat y: T, abs p: Page) -> Tag[T] { return Tag[T] { own: x, \
        cell: Cell[T] { v: y, }, some: Option[T].None, note: Buffer[1], p: p, }; } \
        verb sees[T](abs v: T) -> Sees[T] { return Sees[T] { note: Buffer[1], v: v, }; } \
        verb pass[T](dat t: T, dat p: Page) -> Int { return p.n; } ";
    let read = "tag[T](x: dat x, y: dat y, p: abs p)";
    let generic = |body: &str| {
        let verb = format!("verb g[T](dat x: T, dat y: T, dat p: Page) {{ {body} }} ");
        outcome_of(&format!("{declared}{verb}{PRELUDE}"), "")
    };
    for (part, bound, passed) in [
        ("own", "E1009", "E1011"),
        ("cell", "E1009", "E1011"),
        ("cell.v", "E1009", "E1011"),
        ("some", "E1009", "E1011"),
        ("note", "accepted", "accepted"),
    ] {
        let binding = format!("erg t = {read}.{part}; drop(p);");
        assert_eq!(generic(&binding), bound, "{binding}");
        let handed = format!("erg n = pass(t: dat {read}.{part}, p: dat p);");
        assert_eq!(generic(&handed), passed, "{handed}");
    }
    let observed = "drop(y); drop(p); erg t = sees[T](v: abs x).note; drop(x);";
    assert_eq!(generic(observed), "accepted", "{observed}");
}
