//! What a view observes, in the programs that the table of
//! `tests/view_table_native.rs` does not hold: views that leave the verb, the
//! loop or the scope, deep types, participants that were lent, drop contracts
//! and zeroed elements (ADR-0046 2.3).
use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "
struct T { erg b: Buffer, n: Int, }
struct Two { erg one: T, erg two: T, n: Int, }
struct H { abs t: T, n: Int, }
enum E { A(abs T), C, }
role Hold { verb hold(abs self: Self) -> H; verb seen(abs self: Self) -> abs T; }
perform Hold for T {
    verb hold(abs self: T) -> H { return H { t: self, n: 1, }; }
    verb seen(abs self: T) -> abs T { return self; }
}
verb mk(erg n: Int) -> T { return T { b: Buffer[n], n: n, }; }
verb two() -> Two { return Two { one: mk(n: 1), two: mk(n: 2), n: 3, }; }
verb see(abs t: T) -> Int { return t.n; }
verb change(ins t: T) { t = mk(n: 9); }
verb end(dat t: T) { }
verb some(abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }
verb held(abs t: T) -> E { return E.A(t); }
";

/// The code of the first error of `source` after the prelude, or `accepted`.
fn outcome(source: &str) -> String {
    let source = format!("{PRELUDE}{source}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "{errors:?} in {source}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{error:?} in {source}"));
    match analyze(&program) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => semantic_diagnostic(&error).code().to_owned(),
    }
}

fn assert_outcomes(programs: &[(&str, &str)]) {
    for (source, expected) in programs {
        let source = match source.starts_with("verb ") || source.starts_with("struct ") {
            true => format!("{source} verb main() {{ }}"),
            false => format!("verb main() {{ {source} }}"),
        };
        assert_eq!(outcome(&source), *expected, "{source}");
    }
}

/// REQ-VIEW-0102, REQ-VIEW-0013
#[test]
fn a_view_of_what_the_verb_owns_does_not_leave_it() {
    assert_outcomes(&[
        ("verb f() -> H { erg t = mk(n: 1); return hold(self: abs t); }", "E1018"),
        ("verb f() -> H { abs w = ref mk(n: 1); return H { t: w, n: 1, }; }", "E1018"),
        (
            "verb f() -> H { erg both = two(); abs w = ref both.one; return H { t: w, n: 1, }; }",
            "E1018",
        ),
        ("verb f() -> E { erg t = mk(n: 1); return held(t: abs t); }", "E1018"),
        ("verb f(dat h: H) -> Option[abs T] { return some(t: abs h.t); }", "accepted"),
        ("verb f(abs t: T) -> H { return hold(self: abs t); }", "accepted"),
        ("verb f(abs h: H) -> Option[abs T] { return some(t: abs h.t); }", "accepted"),
        ("verb f(abs t: T) -> abs T { return seen(self: abs t); }", "accepted"),
        (
            "verb f(abs t: T, erg c: Bool) -> abs T { return if c { seen(self: abs t) } else { t }; }",
            "accepted",
        ),
        ("verb f(dat t: T) -> abs T { return seen(self: abs t); }", "E1066"),
    ]);
}

/// REQ-VIEW-0102, REQ-VIEW-0024, REQ-VIEW-0023
#[test]
fn a_value_holds_no_view_of_what_ends_before_it() {
    assert_outcomes(&[
        ("erg h = E.C; { erg t = mk(n: 1); h = held(t: abs t); }", "E1018"),
        (
            "erg o = Option[abs T].None; { erg t = mk(n: 1); abs v = ref seen(self: abs t); o = some(t: abs v); }",
            "E1018",
        ),
        (
            "erg o = Option[abs T].None; erg n = 0; loop { erg t = mk(n: n); o = some(t: abs t); break; }",
            "E1018",
        ),
        (
            "erg o = Option[abs T].None; erg p = mk(n: 1); { erg t = mk(n: 1); o = Option[abs T].Some(if t.n == 1 { ref p } else { ref t }); }",
            "E1018",
        ),
        (
            "erg o = Option[abs T].None; erg p = mk(n: 1); { o = some(t: abs p); } println(int: case abs o { Option.Some(x) => x.n, Option.None => 0, });",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0102, REQ-VIEW-0026, REQ-VIEW-0109, REQ-VIEW-0094
#[test]
fn a_variable_of_a_case_that_observes_is_a_view_of_the_subject() {
    let subject = "erg e = Option[T].Some(mk(n: 3)); erg q = mk(n: 8);";
    let view = "abs z = ref case abs e { Option.Some(x) => x, Option.None => q, };";
    assert_outcomes(&[
        (&format!("{subject} {view} e = Option[T].None; println(int: see(t: abs z));"), "E1011"),
        (&format!("{subject} {view} q = mk(n: 4); println(int: see(t: abs z));"), "E1011"),
        (
            &format!(
                "{subject} {{ {view} println(int: see(t: abs z)); }} e = Option[T].None; q = mk(n: 4);"
            ),
            "accepted",
        ),
        (
            &format!(
                "{subject} erg o = Option[abs T].None; case abs e {{ Option.Some(x) => {{ o = some(t: abs x); }}, Option.None => {{ }}, }}; drop(e); println(int: case abs o {{ Option.Some(t) => t.n, Option.None => 0, }});"
            ),
            "E1009",
        ),
    ]);
}

/// REQ-VIEW-0103
#[test]
fn a_type_holds_a_view_at_any_depth() {
    let mut types = "struct S0 { abs t: T, }".to_owned();
    let mut value = "S0 { t: t, }".to_owned();
    for depth in 1..20 {
        types += &format!(" struct S{depth} {{ erg s: S{}, n: Int, }}", depth - 1);
        value = format!("S{depth} {{ s: {value}, n: 1, }}");
    }
    let make = format!("{types} verb make(abs t: T) -> S19 {{ return {value}; }}");
    let body = "erg t = mk(n: 1); erg s = make(t: abs t); t = mk(n: 2); println(int: s.n);";
    assert_eq!(outcome(&format!("{make} verb main() {{ {body} }}")), "E1011");
    let arrays = "struct A { erg all: Array[Option[Array[Option[H], 2]], 2], n: Int, } \
        verb make(abs t: T) -> A { erg a = A { all: Array[Option[Array[Option[H], 2]], 2](), n: 1, }; return a; }";
    let body = "erg t = mk(n: 1); erg s = make(t: abs t); t = mk(n: 2); println(int: s.n);";
    assert_eq!(outcome(&format!("{arrays} verb main() {{ {body} }}")), "E1011");
}

/// REQ-VIEW-0104
#[test]
fn a_participant_that_was_lent_takes_no_view_home() {
    assert_outcomes(&[
        ("verb f(ins o: Option[abs T], abs t: T) { o = some(t: abs t); }", "E1018"),
        ("verb f(ins o: Option[abs T]) { abs t = ref mk(n: 1); o = some(t: abs t); }", "E1018"),
        ("verb f(ins o: Option[H], dat h: H) { o = Option[H].Some(h); }", "E1018"),
        ("verb f(ins o: Array[Option[abs T], 2], abs t: T) { o[1] = some(t: abs t); }", "E1018"),
        ("verb f(ins o: Option[abs T]) { o = Option[abs T].None; }", "accepted"),
    ]);
}

/// REQ-VIEW-0105
#[test]
fn a_holder_whose_release_acts_holds_no_view_of_what_is_declared_after_it() {
    let keeper = "struct K { erg o: Option[abs T], n: Int, } \
        perform Drop for K { verb drop(ins self: K) { println(int: self.n); } }";
    let plain = "struct K { erg o: Option[abs T], n: Int, }";
    let late = "verb main() { erg k = K { o: Option[abs T].None, n: 1, }; erg t = mk(n: 1); k.o = some(t: abs t); }";
    let early = "verb main() { erg t = mk(n: 1); erg k = K { o: Option[abs T].None, n: 1, }; k.o = some(t: abs t); }";
    assert_eq!(outcome(&format!("{keeper} {late}")), "E1018");
    assert_eq!(outcome(&format!("{keeper} {early}")), "accepted");
    assert_eq!(outcome(&format!("{plain} {late}")), "accepted");
    let inside = "struct Out { erg k: K, n: Int, }";
    let late = "verb main() { erg o = Out { k: K { o: Option[abs T].None, n: 1, }, n: 1, }; erg t = mk(n: 1); o.k.o = some(t: abs t); }";
    assert_eq!(outcome(&format!("{keeper} {inside} {late}")), "E1018");
}

/// REQ-VIEW-0106
#[test]
fn a_participant_that_was_lent_is_observed_and_frozen_like_an_owner() {
    assert_outcomes(&[
        ("verb f(ins t: T) { abs v = ref t; println(int: see(t: abs v)); }", "accepted"),
        (
            "verb f(ins t: Two) { abs v = ref t.one; println(int: see(t: abs v)); t.two = mk(n: 4); }",
            "E1035",
        ),
        ("verb f(ins t: T) { abs v = ref t; t = mk(n: 4); println(int: see(t: abs v)); }", "E1011"),
        (
            "verb f(ins t: T) { abs v = ref t; change(t: ins t); println(int: see(t: abs v)); }",
            "E1016",
        ),
        (
            "verb f(ins t: T) { { abs v = ref t; println(int: see(t: abs v)); } change(t: ins t); }",
            "accepted",
        ),
        ("verb f(ins t: T) { erg h = H { t: t, n: 1, }; }", "accepted"),
        (
            "verb f(ins t: T) { { erg h = H { t: t, n: 1, }; println(int: h.t.n); } t = mk(n: 4); }",
            "accepted",
        ),
        ("verb f(ins t: T) { erg o = Option[abs T].Some(t); t = mk(n: 4); }", "E1011"),
        ("verb f(ins t: T) { erg h = H { t: t, n: 1, }; change(t: ins t); }", "E1016"),
        ("verb f(ins t: T) -> H { return H { t: t, n: 1, }; }", "E1018"),
        ("verb f(ins t: Two) -> H { return H { t: t.one, n: 1, }; }", "E1018"),
        ("verb f(ins h: H) -> H { return H { t: h.t, n: 2, }; }", "accepted"),
        ("verb f(ins h: H) -> H { return hold(self: abs h.t); }", "accepted"),
        ("verb f(ins h: H) -> Option[abs T] { return Option[abs T].Some(h.t); }", "accepted"),
        ("verb f(ins h: H) -> H { h.n += 1; return H { t: h.t, n: h.n, }; }", "accepted"),
        ("verb f(ins h: H) -> H { erg g = H { t: h.t, n: 1, }; h.n += 1; return g; }", "E1035"),
        ("verb f(ins h: H, abs t: T) { h = H { t: t, n: 1, }; }", "E1018"),
        ("verb f(ins t: T) -> abs T { return ref t; }", "E1066"),
    ]);
}

/// REQ-VIEW-0107
#[test]
fn a_view_that_a_turn_of_a_loop_leaves_outside_it_lives_on() {
    let start = "erg t = mk(n: 1); erg o = Option[abs T].None; erg n = 0;";
    let see = "n += case abs o { Option.Some(x) => x.n, Option.None => 0, };";
    let body = |body: &str, after: &str| {
        format!("verb main() {{ {start} loop {{ {body} }} {after} println(int: n); }}")
    };
    for (program, expected) in [
        (
            body(&format!("{see} change(t: ins t); o = some(t: abs t); if n > 3 {{ break; }}"), ""),
            "E1011",
        ),
        (
            body(&format!("{see} t = mk(n: 3); if n > 3 {{ break; }} o = some(t: abs t);"), ""),
            "E1011",
        ),
        (
            body(&format!("{see} if n > 3 {{ t = mk(n: 3); continue; }} o = some(t: abs t);"), ""),
            "E1011",
        ),
        (
            body(
                "n += 1; if n == 3 { o = some(t: abs t); break; }",
                &format!("t = mk(n: 4); {see}"),
            ),
            "E1011",
        ),
        (body("n += 1; if n == 3 { o = some(t: abs t); break; }", see), "accepted"),
        (body(&format!("{see} o = some(t: abs t); if n > 3 {{ break; }}"), ""), "accepted"),
        (body("change(t: ins t); n += 1; if n > 3 { break; }", "o = some(t: abs t);"), "accepted"),
    ] {
        assert_eq!(outcome(&program), expected, "{program}");
    }
}

/// REQ-VIEW-0108
#[test]
fn an_array_constructor_makes_no_views_of_nothing() {
    assert_outcomes(&[
        ("erg a = Array[H, 2]();", "E1166"),
        ("erg a = Array[E, 2]();", "E1166"),
        ("erg a = Array[Array[H, 2], 2]();", "E1166"),
        ("erg a = Array[Result[H, Int], 2]();", "E1166"),
        (
            "erg a = Array[Option[H], 2](); println(int: case abs a[1] { Option.Some(h) => h.n, Option.None => 0, });",
            "accepted",
        ),
        (
            "verb some_of[X]() -> Int { erg a = Array[X, 2](); return 2; } verb f() -> Int { return some_of[H](); }",
            "E1166",
        ),
        (
            "verb some_of[X]() -> Int { erg a = Array[X, 2](); return 2; } verb f() -> Int { return some_of[T](); }",
            "accepted",
        ),
    ]);
}

/// REQ-OWN-0096
#[test]
fn a_field_is_lent_when_another_one_has_left() {
    assert_outcomes(&[
        ("erg p = two(); erg one = p.one; change(t: ins p.two);", "accepted"),
        ("erg p = two(); erg one = p.one; change(t: ins p.one);", "E1005"),
        (
            "erg p = two(); abs v = ref p.one; change(t: ins p.two); println(int: see(t: abs v));",
            "E1016",
        ),
        (
            "erg p = two(); { abs v = ref p.one; println(int: see(t: abs v)); } change(t: ins p.two);",
            "accepted",
        ),
    ]);
}

/// An action of the language is given the places that a verb with the same roles is, whatever
/// another part of the owner has become.
///
/// REQ-OWN-0130, REQ-OWN-0096
/// GitHub issue #378
#[test]
fn an_action_of_the_language_takes_a_place_as_a_verb_does() {
    let declared = "struct Line { erg note: Buffer, erg text: Buffer, erg parts: Array[Buffer, 2], } \
        struct Sheet { erg line: Line, abs seen: Buffer, } \
        verb line() -> Line { return Line { note: Buffer[2], text: Buffer[3], \
        parts: Array[Buffer, 2](), }; } \
        verb eat(dat b: Buffer) -> Int { return 1; } \
        verb lent(ins b: Buffer) -> Int { return 1; } verb seen(abs b: Buffer) -> Int { return 1; } ";
    let start = "erg b = Buffer[1]; erg o = Sheet { line: line(), seen: b, };";
    let places = [
        ("o.line.text", ["accepted", "accepted"]),
        ("(o.line.text)", ["accepted", "accepted"]),
        ("o.line.parts[1]", ["accepted", "accepted"]),
        ("o.line.note", ["E1005", "E1005"]),
        ("o.seen", ["E1095", "accepted"]),
        ("b", ["E1016", "accepted"]),
    ];
    let lends = ["lent(b: ins PLACE)", "append(handle: ins PLACE, byte: 7u8)"];
    let reads = [
        "seen(b: abs PLACE)",
        "buffer_length(buffer: abs PLACE)",
        "crc32(buffer: abs PLACE, start: 0, end: 1)",
        "crc32_matches(buffer: abs PLACE, start: 0, end: 1, expected: 2)",
        "0); abs part = ref raw_slice(buffer: abs PLACE, start: 0, length: 1); \
         println(int: buffer_length(buffer: abs part)",
    ];
    for (place, [lent, read]) in places {
        for (action, expected) in lends
            .iter()
            .map(|action| (action, lent))
            .chain(reads.iter().map(|action| (action, read)))
        {
            let action = action.replace("PLACE", place);
            let body = format!(
                "{start} println(int: eat(b: dat o.line.note)); println(int: {action}); \
                 println(int: seen(b: abs o.seen));"
            );
            assert_eq!(
                outcome(&format!("{declared} verb main() {{ {body} }}")),
                expected,
                "{action}"
            );
        }
    }
}

/// REQ-VIEW-0115
#[test]
fn a_call_of_a_generic_verb_takes_the_views_that_it_hands_over_for_kept() {
    let verbs = "struct Held[X] { erg value: X, n: Int, } \
        verb wrap[X](dat v: X) -> Held[X] { return Held[X] { value: v, n: 4, }; } \
        verb put[X](ins h: Held[X], dat v: X) { h.value = v; } \
        verb end_of[X](dat v: X) -> Int { return 3; }";
    let start = "erg s = mk(n: 1); erg t = mk(n: 2);";
    let wrap = "erg h = wrap(v: dat H { t: s, n: 1, });";
    let put = "put(h: ins h, v: dat H { t: t, n: 2, });";
    let see = "println(int: see(t: abs h.value.t));";
    for (body, expected) in [
        (format!("{start} {wrap} {see} {put} {see}"), "accepted"),
        (format!("{start} {wrap} s = mk(n: 3); {see}"), "E1011"),
        (format!("{start} {wrap} {put} t = mk(n: 3); {see}"), "E1011"),
        (
            format!(
                "{start} {wrap} {{ erg u = mk(n: 4); put(h: ins h, v: dat H {{ t: u, n: 2, }}); }} {see}"
            ),
            "E1018",
        ),
        (
            format!("{start} println(int: end_of(v: dat H {{ t: s, n: 1, }})); s = mk(n: 3);"),
            "accepted",
        ),
    ] {
        assert_eq!(outcome(&format!("{verbs} verb main() {{ {body} }}")), expected, "{body}");
    }
    let lent = "verb f(ins h: Held[H], abs t: T) { put(h: ins h, v: dat H { t: t, n: 2, }); }";
    assert_eq!(outcome(&format!("{verbs} {lent} verb main() {{ }}")), "E1018");
}
