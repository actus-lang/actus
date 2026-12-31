//! A fresh owned value that a verb takes over belongs to nobody else, so its argument writes no
//! role (REQ-OWN-0038). An argument behind it that can leave the verb or the loop changes nothing
//! about that (REQ-OWN-0138 in ADR-0129).
use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "struct P { n: Int, } struct H { erg p: P, } enum Fault { Bad, } \
role Eat { verb eat(erg self: Self, erg m: Int) -> Int; } \
perform Eat for P { verb eat(erg self: P, erg m: Int) -> Int { return self.n + m; } } \
verb mk(erg n: Int) -> P { return P { n: n, }; } verb mkh() -> H { return H { p: mk(n: 1), }; } \
verb buffer() -> Buffer { return Buffer[2]; } \
struct D { p: P, erg b: Buffer, a: Array[P, 2], h: H, erg e: H, o: Option[Int], } \
verb mkd() -> D { return D { p: mk(n: 1), b: buffer(), a: Array[P, 2](), h: mkh(), e: mkh(), \
o: Option[Int].Some(1), }; } struct L { p: P, a: Array[P, 2], h: H, erg e: H, } \
verb mkl() -> L { return L { p: mk(n: 1), a: Array[P, 2](), h: mkh(), e: mkh(), }; } verb parts() -> Array[P, 2] { return Array[P, 2](); } \
verb ask(erg n: Int) -> Result[Int, Fault] { return Ok(n); } \
verb seen(abs p: P) -> abs P { return p; }";

/// The last arguments of a call: one that stays, and one for each way to leave.
const LAST: [&str; 6] = [
    "k",
    "if k > 5 { return Ok(9); } else { k }",
    "if k > 5 { ask(n: k)? } else { k }",
    "if k > 5 { break; } else { k }",
    "if k > 5 { k } else { continue; }",
    "case k { 7 => { return Ok(8); }, _ => 2, }",
];

/// Judges each of `forms`, a call or its argument, with every last argument; `expected` is the
/// outcome of all of them.
fn assert_alike(role: &str, call: &str, forms: &[(&str, &str)], expected: &str) {
    for (ty, form) in forms {
        for last in LAST {
            let call = call.replace('@', form).replace('#', last);
            let source = format!(
                "{DECLARED} verb take({role} r: {ty}, erg m: Int) -> Int {{ return m; }} \
                 verb take_last(erg l: Int, {role} r: {ty}, {role} s: {ty}, erg m: Int) -> Int \
                 {{ return l + m; }} verb same[X]({role} r: X, erg m: Int) -> Int {{ return m; }} \
                 verb plus(erg a: Int, erg b: Int) -> Int {{ return a + b; }} \
                 verb go(erg k: Int, abs v: P) -> Result[Int, Fault] {{ erg p = mk(n: 2); \
                 for erg i in 0..1 {{ erg r = {call}; return Ok(r); }} return Ok(p.n); }} \
                 verb main() {{ }}"
            );
            assert_outcome(&format!("{role} {ty}: {call}"), &source, expected);
        }
    }
}

const FRESH: [(&str, &str); 9] = [
    ("P", "P { n: 1, }"),
    ("P", "mk(n: 1)"),
    ("P", "(mk(n: 1))"),
    ("P", "mkh().p"),
    ("Buffer", "buffer()"),
    ("Option[Int]", "Option[Int].Some(3)"),
    ("Option[Buffer]", "Option[Buffer].Some(buffer())"),
    ("Result[Int, Fault]", "ask(n: 3)"),
    ("Array[P, 2]", "Array[P, 2]()"),
];

/// REQ-OWN-0138
/// GitHub issue #399
#[test]
fn a_fresh_owner_writes_no_role_before_an_argument_that_leaves() {
    for role in ["erg", "dat"] {
        for call in [
            "take(r: @, m: #)",
            "take_last(l: 1, r: @, s: @, m: #)",
            "same(r: @, m: #)",
            "plus(a: take(r: @, m: 1), b: #)",
            "plus(a: 1, b: take(r: @, m: #))",
        ] {
            assert_alike(role, call, &FRESH, "accepted");
        }
    }
    assert_alike("erg", "eat(self: @, m: #)", &FRESH[..4], "accepted");
}

/// What the program names keeps its rule, whatever follows it: an owner is handed over with its
/// role, and a view hands nothing over.
/// REQ-OWN-0138, REQ-OWN-0078, REQ-OWN-0040, REQ-OWN-0041
/// GitHub issue #399
#[test]
fn a_participant_that_the_program_names_writes_its_role() {
    let named = [("P", "p"), ("P", "if k > 1 { mk(n: 1) } else { mk(n: 2) }")];
    assert_alike("erg", "take(r: @, m: #)", &named, "E1016");
    assert_alike("erg", "take(r: erg @, m: #)", &[("P", "v"), ("P", "seen(p: abs p)")], "E1016");
    assert_alike("dat", "take(r: @, m: #)", &named[..1], "E1016");
    assert_alike("abs", "take(r: @, m: #)", &FRESH[..2], "E1016");
}

/// A buffer literal makes a new buffer that nobody holds, so a verb takes it over like the result
/// of a call, and an arm that makes one is judged like an arm with a call.
/// REQ-OWN-0038, REQ-OWN-0040
/// GitHub issue #406
#[test]
fn a_new_buffer_is_taken_over_like_the_result_of_a_call() {
    let made = [("Buffer", "Buffer[2]"), ("Buffer", "(Buffer[k])"), ("Buffer", "buffer()")];
    for role in ["erg", "dat"] {
        for call in ["take(r: @, m: #)", "take(r: ROLE @, m: #)", "same(r: @, m: #)"] {
            assert_alike(role, &call.replace("ROLE", role), &made, "accepted");
        }
        assert_alike(role, "take_last(l: 1, r: @, s: @, m: #)", &made, "accepted");
    }
    for role in ["abs", "ins"] {
        assert_alike(role, "take(r: @, m: #)", &made, "E1016");
    }
    let arms =
        ["Buffer[2]", "buffer()"].map(|arm| format!("if k > 1 {{ {arm} }} else {{ {arm} }}"));
    for arm in &arms {
        assert_alike("erg", "take(r: @, m: #)", &[("Buffer", arm)], "E1016");
        assert_alike("dat", "take(r: dat @, m: 1)", &[("Buffer", arm)], "E1010");
    }
}

/// A call observes a part of a new value where it lies, so the part is judged alike whether an
/// argument behind it leaves or not: a value field, an `erg` field and an element, at any depth.
/// What takes a value field out stays `E1010`.
/// REQ-OWN-0138, REQ-OWN-0084
/// GitHub issue #407
#[test]
fn a_part_of_a_new_value_is_observed_before_an_argument_that_leaves() {
    let parts = [
        ("P", "mkd().p"),
        ("P", "(mkd()).p"),
        ("P", "(mkd().p)"),
        ("Buffer", "mkd().b"),
        ("H", "mkd().h"),
        ("P", "mkd().h.p"),
        ("H", "mkd().e"),
        ("P", "mkd().e.p"),
        ("P", "mkd().a[1]"),
        ("P", "mkd().a[k - k]"),
        ("P", "parts()[1]"),
        ("Array[P, 2]", "mkd().a"),
        ("Option[Int]", "mkd().o"),
        (
            "P",
            "D { p: mk(n: 1), b: buffer(), a: parts(), h: mkh(), e: mkh(), o: Option[Int].None, }.p",
        ),
    ];
    for call in [
        "take(r: abs @, m: #)",
        "take_last(l: 1, r: abs @, s: abs @, m: #)",
        "same(r: abs @, m: #)",
        "plus(a: 1, b: take(r: abs @, m: #))",
    ] {
        assert_alike("abs", call, &parts, "accepted");
    }
    assert_alike("erg", "take(r: @, m: #)", &parts[..1], "E1010");
}

/// A call that gives a view observes no value that nobody holds, whether an argument behind the
/// value leaves or not: the whole value, a part of it at any depth, and the buffer of `raw_slice`.
/// The view of a value that the program holds is accepted, and so is the call that gives no view.
/// REQ-OWN-0105, REQ-OWN-0138
/// GitHub issue #412
#[test]
fn a_view_of_a_new_value_is_rejected_before_an_argument_that_leaves() {
    let values = [
        ("mk(n: 1)", "E1016"),
        ("P { n: 1, }", "E1016"),
        ("mkh().p", "E1016"),
        ("mkd().p", "E1016"),
        ("mkd().h.p", "E1016"),
        ("mkd().a[1]", "E1016"),
        ("parts()[k - k]", "E1016"),
        ("own", "accepted"),
        ("held.h.p", "accepted"),
    ];
    let mut calls = Vec::new();
    for (value, expected) in values {
        for call in [
            "abs s = ref first(p: abs @, m: #); erg r = s.n;",
            "erg r = first(p: abs @, m: #).n;",
            "erg r = middle(m: 1, p: abs @, l: #).n;",
            "erg s = hold(p: abs @, m: #); erg r = s.p.n;",
            "erg r = watch(self: abs @, m: #).n;",
        ] {
            calls.push((call.replace('@', value), expected));
        }
        calls.push((format!("erg r = tell(p: abs {value}, m: #);"), "accepted"));
    }
    for (buffer, expected) in [
        ("buffer()", "E1016"),
        ("Buffer[2]", "E1016"),
        ("mkd().b", "E1016"),
        ("held.b", "accepted"),
    ] {
        let slice = "abs s = ref raw_slice(buffer: abs @, start: 0, length: #); \
                     erg r = buffer_length(buffer: abs s);";
        calls.push((slice.replace('@', buffer), expected));
    }
    for (call, expected) in calls {
        for last in LAST {
            let call = call.replace('#', last);
            let source = format!(
                "{DECLARED} struct V {{ abs p: P, }} role See {{ verb watch(abs self: Self, \
                 erg m: Int) -> abs P; }} perform See for P {{ verb watch(abs self: P, erg m: Int) \
                 -> abs P {{ return self; }} }} \
                 verb first(abs p: P, erg m: Int) -> abs P {{ return p; }} \
                 verb middle(erg m: Int, abs p: P, erg l: Int) -> abs P {{ return p; }} \
                 verb hold(abs p: P, erg m: Int) -> V {{ return V {{ p: p, }}; }} \
                 verb tell(abs p: P, erg m: Int) -> Int {{ return p.n + m; }} \
                 verb go(erg k: Int) -> Result[Int, Fault] {{ erg own = mk(n: 2); \
                 erg held = mkd(); for erg i in 0..1 {{ {call} return Ok(r); }} return Ok(1); }} \
                 verb main() {{ }}"
            );
            assert_outcome(&call, &source, expected);
        }
    }
}

/// A field and a payload that observe judge their value alike, whether a part behind it leaves or
/// not: a part of a new value lies in the whole value, which the statement ends, and a new owner
/// of a resource belongs to nobody.
/// REQ-OWN-0138, REQ-VIEW-0098, REQ-VIEW-0127
/// GitHub issue #413
#[test]
fn a_field_that_observes_a_new_value_is_judged_before_a_part_that_leaves() {
    let values = [
        ("P", "mkl().p", "accepted"),
        ("P", "ref mkl().p", "accepted"),
        ("P", "(mkl()).h.p", "accepted"),
        ("P", "mkl().a[k - k]", "accepted"),
        ("P", "parts()[1]", "accepted"),
        ("P", "if k > 2 { mkl().p } else { own }", "accepted"),
        ("P", "mkd().p", "E1160"),
        ("P", "ref mkd().p", "E1160"),
        ("P", "(mkd()).h.p", "E1160"),
        ("P", "mkd().a[k - k]", "E1160"),
        ("P", "if k > 2 { mkd().p } else { own }", "E1160"),
        ("P", "own", "accepted"),
        ("Buffer", "held.b", "accepted"),
        ("Buffer", "buffer()", "E1160"),
        ("Buffer", "Buffer[2]", "E1160"),
        ("Buffer", "mkd().b", "E1160"),
        ("Buffer", "if k > 2 { buffer() } else { buffer() }", "E1160"),
        ("D", "mkd()", "E1160"),
    ];
    let literals = [
        "V[@] { p: #, m: *, }.m",
        "W[@] { v: V[@] { p: #, m: 1, }, m: *, }.m",
        "W[@] { v: V[@] { p: #, m: *, }, m: 1, }.v.m",
        "read(o: abs O[@].Seen(#, *))",
        "read(o: abs O[@].Held(V[@] { p: #, m: 2, }, *))",
    ];
    for (ty, value, expected) in values {
        for (literal, last) in literals.iter().flat_map(|form| LAST.map(|last| (form, last))) {
            for last in [last, "ask(n: k)?"] {
                let literal = literal.replace('@', ty).replace('#', value).replace('*', last);
                if literal.starts_with("read") && last.starts_with("ask") {
                    continue;
                }
                let source = format!(
                    "{DECLARED} struct V[T] {{ abs p: T, m: Int, }} \
                     struct W[T] {{ v: V[T], m: Int, }} \
                     enum O[T] {{ Seen(abs T, Int), Held(V[T], Int), }} \
                     verb read[T](abs o: O[T]) -> Int {{ return 1; }} \
                     verb go(erg k: Int) -> Result[Int, Fault] {{ erg own = mk(n: 2); \
                     erg held = mkd(); for erg i in 0..1 {{ erg r = {literal}; return Ok(r); }} \
                     return Ok(1); }} verb main() {{ }}"
                );
                assert_outcome(&literal, &source, expected);
            }
        }
    }
}

/// An index observes its array, so the value that the array is a part of is judged alike whether
/// the index leaves or not: what reads the element, and what cannot take it or outlive it.
/// REQ-OWN-0138, REQ-CLEAN-0090, REQ-VIEW-0127
/// GitHub issue #414
#[test]
fn a_part_of_a_new_value_is_judged_before_an_index_that_leaves() {
    let uses = [
        ("erg r = @.p.n;", "accepted"),
        ("erg r = 1 + @.h.p.n;", "accepted"),
        ("erg r = tell(p: abs @.e.p, m: 1);", "accepted"),
        ("erg r = tell(p: abs @.p, m: 1);", "accepted"),
        ("abs v = ref @.p; erg r = v.n;", "E1010"),
        ("erg v = V { p: @.p, }; erg r = v.p.n;", "E1160"),
        ("@; erg r = 1;", "accepted"),
        ("abs v = ref @; erg r = v.p.n;", "E1010"),
        ("abs v = ref @.b; erg r = 1;", "E1010"),
        ("erg v = @.p; erg r = v.n;", "E1010"),
        ("erg v = @.b; erg r = 1;", "E1010"),
        ("abs v = ref seen(p: abs @.p); erg r = v.n;", "E1016"),
        ("erg r = K { b: @.b, m: 1, }.m;", "E1160"),
    ];
    let rows = [
        "shelf().rows[*]",
        "shelf().kept[*]",
        "rows()[*]",
        "rooms()[*].rows[1]",
        "own[*]",
        "lines()[*]",
    ];
    for (used, expected) in uses {
        for (row, last) in rows.iter().flat_map(|row| LAST.map(|last| (row, last))) {
            let expected = match *row {
                // A view of what the program holds is accepted, and a value still stays in it.
                "own[*]" if !used.starts_with("erg v = @") => "accepted",
                // The end of a value that owns nothing does nothing, so its part is observed.
                "lines()[*]" if used.contains("@.b") => continue,
                "lines()[*]"
                    if ["ref @.p;", "ref @;", "{ p: @.p"].map(|u| used.contains(u))
                        != [false; 3] =>
                {
                    "accepted"
                }
                _ => expected,
            };
            let call = used.replace('@', row).replace('*', last);
            let source = format!(
                "{DECLARED} struct V {{ abs p: P, }} struct K {{ abs b: Buffer, m: Int, }} \
                 struct Shelf {{ rows: Array[D, 2], erg kept: Array[D, 2], }} \
                 verb rows() -> Array[D, 2] {{ erg r = Array[D, 2](); r[0] = mkd(); return r; }} \
                 verb lines() -> Array[L, 2] {{ erg r = Array[L, 2](); r[0] = mkl(); return r; }} \
                 verb shelf() -> Shelf {{ return Shelf {{ rows: rows(), kept: rows(), }}; }} \
                 verb rooms() -> Array[Shelf, 2] {{ erg r = Array[Shelf, 2](); r[0] = shelf(); \
                 return r; }} verb tell(abs p: P, erg m: Int) -> Int {{ return p.n + m; }} \
                 verb go(erg k: Int) -> Result[Int, Fault] {{ erg own = rows(); \
                 for erg i in 0..1 {{ {call} return Ok(r); }} return Ok(1); }} verb main() {{ }}"
            );
            assert_outcome(&call, &source, expected);
        }
    }
}
