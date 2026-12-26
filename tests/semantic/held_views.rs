//! What a holder of views holds on each path, and where views leave
//! (ADR-0046, REQ-VIEW-0110 to REQ-VIEW-0114). The accepted programs run in
//! `tests/held_views_native.rs`.
use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "
struct T { erg b: Buffer, n: Int, }
struct H { abs t: T, n: Int, }
struct P { erg t: T, seen: Option[abs T], n: Int, }
struct Lexer { abs src: Buffer, at: Int, }
enum E { A(T), C, }
verb mk(erg n: Int) -> T { return T { b: Buffer[n], n: n, }; }
verb see(abs t: T) -> Int { return t.n; }
verb end(dat t: T) { }
verb hd(abs t: T) -> H { return H { t: t, n: 1, }; }
verb some(abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }
verb seen(abs o: Option[abs T]) -> Int { return case abs o { Option.Some(x) => x.n, Option.None => 0, }; }
verb find(abs t: T) -> Result[abs T, Int] { if t.n > 8 { return Result[abs T, Int].Err(t.n); } return Result[abs T, Int].Ok(t); }
verb check(abs t: T) -> Result[Int, H] { if t.n > 8 { return Result[Int, H].Err(hd(t: abs t)); } return Result[Int, H].Ok(t.n); }
";

/// The code of the first error of `source` after the prelude, or `accepted`.
fn outcome(source: &str) -> String {
    let source = format!("{PRELUDE}{source} verb main() {{ }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "{errors:?} in {source}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{error:?} in {source}"));
    match analyze(&program) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => {
            let d = semantic_diagnostic(&error);
            eprintln!("{} {}", d.message(), &source[d.span().start..d.span().end]);
            d.code().to_owned()
        }
    }
}

fn assert_outcomes(programs: &[(&str, &str)]) {
    for (source, expected) in programs {
        assert_eq!(outcome(source), *expected, "{source}");
    }
}

/// [`assert_outcomes`] of the bodies of a verb that observes `a` and `o`, with `c` a number.
fn assert_bodies(returns: &str, bodies: &[(&str, &str)]) {
    for (body, expected) in bodies {
        let source =
            format!("verb f(abs a: T, abs o: Option[abs T], erg c: Int) -> {returns} {{ {body} }}");
        assert_eq!(outcome(&source), *expected, "{body}");
    }
}

/// The end of an owner acts on the views in it only where its own type has a drop contract: a
/// `Row[Int]` has one and a `Row[Bool]` has none.
///
/// REQ-VIEW-0105, REQ-CLEAN-0102
/// GitHub issue #375
#[test]
fn the_contract_of_another_instance_is_no_action_on_a_view() {
    let of = |argument: &str| {
        let row = format!("Row[{argument}]");
        format!(
            "struct Row[V] {{ abs of: T, }} \
             perform Drop for Row[Int] {{ verb drop(ins self: Row[Int]) {{ see(t: abs self.of); }} }} \
             verb f() {{ erg kept = Option[{row}].None; erg late = mk(n: 1); \
             kept = Option[{row}].Some({row} {{ of: late, }}); }}"
        )
    };
    assert_outcomes(&[(&of("Int"), "E1018"), (&of("Bool"), "accepted")]);
}

/// REQ-VIEW-0110
#[test]
fn a_holder_holds_what_any_branch_left_in_it() {
    let p = "erg p = mk(n: 1);";
    for (given, kept) in [("hd(t: abs p)", "hd(t: abs a)"), ("hd(t: abs a)", "hd(t: abs p)")] {
        assert_bodies(
            "H",
            &[
                (&format!("{p} erg h = {given}; if c == 1 {{ h = {kept}; }} return h;"), "E1018"),
                (
                    &format!(
                        "{p} erg h = {given}; if c == 1 {{ c = 2; }} else {{ h = {kept}; }} return h;"
                    ),
                    "E1018",
                ),
                (
                    &format!(
                        "{p} erg h = {given}; case c {{ 1 => {{ h = {kept}; }}, _ => {{ }}, }}; return h;"
                    ),
                    "E1018",
                ),
                (
                    &format!(
                        "{p} erg h = {given}; erg d = c == 1 && (if c == 1 {{ h = {kept}; true }} else {{ false }}); return h;"
                    ),
                    "E1018",
                ),
                (
                    &format!("{p} erg h = {given}; for erg i in 0..c {{ h = {kept}; }} return h;"),
                    "E1018",
                ),
            ],
        );
    }
    assert_bodies(
        "H",
        &[
            (&format!("{p} erg h = hd(t: abs p); h = hd(t: abs a); return h;"), "accepted"),
            (
                &format!(
                    "{p} erg h = hd(t: abs p); if c == 1 {{ h = hd(t: abs a); }} else {{ h = hd(t: abs a); }} return h;"
                ),
                "accepted",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs p); if c == 1 {{ return hd(t: abs a); }} h = hd(t: abs a); return h;"
                ),
                "accepted",
            ),
            (
                &format!("{p} erg h = hd(t: abs p); loop {{ h = hd(t: abs a); break; }} return h;"),
                "accepted",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs a); if c == 1 {{ h = hd(t: abs p); return hd(t: abs a); }} return h;"
                ),
                "accepted",
            ),
        ],
    );
}

/// REQ-VIEW-0110
#[test]
fn a_holder_holds_what_a_turn_before_left_in_it() {
    let p = "erg p = mk(n: 1);";
    assert_bodies(
        "H",
        &[
            (
                &format!(
                    "{p} erg h = hd(t: abs a); loop {{ if h.n == 2 {{ return h; }} h = hd(t: abs p); h.n = 2; }}"
                ),
                "E1018",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs a); erg g = hd(t: abs a); loop {{ if c == 3 {{ return g; }} g = h; h = hd(t: abs p); c += 1; }}"
                ),
                "E1018",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs a); loop {{ for erg i in 0..2 {{ if c == 3 {{ return h; }} }} h = hd(t: abs p); c += 1; }}"
                ),
                "E1018",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs a); loop {{ c += 1; if c == 2 {{ h = hd(t: abs p); continue; }} if c == 4 {{ break; }} h = hd(t: abs a); }} return h;"
                ),
                "E1018",
            ),
            (
                &format!(
                    "{p} erg h = hd(t: abs a); loop {{ c += 1; h = hd(t: abs p); if c > 4 {{ h = hd(t: abs a); break; }} }} return h;"
                ),
                "accepted",
            ),
        ],
    );
    assert_bodies(
        "Int",
        &[
            (
                "{ erg h = hd(t: abs a); for erg i in 0..2 { erg g = hd(t: abs h.t); c += g.n; h = hd(t: abs a); } } for erg i in 0..2 { c += i; } return c;",
                "E1011",
            ),
            (
                "{ erg h = hd(t: abs a); for erg i in 0..2 { { erg g = hd(t: abs h.t); c += g.n; } h = hd(t: abs a); } } for erg i in 0..2 { c += i; } return c;",
                "accepted",
            ),
            (
                "erg out = hd(t: abs a); { erg p = mk(n: 1); erg h = hd(t: abs a); for erg i in 0..3 { out = h; h = hd(t: abs p); } } return out.n;",
                "E1018",
            ),
            (
                "erg p = mk(n: 1); erg out = hd(t: abs a); { erg h = hd(t: abs a); for erg i in 0..3 { out = h; h = hd(t: abs p); } } p = mk(n: 2); return out.n;",
                "E1011",
            ),
            (
                "erg p = mk(n: 1); erg out = hd(t: abs a); { erg h = hd(t: abs a); for erg i in 0..3 { out = h; h = hd(t: abs p); } } return out.n + p.n;",
                "accepted",
            ),
        ],
    );
    assert_outcomes(&[
        (
            "verb f(ins p: P, abs a: T, erg c: Int) { erg o = Option[abs T].None; loop { if c == 1 { p.seen = o; break; } o = some(t: abs a); c = 1; } }",
            "E1018",
        ),
        (
            "verb f(abs a: T, erg c: Int) -> abs T { erg p = mk(n: 1); erg o = some(t: abs a); loop { case abs o { Option.Some(x) => { return x; }, Option.None => { }, }; o = some(t: abs p); } }",
            "E1066",
        ),
        (
            "verb f(abs a: T, erg c: Int) -> abs T { erg o = some(t: abs a); loop { case abs o { Option.Some(x) => { return x; }, Option.None => { }, }; o = some(t: abs a); } }",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0111
#[test]
fn the_error_of_a_try_leaves_the_verb() {
    assert_outcomes(&[
        (
            "verb f() -> Result[Int, H] { erg t = mk(n: 9); return Result[Int, H].Ok(check(t: abs t)?); }",
            "E1018",
        ),
        (
            "verb f() -> Result[Int, H] { erg t = mk(n: 9); erg n = check(t: abs t)?; return Result[Int, H].Ok(n); }",
            "E1018",
        ),
        (
            "verb f() -> Result[Int, H] { erg t = mk(n: 9); check(t: abs t)?; return Result[Int, H].Ok(1); }",
            "E1018",
        ),
        (
            "verb f(erg c: Int) -> Result[Int, H] { erg t = mk(n: 9); erg n = if c == 1 { check(t: abs t)? } else { 2 }; return Result[Int, H].Ok(n); }",
            "E1018",
        ),
        (
            "verb f(abs t: T) -> Result[Int, H] { erg n = check(t: abs t)?; return Result[Int, H].Ok(n); }",
            "accepted",
        ),
        (
            "verb f() -> Result[Int, Int] { erg t = mk(n: 9); abs y = ref find(t: abs t)?; return Result[Int, Int].Ok(y.n); }",
            "accepted",
        ),
        (
            "verb f() -> Result[Int, H] { erg t = mk(n: 9); erg r = check(t: abs t); return case abs r { Result.Ok(n) => Result[Int, H].Ok(n), Result.Err(_) => Result[Int, H].Ok(4), }; }",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0112, REQ-VIEW-0094
#[test]
fn the_payload_that_is_a_view_is_no_owner() {
    assert_outcomes(&[
        (
            "verb f(abs a: T) -> Int { erg r = find(t: abs a); case dat r { Result.Ok(y) => { end(t: dat y); }, Result.Err(_) => { }, }; return 0; }",
            "E1010",
        ),
        (
            "verb f(abs a: T) -> Int { erg r = find(t: abs a); case dat r { Result.Ok(y) => { erg z = y; }, Result.Err(_) => { }, }; return 0; }",
            "E1019",
        ),
        (
            "verb f(abs a: T) -> Result[Int, Int] { erg y = find(t: abs a)?; return Result[Int, Int].Ok(y.n); }",
            "E1019",
        ),
        (
            "verb f(abs a: T) -> Result[Int, Int] { abs y = ref find(t: abs a)?; return Result[Int, Int].Ok(see(t: abs y)); }",
            "accepted",
        ),
        (
            "verb f(abs a: T) -> Option[abs T] { erg r = find(t: abs a); return case dat r { Result.Ok(y) => Option[abs T].Some(y), Result.Err(_) => Option[abs T].None, }; }",
            "accepted",
        ),
        (
            "verb f() -> Option[abs T] { erg t = mk(n: 1); erg r = find(t: abs t); return case dat r { Result.Ok(y) => Option[abs T].Some(y), Result.Err(_) => Option[abs T].None, }; }",
            "E1018",
        ),
        (
            "verb f(abs a: T) -> Result[abs T, Int] { return Result[abs T, Int].Ok(find(t: abs a)?); }",
            "accepted",
        ),
        (
            "verb f() -> Result[abs T, Int] { erg t = mk(n: 1); return Result[abs T, Int].Ok(find(t: abs t)?); }",
            "E1018",
        ),
        (
            "verb f(abs a: T) -> Result[Int, Int] { erg h = H { t: find(t: abs a)?, n: 2, }; return Result[Int, Int].Ok(h.t.n); }",
            "accepted",
        ),
        (
            "verb f(abs o: Option[abs T]) -> Int { case abs o { Option.Some(x) => { erg h = H { t: x, n: 2, }; return h.t.n; }, _ => { return 0; }, }; }",
            "accepted",
        ),
    ]);
}

/// GitHub issue #374: a `?` that hands over a view is judged in every place that owns as the view
/// that a verb hands over without it.
/// REQ-VIEW-0112, REQ-VIEW-0059
#[test]
fn a_view_that_a_try_hands_over_is_assigned_to_no_owner() {
    let rejected = |statements: &str| {
        let verb = format!(
            "struct W {{ t: T, n: Int, }}
            verb lend[X](abs x: X) -> Result[abs X, Int] {{ return Result[abs X, Int].Ok(x); }}
            verb f(abs a: T, abs c: W, ins l: T, ins w: W, erg q: Bool) -> Result[Int, Int] {{ \
             erg o = mk(n: 2); erg p = W {{ t: mk(n: 3), n: 1, }}; {statements} return Ok(1); }}"
        );
        assert_eq!(outcome(&verb), "E1019", "{statements}");
    };
    for value in [
        "find(t: abs a)?",
        "(find(t: abs a)?)",
        "lend[T](x: abs a)?",
        "if q { find(t: abs a)? } else { mk(n: 4) }",
        "if q { mk(n: 4) } else { if q { find(t: abs a)? } else { mk(n: 5) } }",
    ] {
        for place in ["o", "p.t", "l", "w.t"] {
            rejected(&format!("{place} = {value};"));
        }
        rejected(&format!("erg k = o; o = {value};"));
        rejected(&format!("drop(o); o = {value};"));
        rejected(&format!("loop {{ o = {value}; break; }}"));
        rejected(&format!("erg s = Array[W, 2](); s[0].t = {value};"));
        rejected(&format!("erg s = Option[T].Some({value});"));
    }
    rejected("p = lend[W](x: abs c)?;");
    let generic =
        "verb lend[X](abs x: X) -> Result[abs X, Int] { return Result[abs X, Int].Ok(x); }
        verb f[X](abs a: X, erg o: X) -> Result[X, Int] { o = lend[X](x: abs a)?; return Ok(o); }";
    assert_eq!(outcome(generic), "E1019");
}

/// A `?` that hands over an owner or a number gives it to the place.
/// REQ-VIEW-0112
#[test]
fn an_owner_that_a_try_hands_over_is_assigned() {
    assert_outcomes(&[
        (
            "verb own(erg n: Int) -> Result[T, Int] { return Ok(mk(n: n)); }
            verb f(ins l: T) -> Result[Int, Int] { erg o = mk(n: 2); o = own(n: 3)?; l = own(n: 4)?; return Ok(o.n); }",
            "accepted",
        ),
        (
            "verb f(abs a: T) -> Result[Int, Int] { erg n = 1; n = find(t: abs a)?.n; return Ok(n); }",
            "accepted",
        ),
    ]);
}

/// REQ-VIEW-0094, REQ-VIEW-0113
#[test]
fn the_value_of_an_arm_is_judged_with_the_names_of_the_arm() {
    let arms = [
        "case abs e { E.A(t) => t, E.C => mk(n: 5), }",
        "case abs e { E.A(t) => { t; }, E.C => { mk(n: 5); }, }",
        "if c == 1 { abs x = ref p; x } else { mk(n: 5) }",
        "if c == 1 { abs x = ref p; x } else { erg x = mk(n: 5); x }",
        "if c == 1 { erg x = mk(n: 5); x } else { abs x = ref p; x }",
        "if c == 1 { case abs e { E.A(t) => t, E.C => mk(n: 5), } } else { mk(n: 5) }",
    ];
    for arm in arms {
        let verb = |body: &str| format!("verb f(abs e: E, dat p: T, erg c: Int) {{ {body} }}");
        for body in [
            format!("erg v = {arm};"),
            format!("erg v = mk(n: 3); v = {arm};"),
            format!("erg k = P {{ t: {arm}, seen: Option[abs T].None, n: 1, }};"),
        ] {
            assert_eq!(outcome(&verb(&body)), "E1019", "{body}");
        }
        let returned = format!("verb f(abs e: E, dat p: T, erg c: Int) -> T {{ return {arm}; }}");
        assert_eq!(outcome(&returned), "E1018", "{returned}");
    }
    assert_outcomes(&[
        (
            "verb f(dat e: E, dat p: T, erg c: Int) -> T { if c == 1 { abs x = ref p; c = x.n; } return case dat e { E.A(x) => x, E.C => mk(n: 5), }; }",
            "accepted",
        ),
        (
            "verb f(erg c: Int) -> Int { erg v = if c == 1 { erg x = mk(n: 4); x } else { erg x = mk(n: 5); x }; return v.n; }",
            "accepted",
        ),
        (
            "verb f(erg c: Int, abs a: T) -> Int { return seen(o: abs if c == 1 { erg l = mk(n: 1); some(t: abs l) } else { some(t: abs a) }); }",
            "E1018",
        ),
        (
            "verb f(erg c: Int, abs a: T) -> Int { erg n = (if c == 1 { erg l = mk(n: 1); hd(t: abs l) } else { hd(t: abs a) }).n; return n; }",
            "accepted",
        ),
        (
            "verb f(erg c: Int) { erg v = if c == 1 { erg x = 5; x } else { erg x = true; x }; }",
            "E1025",
        ),
    ]);
}

/// REQ-VIEW-0114, REQ-VIEW-0105
#[test]
fn a_holder_that_views_itself_stays_what_it_is() {
    let p = "erg p = P { t: mk(n: 1), seen: Option[abs T].None, n: 1, };";
    let verbs = "struct K { seen: Option[abs T], n: Int, } struct M { erg k: K, erg t: T, } \
        perform Drop for K { verb drop(ins self: K) { self.n = seen(o: abs self.seen); } } \
        verb again(abs p: P) -> P { return P { t: mk(n: 7), seen: some(t: abs p.t), n: 3, }; } \
        verb next(abs l: Lexer) -> Lexer { return Lexer { src: l.src, at: l.at + 1, }; } \
        verb make() -> M { return M { k: K { seen: Option[abs T].None, n: 1, }, t: mk(n: 2), }; }";
    for (body, expected) in [
        (format!("{p} p = again(p: abs p);"), "E1011"),
        (format!("{p} erg q = again(p: abs p); println(int: q.n);"), "accepted"),
        (format!("{p} {{ p.seen = some(t: abs p.t); }} p.t = mk(n: 9);"), "E1035"),
        (format!("{p} {{ p.seen = some(t: abs p.t); }} println(int: seen(o: abs p.seen));"), "accepted"),
        (
            "erg b = Buffer[3]; erg l = Lexer { src: b, at: 0, }; for erg i in 0..3 { l = next(l: abs l); }".to_owned(),
            "accepted",
        ),
        ("erg m = make(); m.k.seen = some(t: abs m.t);".to_owned(), "E1018"),
    ] {
        assert_eq!(outcome(&format!("{verbs} verb f() {{ {body} }}")), expected, "{body}");
    }
}

/// REQ-VIEW-0104
#[test]
fn a_lent_participant_goes_back_with_what_it_came_with() {
    let verbs = "struct Scan { src: abs T, last: Option[abs T], n: Int, } \
        struct Both { erg scan: Scan, other: Option[abs T], } struct Link { prev: Option[abs Link], n: Int, } \
        verb next(abs s: Scan) -> Scan { return Scan { src: s.src, last: Option[abs T].None, n: s.n + 1, }; } \
        verb keep(abs l: Link) -> Link { return Link { prev: Option[abs Link].None, n: l.n, }; } \
        verb renewed(abs p: P) -> P { return P { t: mk(n: 7), seen: Option[abs T].None, n: p.n, }; }"
        .replace("src: abs T", "abs src: T");
    for (verb, expected) in [
        (
            "ins s: Scan) { s = Scan { src: s.src, last: some(t: abs s.src), n: s.n + 1, }; }",
            "accepted",
        ),
        ("ins s: Scan) { s.last = some(t: abs s.src); }", "accepted"),
        ("ins s: Scan) { s.last = Option[abs T].Some(s.src); }", "accepted"),
        ("ins s: Scan) { s = next(s: abs s); }", "accepted"),
        ("ins s: Scan) { for erg i in 0..3 { s = next(s: abs s); } }", "accepted"),
        ("ins s: Scan) { erg kept = next(s: abs s); s = kept; }", "E1011"),
        ("ins b: Both) { b.other = some(t: abs b.scan.src); }", "accepted"),
        ("ins b: Both) { b.scan = next(s: abs b.scan); }", "accepted"),
        ("ins l: Link) { l = keep(l: abs l); }", "E1018"),
        ("ins p: P) { p = renewed(p: abs p); }", "E1018"),
        ("ins p: P) { p.seen = some(t: abs p.t); }", "E1018"),
        (
            "ins s: Scan, ins t: Scan) { s = Scan { src: t.src, last: Option[abs T].None, n: 1, }; }",
            "E1018",
        ),
        ("ins s: Scan, ins t: Scan) { s.last = some(t: abs t.src); }", "E1018"),
        (
            "ins s: Scan, abs t: T) { s.last = if s.n == 1 { some(t: abs s.src) } else { some(t: abs t) }; }",
            "E1018",
        ),
        ("ins s: Scan, dat t: Scan) { s = t; }", "E1018"),
    ] {
        assert_eq!(outcome(&format!("{verbs} verb f({verb}")), expected, "{verb}");
    }
}

/// A C function hands out a view of any bytes of what it observes, and so does a verb that calls it.
/// REQ-VIEW-0116
#[test]
fn a_foreign_verb_gives_a_view_of_any_place() {
    let verbs = "struct Line { b: Option[abs Buffer], t: Array[u8, 4], n: Int, } \
        struct Home { erg l: Line, n: Int, } struct Text { abs b: Buffer, n: Int, } \
        unsafe extern \"C\" verb bytes(abs s: Array[u8, 4]) -> abs Buffer; \
        unsafe extern \"C\" verb all(abs l: Line) -> abs Buffer; \
        verb given(abs s: Array[u8, 4]) -> abs Buffer { return ref bytes(s: abs s); } \
        verb held(abs s: Array[u8, 4]) -> Option[abs Buffer] { return Option[abs Buffer].Some(bytes(s: abs s)); } \
        verb own(abs l: Line) -> Option[abs Buffer] { return Option[abs Buffer].None; } \
        verb whole(abs l: Line) -> abs Buffer { return ref all(l: abs l); } \
        verb kept(abs l: Line) -> Option[abs Buffer] { return Option[abs Buffer].Some(whole(l: abs l)); } \
        role Shows { verb shown(abs self: Self) -> abs Buffer; } \
        perform Shows for Line { verb shown(abs self: Line) -> abs Buffer { return ref bytes(s: abs self.t); } } \
        verb line(dat b: Option[abs Buffer]) -> Line { return Line { b: b, t: Array[u8, 4](), n: 1, }; } \
        unsafe extern \"C\" verb any(abs l: Line) -> Option[abs Buffer]; \
        unsafe extern \"C\" verb pair(abs l: Line, abs m: Line) -> Option[abs Buffer]; \
        verb wo(abs l: Line) -> Option[abs Buffer] { return any(l: abs l); } ";
    let local = "erg l = line(b: dat Option[abs Buffer].None);";
    let home = "erg h = Home { l: line(b: dat Option[abs Buffer].None), n: 1, };";
    for (verb, expected) in [
        (
            "verb f(ins l: Line) { l.b = Option[abs Buffer].Some(bytes(s: abs l.t)); }".to_owned(),
            "E1018",
        ),
        (
            "verb f(ins l: Line) { l.b = Option[abs Buffer].Some(all(l: abs l)); }".to_owned(),
            "E1018",
        ),
        (
            "verb f(ins l: Line) { l.b = Option[abs Buffer].Some(given(s: abs l.t)); }".to_owned(),
            "E1018",
        ),
        ("verb f(ins l: Line) { l.b = held(s: abs l.t); }".to_owned(), "E1018"),
        ("verb f(ins l: Line) { l.b = own(l: abs l); }".to_owned(), "accepted"),
        (
            "verb f(ins l: Line) { l.b = Option[abs Buffer].Some(whole(l: abs l)); }".to_owned(),
            "E1018",
        ),
        ("verb f(ins l: Line) { l.b = kept(l: abs l); }".to_owned(), "E1018"),
        (
            "verb f(ins l: Line) { l.b = Option[abs Buffer].Some(shown(self: abs l)); }".to_owned(),
            "E1018",
        ),
        (format!("verb f() {{ {local} l = line(b: dat kept(l: abs l)); }}"), "E1011"),
        (format!("verb f() {{ {local} l = line(b: dat held(s: abs l.t)); }}"), "E1011"),
        (
            format!(
                "verb f() {{ {local} l = Line {{ b: Option[abs Buffer].Some(bytes(s: abs l.t)), t: Array[u8, 4](), n: 1, }}; }}"
            ),
            "E1011",
        ),
        (format!("verb f() {{ {local} l = line(b: dat own(l: abs l)); }}"), "accepted"),
        (format!("verb f() -> Line {{ {local} l.b = any(l: abs l); return l; }}"), "E1018"),
        (format!("verb f() -> Line {{ {local} l.b = wo(l: abs l); return l; }}"), "E1018"),
        (format!("verb f() -> Line {{ {local} l.b = kept(l: abs l); return l; }}"), "E1018"),
        (
            format!(
                "verb f() -> Line {{ {local} l.b = Option[abs Buffer].Some(shown(self: abs l)); return l; }}"
            ),
            "E1018",
        ),
        (
            format!(
                "verb f(abs m: Line) -> Line {{ {local} l.b = pair(l: abs l, m: abs m); return l; }}"
            ),
            "E1018",
        ),
        (format!("verb f() {{ {local} l.b = any(l: abs l); erg m = l; }}"), "E1011"),
        (format!("verb f() {{ {local} l.b = wo(l: abs l); l.n = 4; }}"), "E1035"),
        (format!("verb f() {{ {local} l.b = held(s: abs l.t); }}"), "accepted"),
        (format!("verb f() {{ {home} h.l = line(b: dat held(s: abs h.l.t)); }}"), "E1011"),
        (
            "verb f(abs s: Array[u8, 4]) -> Text { return Text { b: bytes(s: abs s), n: 1, }; }"
                .to_owned(),
            "accepted",
        ),
    ] {
        assert_eq!(outcome(&format!("{verbs} {verb}")), expected, "{verb}");
    }
}

/// A C function that gives no view hands none on, and a call takes the verb or the method that it
/// resolves to: the method of one type and of another are two.
/// REQ-VIEW-0116
#[test]
fn a_foreign_verb_without_a_view_tells_nothing() {
    let verbs = "struct Seed { n: Int, erg b: Buffer, } struct Plant { abs src: Seed, erg out: Buffer, } \
        struct Quiet { n: Int, } unsafe extern \"C\" verb getpid() -> Int; \
        unsafe extern \"C\" verb any(abs q: Quiet) -> abs Seed; \
        role Next { verb next(abs self: Self) -> Plant; verb other(abs self: Self) -> Plant; } \
        perform Next for Plant { \
        verb next(abs self: Plant) -> Plant { return Plant { src: self.src, out: Buffer[2], }; } \
        verb other(abs self: Plant) -> Plant { return next(self: abs self); } } \
        perform Next for Quiet { \
        verb next(abs self: Quiet) -> Plant { return Plant { src: any(q: abs self), out: Buffer[2], }; } \
        verb other(abs self: Quiet) -> Plant { return next(self: abs self); } } \
        verb made(erg n: Int) -> Quiet { return Quiet { n: n + getpid(), }; } \
        verb renewed(abs p: Plant) -> Plant { erg n = getpid(); erg q = made(n: n); if q.n == 0 { println(int: n); } \
        return Plant { src: p.src, out: Buffer[2], }; } \
        verb foreign(abs p: Plant, abs q: Quiet) -> Plant { \
        if getpid() == 0 { return other(self: abs q); } return other(self: abs p); } ";
    let start = "erg i = Seed { n: 1, b: Buffer[2], }; erg p = Plant { src: i, out: Buffer[1], }; \
        erg q = Quiet { n: 1, };";
    for (value, expected) in [
        ("renewed(p: abs p)", "accepted"),
        ("next(self: abs p)", "accepted"),
        ("other(self: abs p)", "accepted"),
        ("foreign(p: abs p, q: abs q)", "E1011"),
    ] {
        let turn = format!("verb turn() {{ {start} p = {value}; }}");
        assert_eq!(outcome(&format!("{verbs} {turn}")), expected, "{value}");
    }
}

/// REQ-VIEW-0114
#[test]
fn a_part_does_not_view_what_it_replaces() {
    let verbs = "struct Home { erg p: P, other: T, n: Int, } struct Deep { erg h: Home, } \
        role Renew { verb renewed(abs self: Self) -> P; } \
        perform Renew for P { verb renewed(abs self: P) -> P { return again(p: abs self); } } \
        verb again(abs p: P) -> P { return P { t: mk(n: 7), seen: some(t: abs p.t), n: 3, }; } \
        verb any[X](abs x: X) -> X { loop { } } \
        verb tried(abs p: P) -> Result[P, Int] { return Ok(again(p: abs p)); } \
        verb of(abs t: T) -> P { return P { t: mk(n: 7), seen: some(t: abs t), n: 3, }; } \
        verb first() -> P { return P { t: mk(n: 1), seen: Option[abs T].None, n: 1, }; } ";
    let home = "erg o = mk(n: 9); erg w = Home { p: first(), other: mk(n: 2), n: 1, };";
    let row = "erg o = mk(n: 9); erg a = Array[Option[P], 2](); a[0] = Option[P].Some(first());";
    let view = "Option[P].Some(P { t: mk(n: 3), seen: case abs a[0] { Option.Some(p) => some(t: abs p.t), Option.None => Option[abs T].None, }, n: 1, })";
    for (body, expected) in [
        (format!("{home} w.p = again(p: abs w.p);"), "E1011"),
        (format!("{home} w.p = renewed(self: abs w.p);"), "E1011"),
        (format!("{home} w.p = any(x: abs w.p);"), "E1011"),
        (format!("{home} w.p = of(t: abs w.p.t);"), "E1011"),
        (format!("{home} w.p = of(t: if w.n == 1 {{ w.p.t }} else {{ w.other }});"), "E1010"),
        (
            format!(
                "{home} w.p = P {{ t: mk(n: 3), seen: if w.n == 1 {{ some(t: abs w.p.t) }} else {{ some(t: abs w.other) }}, n: 1, }};"
            ),
            "E1011",
        ),
        (format!("{home} w.p = P {{ t: mk(n: 3), seen: some(t: abs w.p.t), n: 1, }};"), "E1011"),
        (format!("{home} w.p = if w.n == 1 {{ again(p: abs w.p) }} else {{ first() }};"), "E1011"),
        (format!("{home} for erg i in 0..2 {{ w.p = again(p: abs w.p); }}"), "E1011"),
        (format!("{home} erg d = Deep {{ h: w, }}; d.h.p = again(p: abs d.h.p);"), "E1011"),
        (format!("{row} a[0] = {view};"), "E1011"),
        (format!("{home} w.p = of(t: abs o);"), "accepted"),
        (
            format!("{home} w.p = of(t: abs w.other); println(int: seen(o: abs w.p.seen));"),
            "accepted",
        ),
        (
            format!("{home} w.p = P {{ t: mk(n: 3), seen: some(t: abs w.other), n: w.p.n, }};"),
            "accepted",
        ),
        (format!("{home} w.p = of(t: abs w.other); w.other = mk(n: 5);"), "E1035"),
        (
            format!(
                "{home} w.p = P {{ t: mk(n: w.p.n + 3), seen: some(t: abs w.other), n: w.p.t.n, }};"
            ),
            "accepted",
        ),
        (
            format!("{home} w.p = P {{ t: mk(n: w.p.n + 3), seen: some(t: abs w.p.t), n: 1, }};"),
            "E1011",
        ),
        (
            format!(
                "{home} w.p = P {{ t: mk(n: if w.n == 1 {{ w.p.n }} else {{ 2 }}), seen: some(t: abs w.other), n: 1, }};"
            ),
            "accepted",
        ),
        (format!("{home} w.p = first(); w.p = first();"), "accepted"),
        (format!("{home} w.p.seen = some(t: abs w.p.t); w.p.n = 1;"), "E1035"),
        (
            format!("{home} w.p.seen = some(t: abs w.other); println(int: seen(o: abs w.p.seen));"),
            "accepted",
        ),
        (format!("{home} w.n = again(p: abs w.p).n;"), "accepted"),
        (format!("{row} a[1] = Option[P].Some(of(t: abs o)); a[0] = Option[P].None;"), "accepted"),
    ] {
        assert_eq!(outcome(&format!("{verbs} verb f() {{ {body} }}")), expected, "{body}");
    }
    let tried = "verb f() -> Result[Int, Int] { erg w = Home { p: first(), other: mk(n: 2), n: 1, }; w.p = tried(p: abs w.p)?; return Ok(1); }";
    assert_eq!(outcome(&format!("{verbs} {tried}")), "E1011");
}

/// REQ-VIEW-0114
#[test]
fn a_holder_is_renewed_from_what_it_observes() {
    let holds = "struct Out { abs src: T, erg out: Buffer, n: Int, } \
        struct Own { abs src: Buffer, erg out: Buffer, n: Int, } \
        struct Deep { erg held: Out, other: Option[abs T], } \
        struct Kept { erg held: H, erg t: T, } \
        struct Pair[A, B] { abs seen: A, erg own: B, } \
        struct Wrap[A] { seen: Option[abs A], n: Int, } \
        verb out(abs p: Out) -> Out { return Out { src: p.src, out: Buffer[2], n: p.n + 1, }; } \
        verb again[X](abs x: X, abs y: X) -> X { loop { } } ";
    let program = |body: &str| format!("{holds} verb f(abs a: T, abs b: Buffer) {{ {body} }}");
    let out = "erg p = Out { src: a, out: Buffer[2], n: 1, };";
    for (body, expected) in [
        (format!("{out} p = out(p: abs p);"), "accepted"),
        (format!("{out} for erg i in 0..3 {{ p = out(p: abs p); }}"), "accepted"),
        (
            "erg p = Own { src: b, out: Buffer[2], n: 1, }; erg q = Own { src: b, out: Buffer[1], n: 1, }; p = again[Own](x: abs p, y: abs q);".to_owned(),
            "E1011",
        ),
        (
            format!("{out} erg d = Deep {{ held: p, other: Option[abs T].None, }}; d = again[Deep](x: abs d, y: abs d);"),
            "accepted",
        ),
        (
            "erg k = Kept { held: hd(t: abs a), t: mk(n: 1), }; k = again[Kept](x: abs k, y: abs k);".to_owned(),
            "E1011",
        ),
        (
            "erg w = Pair[T, Buffer] { seen: a, own: Buffer[1], }; w = again[Pair[T, Buffer]](x: abs w, y: abs w);".to_owned(),
            "accepted",
        ),
        (
            "erg w = Pair[Buffer, T] { seen: b, own: mk(n: 1), }; w = again[Pair[Buffer, T]](x: abs w, y: abs w);".to_owned(),
            "E1011",
        ),
        (
            "erg w = Wrap[T] { seen: some(t: abs a), n: 1, }; w = again[Wrap[T]](x: abs w, y: abs w);".to_owned(),
            "accepted",
        ),
    ] {
        assert_eq!(outcome(&program(&body)), expected, "{body}");
    }
    for (verb, expected) in [
        (
            "verb g[X](abs x: X) { erg w = Pair[X, Int] { seen: x, own: 1, }; w = again[Pair[X, Int]](x: abs w, y: abs w); }",
            "accepted",
        ),
        (
            "verb g[X](abs x: X) { erg w = Pair[X, Buffer] { seen: x, own: Buffer[1], }; w = again[Pair[X, Buffer]](x: abs w, y: abs w); }",
            "E1011",
        ),
        (
            "verb g[X](abs a: T, dat x: X) { erg w = Pair[T, X] { seen: a, own: x, }; w = again[Pair[T, X]](x: abs w, y: abs w); }",
            "E1011",
        ),
    ] {
        assert_eq!(outcome(&format!("{holds} {verb}")), expected, "{verb}");
    }
}

/// REQ-VIEW-0105
#[test]
fn the_contract_of_what_a_view_observes_is_not_run_by_the_holder() {
    let verbs = "struct D { id: Int, erg b: Buffer, } \
        perform Drop for D { verb drop(ins self: D) { self.id = 0; } } \
        struct Held { seen: Option[abs D], n: Int, } enum V { One(abs D), None, } \
        struct Guard { seen: Option[abs D], n: Int, } \
        perform Drop for Guard { verb drop(ins self: Guard) { self.n = 0; } } \
        verb opt(abs d: D) -> Option[abs D] { return Option[abs D].Some(d); } \
        verb d() -> D { return D { id: 1, b: Buffer[2], }; }";
    for (body, expected) in [
        ("erg o = Option[abs D].None; erg d = d(); o = opt(d: abs d);", "accepted"),
        ("erg o = V.None; erg d = d(); o = V.One(d);", "accepted"),
        ("erg a = Array[Option[abs D], 2](); erg d = d(); a[0] = opt(d: abs d);", "accepted"),
        (
            "erg h = Held { seen: Option[abs D].None, n: 1, }; erg d = d(); h.seen = opt(d: abs d);",
            "accepted",
        ),
        (
            "erg g = Guard { seen: Option[abs D].None, n: 1, }; erg d = d(); g.seen = opt(d: abs d);",
            "E1018",
        ),
    ] {
        assert_eq!(outcome(&format!("{verbs} verb f() {{ {body} }}")), expected, "{body}");
    }
}

/// REQ-VIEW-0102, REQ-VIEW-0110
#[test]
fn a_participant_that_was_handed_over_is_handed_back() {
    assert_outcomes(&[
        ("verb f(erg l: Lexer) -> Lexer { l.at += 1; return l; }", "accepted"),
        ("verb f(dat l: Lexer) -> Lexer { return l; }", "accepted"),
        ("verb f(dat l: Lexer) -> Lexer { return Lexer { src: l.src, at: 3, }; }", "accepted"),
        ("verb f(dat h: H) -> Option[abs T] { return some(t: abs h.t); }", "accepted"),
        ("verb f(dat p: P) -> H { return H { t: p.t, n: 1, }; }", "E1018"),
        ("verb f(dat p: P) -> Option[abs T] { return some(t: abs p.t); }", "E1018"),
        (
            "verb f(dat l: Lexer) -> Lexer { return l; } \
             verb g() -> Lexer { erg b = Buffer[2]; return f(l: dat Lexer { src: b, at: 0, }); }",
            "E1018",
        ),
        (
            "verb f(dat l: Lexer) -> Lexer { return l; } \
             verb g() { erg b = Buffer[2]; erg l = f(l: dat Lexer { src: b, at: 0, }); b = Buffer[3]; println(int: l.at); }",
            "E1011",
        ),
    ]);
}

/// A holder that is renewed holds no view of the value that it had, so it can be renewed again.
/// REQ-VIEW-0114
#[test]
fn a_holder_is_renewed_again_and_again() {
    let verbs = "struct Plan { abs of: T, erg out: Buffer, n: Int, } \
        verb next(abs p: Plan) -> Plan { return Plan { of: p.of, out: Buffer[2], n: p.n + 1, }; } \
        verb look(abs p: Plan) -> Int { return p.n; } ";
    let start = "erg t = mk(n: 1); erg p = Plan { of: t, out: Buffer[1], n: 1, };";
    for (body, expected) in [
        ("p = next(p: abs p); p = next(p: abs p); erg n = look(p: abs p);", "accepted"),
        ("for erg i in 0..9 { p = next(p: abs p); } p = next(p: abs p);", "accepted"),
        ("p = next(p: abs p); p.out = Buffer[3]; t = mk(n: 2);", "E1011"),
        ("p = next(p: abs p); end(t: dat t);", "E1011"),
    ] {
        let source = format!("{verbs} verb turn() {{ {start} {body} }}");
        assert_eq!(outcome(&source), expected, "{body}");
    }
}

/// A holder in a field follows the rule of a binding: renewed from itself, it
/// holds no view of a place of its owner, so it can be renewed again, also through `ins`.
/// REQ-VIEW-0114
#[test]
fn a_holder_in_a_part_is_renewed_again_and_again() {
    let verbs = "struct Plan { abs of: T, n: Int, } struct Wrap { erg q: Plan, n: Int, } \
        struct Both { erg q: Plan, erg t: T, } \
        verb next(abs p: Plan) -> Plan { return Plan { of: p.of, n: p.n + 1, }; } \
        verb renew(ins w: Wrap) { w.q = next(p: abs w.q); w.q = next(p: abs w.q); } ";
    let start = "erg t = mk(n: 1); erg w = Wrap { q: Plan { of: t, n: 1, }, n: 1, };";
    for (body, expected) in [
        ("w.q = next(p: abs w.q); w.q = next(p: abs w.q);", "accepted"),
        ("for erg i in 0..9 { w.q = next(p: abs w.q); }", "accepted"),
        ("renew(w: ins w); renew(w: ins w);", "accepted"),
        ("w.q = next(p: abs w.q); t = mk(n: 2);", "E1011"),
        (
            "erg b = Both { q: Plan { of: t, n: 1, }, t: mk(n: 3), }; \
             b.q = next(p: abs b.q); b.q = next(p: abs b.q);",
            "E1035",
        ),
    ] {
        let source = format!("{verbs} verb turn() {{ {start} {body} }}");
        assert_eq!(outcome(&source), expected, "{body}");
    }
}
