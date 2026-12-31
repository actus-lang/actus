//! Values that hold views, in programs that run on every back end, under
//! valgrind when it is installed: what a view observes is there, and holds
//! what it did, wherever the holder goes (ADR-0046 2.3, ADR-0146).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// Sixty programs that use views as a program of any kind does.
const PROGRAMS: &str = include_str!("fixtures/held_views/programs.act");

/// REQ-VIEW-0102, REQ-VIEW-0110, REQ-VIEW-0112
#[test]
fn the_programs_that_use_views_run() {
    let calls = PROGRAMS
        .lines()
        .filter_map(|line| line.strip_prefix("verb program_"))
        .map(|line| format!("program_{}(); ", &line[..2]))
        .collect::<String>();
    let source = format!("{PROGRAMS}\nverb main() -> Int {{ {calls} return 0; }}\n");
    assert_prints("views-in-use", &source, EXPECTED);
}

const EXPECTED: &str = "130 1 5 1 2 3 2 1 3 5 4 66 6 51 2 50 12 9 84 7 65 9 67 12 68 68 3 69 68 \
68 68 68 6 1 72 82 4 6 68 72 68 68 69 4 3 3 5 65 6 4 1 3 3 1 1 4 68 68 3 3 5 69 71 6 6 6 1 1 67 69 \
67 1 137 132 65 66 67";

const BUFFERS: &str = "
struct T { id: Int, erg b: Buffer, }
struct HB { abs b: Buffer, n: Int, }
struct Deep { erg h: HB, seen: Option[abs Buffer], n: Int, }
enum E { One(abs Buffer), Named { it: abs Buffer, n: Int, }, None, }
role R { verb own(abs self: Self) -> abs Buffer; }
perform R for T { verb own(abs self: T) -> abs Buffer { return ref self.b; } }
verb filled(erg n: Int) -> Buffer { erg b = Buffer[n]; for erg i in 0..n { b[i] = (i * 10) as u8; } return b; }
verb mkt(erg id: Int) -> T { return T { id: id, b: filled(n: 8), }; }
verb part(abs t: T) -> abs Buffer { return ref t.b; }
verb sl(abs b: Buffer, erg s: Int) -> abs Buffer { return raw_slice(buffer: abs b, start: s, length: 2); }
verb at(abs o: Option[abs Buffer]) -> Int { return case abs o { Option.Some(x) => (x[0] as Int) * 10 + buffer_length(buffer: abs x), Option.None => 0, }; }
verb atb(abs b: Buffer) -> Int { return (b[0] as Int) * 10 + buffer_length(buffer: abs b); }
verb over(erg a: Int) -> Int { erg x = Array[Int, 300](); for erg i in 0..300 { x[i] = a + i; } return x[a]; }
verb some(abs b: Buffer) -> Option[abs Buffer] { return Option[abs Buffer].Some(b); }
verb g1(abs t: T) -> Option[abs Buffer] { return Option[abs Buffer].Some(part(t: abs t)); }
verb g2(abs t: T) -> Option[abs Buffer] { return Option[abs Buffer].Some(own(self: abs t)); }
verb g3(abs t: T) -> HB { abs v = ref part(t: abs t); return HB { b: v, n: 1, }; }
verb g4(abs d: dynamic R) -> Option[abs Buffer] { return Option[abs Buffer].Some(own(self: abs d)); }
verb g5(abs b: Buffer) -> HB { return HB { b: raw_slice(buffer: abs b, start: 3, length: 4), n: 2, }; }
verb g6(abs b: Buffer) -> Result[abs Buffer, Int] { return Ok(sl(b: abs b, s: 2)); }
verb g7(abs b: Buffer) -> E { return E.Named(it: sl(b: abs b, s: 4), n: 3); }
verb g8(abs b: Buffer) -> Deep { return Deep { h: g5(b: abs b), seen: Option[abs Buffer].Some(sl(b: abs b, s: 1)), n: 5, }; }
verb g9(dat h: HB) -> HB { return HB { b: h.b, n: h.n + 1, }; }
verb try6(abs b: Buffer) -> Result[Int, Int] { abs x = ref g6(b: abs b)?; return Ok(atb(b: abs x)); }
verb try7(abs b: Buffer) -> Result[HB, Int] { return Ok(HB { b: g6(b: abs b)?, n: 6, }); }
verb of(abs e: E) -> Int { return case abs e { E.One(x) => atb(b: abs x), E.Named(it: x, n: n) => atb(b: abs x) + n, E.None => 0, }; }
verb step(ins h: HB) -> HB { h.n += 1; return HB { b: h.b, n: h.n, }; }
verb what(ins h: HB) -> Option[abs Buffer] { return Option[abs Buffer].Some(h.b); }
verb more(ins b: Buffer) -> Int { erg n = 0; { erg h = HB { b: b, n: 2, }; n = atb(b: abs h.b) + h.n; } append(handle: ins b, byte: 5u8); return n; }
struct Out { abs of: T, erg out: Buffer, n: Int, }
verb renew(abs p: Out) -> Out { return Out { of: p.of, out: Buffer[p.n + 1], n: p.n + 1, }; }
";

/// A view of a buffer that a value holds is the one that it was given, where the value goes.
///
/// REQ-CG-0045, REQ-CG-0021
#[test]
fn a_held_view_of_a_buffer_has_a_header_of_its_own() {
    for (label, body, expected) in [
        (
            "returned",
            "erg t = mkt(id: 1); erg a = g1(t: abs t); erg b = g2(t: abs t); erg c = g3(t: abs t); erg d = g4(d: abs t); \
             println(int: over(a: 4)); println(int: at(o: abs a) + at(o: abs b) + atb(b: abs c.b) + at(o: abs d));",
            "8 32",
        ),
        (
            "slice",
            "erg b = filled(n: 8); erg h = g5(b: abs b); erg k = g9(h: dat h); erg e = g7(b: abs b); erg d = g8(b: abs b); \
             println(int: over(a: 4)); println(int: atb(b: abs k.b) + k.n); println(int: of(e: abs e)); \
             println(int: atb(b: abs d.h.b) + d.h.n); println(int: at(o: abs d.seen) + d.n);",
            "8 307 405 306 107",
        ),
        (
            "turns",
            "erg b = filled(n: 8); erg all = Array[Option[abs Buffer], 4](); for erg i in 0..4 { abs w = ref sl(b: abs b, s: i); all[i] = some(b: abs w); } \
             println(int: over(a: 4)); for erg i in 0..4 { println(int: at(o: abs all[i])); }",
            "8 2 102 202 302",
        ),
        (
            "earlier-turn",
            "erg b = filled(n: 8); erg o = Option[abs Buffer].None; erg p = Option[abs Buffer].None; \
             for erg i in 0..3 { erg t = Option[abs Buffer].Some(sl(b: abs b, s: i)); if i == 0 { o = t; } else { p = t; } } \
             println(int: at(o: abs o)); println(int: at(o: abs p));",
            "2 202",
        ),
        (
            "tries",
            "erg b = filled(n: 8); erg r = try6(b: abs b); erg s = try7(b: abs b); println(int: over(a: 4)); \
             println(int: case abs r { Result.Ok(n) => n, Result.Err(_) => 0, }); \
             println(int: case abs s { Result.Ok(h) => atb(b: abs h.b) + h.n, Result.Err(_) => 0, });",
            "8 202 208",
        ),
        (
            "given-another",
            "erg b = filled(n: 8); erg h = g5(b: abs b); { abs v = ref h.b; println(int: atb(b: abs v)); } h = HB { b: sl(b: abs b, s: 6), n: 1, }; \
             println(int: atb(b: abs h.b)); h = g5(b: abs b); println(int: atb(b: abs h.b));",
            "304 602 304",
        ),
        (
            "lent",
            "erg b = filled(n: 8); { erg h = g5(b: abs b); erg one = step(h: ins h); erg two = step(h: ins h); erg o = what(h: ins h); println(int: over(a: 4)); \
             println(int: atb(b: abs one.b) + one.n); println(int: two.n * 10 + h.n); println(int: at(o: abs o)); } println(int: more(b: ins b)); println(int: atb(b: abs b));",
            "8 307 44 304 10 9",
        ),
        (
            "renewed",
            "erg t = mkt(id: 3); erg p = Out { of: t, out: Buffer[1], n: 1, }; for erg i in 0..3 { p = renew(p: abs p); } \
             println(int: p.n + p.of.id * 10 + buffer_length(buffer: abs p.out));",
            "38",
        ),
        (
            "patterns",
            "erg b = filled(n: 8); erg r = g6(b: abs b); erg o = case dat r { Result.Ok(x) => some(b: abs x), Result.Err(_) => Option[abs Buffer].None, }; \
             abs v = ref case abs o { Option.Some(x) => x, Option.None => b, }; println(int: over(a: 4)); println(int: atb(b: abs v)); \
             erg e = E.One(v); println(int: of(e: abs e));",
            "8 202 202",
        ),
    ] {
        let source = format!("{BUFFERS}\nverb main() -> Int {{ {body} return 0; }}\n");
        assert_prints(&format!("held-buffer-{label}"), &source, expected);
    }
}

const LARGE: &str = "
struct G { pad: Array[u8, 70000], n: Int, }
struct HG { abs g: G, k: Int, }
enum EG { One(abs G), Named { it: abs G, n: Int, }, None, }
verb mkg(erg n: Int) -> G { return G { pad: Array[u8, 70000](), n: n, }; }
verb of(abs o: Option[abs G]) -> Int { return case abs o { Option.Some(x) => x.n, Option.None => 0, }; }
verb on(abs e: EG) -> Int { return case abs e { EG.One(x) => x.n, EG.Named(it: x, n: n) => x.n + n, EG.None => 0, }; }
";

/// A value of 64 KiB or more that owns nothing and that only a view observes is in a block of
/// its own, which the body that makes it releases on every way out.
///
/// REQ-CLEAN-0093, REQ-VIEW-0098
#[test]
fn a_large_value_that_a_view_observes_is_no_block_that_is_left() {
    let literal = "G { pad: Array[u8, 70000](), n: i + 3, }";
    for (label, body, expected) in [
        ("field", format!("for erg i in 0..3 {{ erg h = HG {{ g: {literal}, k: i, }}; println(int: h.g.n + h.k); }}"), "3 5 7"),
        ("later", format!("erg i = 1; erg h = HG {{ g: {literal}, k: 2, }}; erg x = mkg(n: 9); println(int: h.g.n * 10 + x.n);"), "49"),
        ("option", format!("for erg i in 0..3 {{ erg o = Option[abs G].Some({literal}); println(int: of(o: abs o)); }}"), "3 4 5"),
        ("enum", format!("for erg i in 0..2 {{ erg e = EG.One({literal}); erg f = EG.Named(n: i, it: {literal}); println(int: on(e: abs e) * 10 + on(e: abs f)); }}"), "33 45"),
        ("conditional", format!("erg q = mkg(n: 8); for erg i in 0..3 {{ erg h = HG {{ g: if i == 1 {{ q }} else {{ {literal} }}, k: i, }}; println(int: h.g.n); }}"), "3 8 5"),
        ("call", "erg q = mkg(n: 8); for erg i in 0..3 { erg h = HG { g: if i == 1 { q } else { mkg(n: i) }, k: if i == 2 { 1 } else { 2 }, }; println(int: h.g.n + h.k); }".to_owned(), "2 10 3"),
    ] {
        let source = format!("{LARGE}\nverb main() -> Int {{ {body} return 0; }}\n");
        assert_prints(&format!("observed-large-{label}"), &source, expected);
    }
}

/// REQ-CLEAN-0093
#[test]
fn a_body_releases_the_blocks_that_its_views_observe_on_every_way_out() {
    let literal = "G { pad: Array[u8, 70000](), n: i, }";
    let held = format!("erg h = HG {{ g: {literal}, k: i, }};");
    for (label, verb, expected) in [
        ("return", format!("verb f(erg i: Int) -> Int {{ if i == 1 {{ return 1; }} {held} if i == 2 {{ return h.g.n; }} return h.k + 4; }}"), "1 2 7 8"),
        ("branch", format!("verb f(erg i: Int) -> Int {{ erg n = 0; if i > 2 {{ {held} n = h.g.n; if i == 4 {{ return n; }} }} return n + 5; }}"), "5 5 8 4"),
        ("outlives", format!("verb f(erg i: Int) -> Int {{ erg q = mkg(n: 9); erg h = HG {{ g: q, k: 1, }}; if i > 2 {{ h = HG {{ g: {literal}, k: 2, }}; }} erg x = mkg(n: 1); return h.g.n * 10 + x.n; }}"), "91 91 31 41"),
        ("turn", format!("verb f(erg a: Int) -> Int {{ erg n = 0; for erg i in 0..6 {{ if i == a {{ break; }} if i == 1 {{ continue; }} {held} n += h.g.n; if i == 3 {{ continue; }} if i == 4 {{ return n; }} n += 100; }} return n; }}"), "100 100 202 205"),
        ("loop", format!("verb f(erg a: Int) -> Int {{ erg i = 0; erg n = 0; loop {{ erg j = 0; loop {{ {held} j += 1; n += h.g.n; if j == 2 {{ break; }} }} i += 1; {held} if i > a {{ n += h.k; break; }} }} return n; }}").replace("i += 1; erg h", "i += 1; erg m").replace("n += h.k; break", "n += m.k; break"), "4 9 16 25"),
        ("arm", format!("verb f(erg i: Int) -> Int {{ erg r = if i < 3 {{ {held} h.g.n }} else {{ {held} return h.k + 1; }}; return r; }}"), "1 2 4 5"),
        ("try", format!("verb g(erg i: Int) -> Result[Int, Int] {{ {held} erg m = t(i: i)?; return Ok(h.g.n + m); }} verb t(erg i: Int) -> Result[Int, Int] {{ if i == 2 {{ return Err(70); }} return Ok(i); }} verb f(erg i: Int) -> Int {{ erg r = g(i: i); return case dat r {{ Result.Ok(n) => n, Result.Err(e) => e, }}; }}"), "2 70 6 8"),
        ("field", format!("struct HO {{ o: Option[abs G], k: Int, }} verb f(erg i: Int) -> Int {{ erg h = HO {{ o: Option[abs G].None, k: 1, }}; h.o = Option[abs G].Some({literal}); if i == 2 {{ h.o = Option[abs G].Some({literal}); }} return of(o: abs h.o); }}"), "1 2 3 4"),
        ("array", "struct HA { abs a: Array[u8, 70000], k: Int, } verb f(erg i: Int) -> Int { erg h = HA { a: Array[u8, 70000](), k: i, }; return h.k + h.a[9] as Int; }".to_owned(), "1 2 3 4"),
        ("chosen", "verb f(erg i: Int) -> Int { erg za = Array[u8, 70000](); erg h = HG { g: if i == 1 { G { pad: za, n: 3, } } else { G { pad: za, n: 4, } }, k: 1, }; return h.g.n; }".to_owned(), "3 4 4 4"),
        ("case", "verb f(erg i: Int) -> Int { erg za = Array[u8, 70000](); erg h = HG { g: case i { 1 => G { pad: za, n: 3, }, _ => G { pad: za, n: 4, }, }, k: 1, }; return h.g.n; }".to_owned(), "3 4 4 4"),
        ("kept", "verb f(erg i: Int) -> Int { erg za = Array[u8, 70000](); abs h = ref if i == 1 { G { pad: za, n: 3, } } else { G { pad: za, n: 4, } }; return h.n; }".to_owned(), "3 4 4 4"),
        ("named", "verb f(erg i: Int) -> Int { erg __nested_arg0 = mkg(n: i); erg h = HG { g: __nested_arg0, k: 1, }; return h.g.n + __nested_arg0.n; }".to_owned(), "2 4 6 8"),
    ] {
        let calls = "for erg a in 1..5 { println(int: f(a)); }";
        let source = format!("{LARGE}\n{verb}\nverb main() -> Int {{ {calls} return 0; }}\n");
        assert_prints(&format!("observed-way-{label}"), &source, expected);
    }
}

/// REQ-CLEAN-0093
#[test]
fn a_value_that_a_view_observes_needs_no_frame() {
    let nine = (0..9)
        .map(|n| format!("erg h{n} = HM {{ m: M {{ pad: Array[u8, 1000000](), n: {n}, }}, k: 1, }}; println(int: h{n}.m.n);"))
        .collect::<String>();
    for (label, body, expected) in [
        (
            "literal",
            "erg h = HB { b: B { pad: Array[u8, 10000000](), n: 5, }, k: 1, }; println(int: h.b.n);",
            "5",
        ),
        (
            "option",
            "erg o = Option[abs B].Some(B { pad: Array[u8, 10000000](), n: 5, }); println(int: case abs o { Option.Some(x) => x.n, Option.None => 0, });",
            "5",
        ),
        ("nine", nine.as_str(), "0 1 2 3 4 5 6 7 8"),
        ("calls", "println(int: deep(n: 200));", "20100"),
    ] {
        let source = format!(
            "struct B {{ pad: Array[u8, 10000000], n: Int, }} struct HB {{ abs b: B, k: Int, }}
             struct M {{ pad: Array[u8, 1000000], n: Int, }} struct HM {{ abs m: M, k: Int, }}
             struct S {{ pad: Array[u8, 100000], n: Int, }} struct HS {{ abs s: S, k: Int, }}
             verb deep(erg n: Int) -> Int {{ if n == 0 {{ return 0; }} erg h = HS {{ s: S {{ pad: Array[u8, 100000](), n: n, }}, k: 1, }}; return deep(n: n - 1) + h.s.n; }}
             verb main() -> Int {{ {body} return 0; }}\n"
        );
        assert_prints(&format!("observed-size-{label}"), &source, expected);
    }
}

/// A holder observes through a slot of a type parameter as through a slot written with `abs`: it
/// reads what the owner holds, of a buffer too, and releases nothing. A contract for the type that
/// owns its page does not run for the one that observes it.
/// REQ-VIEW-0124, REQ-CLEAN-0102
/// GitHub issue #382
#[test]
fn a_slot_of_a_type_parameter_observes() {
    let source = "
struct Page { b: Buffer, n: Int, }
struct Cell[T] { v: T, }
struct Nest[T] { c: Cell[T], }
struct Two[T] { v: T, erg b: Buffer, w: T, }
struct Kept[T] { v: T, }
perform Drop for Kept[Page] { verb drop(ins self: Kept[Page]) { println(int: 0 - self.v.n); } }
verb mk(erg n: Int) -> Page { return Page { b: Buffer[n], n: n, }; }
verb of(abs p: Page) -> Cell[abs Page] { return Cell[abs Page] { v: p, }; }
verb held[T](dat o: Option[T], abs seen: Page) -> Int { case dat o {
    Option.Some(v) => { erg n = Nest[T] { c: Cell[T] { v: v, }, }; return seen.n; },
    Option.None => { return 0; },
}; }
verb eat(dat p: Page) -> Int { return p.n; }
verb main() -> Int {
    erg p = mk(n: 5); erg q = mk(n: 6);
    if true { erg k = Kept[abs Page] { v: p, }; println(int: k.v.n); }
    if true { erg k = Kept[Page] { v: mk(n: 9), }; println(int: k.v.n); }
    erg t = Two[abs Page] { v: p, b: Buffer[3], w: if p.n > 5 { p } else { q }, };
    println(int: t.v.n * 10 + t.w.n); erg b = t.b; println(int: buffer_length(buffer: abs b) + t.w.n);
    println(int: of(p: abs p).v.n);
    println(int: held[abs Page](o: dat Option[abs Page].Some(p), seen: abs p));
    println(int: held[Page](o: dat Option[Page].Some(mk(n: 2)), seen: abs q));
    erg text = Buffer[4]; text[1] = 7u8;
    if true { erg c = Cell[abs Buffer] { v: text, }; println(int: (c.v[1] as Int) * 10 + buffer_length(buffer: abs c.v)); }
    append(handle: ins text, byte: 1u8); println(int: buffer_length(buffer: abs text));
    erg last = mk(n: 8);
    if true { erg c = Nest[abs Page] { c: Cell[abs Page] { v: last, }, }; println(int: c.c.v.n); }
    println(int: eat(p: dat last));
    return 0;
}
";
    assert_prints("observing-slots", source, "5 9 -9 56 9 5 5 6 74 5 8 8");
}
