//! A value that nothing holds takes part as `abs`: the verb that writes the call owns it, and it
//! ends after the call (ADR-0129).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, check_error};

/// REQ-OWN-0105, REQ-CLEAN-0040
#[test]
fn a_fresh_value_ends_after_the_call_that_observes_it() {
    let source = r#"
struct Page { erg bytes: Buffer, n: Int, }
struct Plain { pad: Array[u8, 70000], n: Int, }
struct Row { w: Int, h: Int, }
enum Shape { Dot(Int), Held(Page), }
role Area { verb area(abs self: Self) -> Int; }
perform Drop for Page { verb drop(ins self: Page) { println(int: 0 - self.n); } }
perform Area for Page { verb area(abs self: Page) -> Int { return self.n * 10; } }
verb page(erg n: Int) -> Page { return Page { bytes: Buffer[8], n: n, }; }
verb plain(erg n: Int) -> Plain { return Plain { pad: Array[u8, 70000](), n: n, }; }
verb look(abs p: Page) -> Int { return p.n; }
verb seen(abs p: Plain) -> Int { return p.n; }
verb size(abs r: Row) -> Int { return r.w * r.h; }
verb length(abs b: Buffer) -> Int { return buffer_length(buffer: abs b) as Int; }
verb show(abs p: Page) { println(int: p.n); }
verb two(abs l: Page, abs r: Page) -> Int { return l.n * 100 + r.n; }
verb kind(abs s: Shape) -> Int { return case abs s { Shape.Dot(n) => n, Shape.Held(p) => 100 + p.n, }; }
verb any[T](abs v: T) -> Int { return 7; }
verb bound[T: Area](abs v: T) -> Int { return area(self: abs v); }
verb ask(abs a: dynamic Area) -> Int { return area(self: abs a); }
verb next(abs p: Page) -> Page { return page(n: p.n + 1); }
verb fill(ins n: Int, abs p: Page) { n = p.n; }
verb give(abs p: Page, dat q: Page) -> Int { return p.n + q.n; }
verb rows(abs r: Array[Int, 3]) -> Int { return r[0] + r[2]; }
verb check(erg n: Int) -> Result[Int, Int] { if n > 5 { return Result[Int, Int].Err(n); } return Result[Int, Int].Ok(n); }
verb with(abs p: Page, erg n: Int) -> Int { return p.n * n; }
verb early(erg n: Int) -> Result[Int, Int] {
    erg k = with(p: abs page(n: 40 + n), n: if n > 5 { return Result[Int, Int].Err(n); } else { n });
    return Result[Int, Int].Ok(k + look(p: abs page(n: 30)));
}
verb got(erg n: Int) -> Int { erg r = early(n: n); return case dat r { Result.Ok(v) => v, Result.Err(e) => 0 - e, }; }
verb main() -> Int {
    println(int: look(p: abs page(n: 1)));
    show(p: abs page(n: 2));
    look(p: abs page(n: 3));
    println(int: two(l: abs page(n: 4), r: abs page(n: 5)));
    println(int: size(r: abs Row { w: 2, h: 3, }));
    println(int: length(b: abs Buffer[9]));
    println(int: kind(s: abs Shape.Held(page(n: 6))));
    println(int: kind(s: abs Shape.Dot(6)));
    println(int: any(v: abs page(n: 7)));
    println(int: bound(v: abs page(n: 8)));
    println(int: ask(a: abs page(n: 9)));
    println(int: area(self: abs page(n: 10)));
    println(int: look(p: abs next(p: abs page(n: 11))));
    erg x = 0;
    fill(n: ins x, p: abs page(n: 13));
    println(int: x);
    println(int: give(p: abs page(n: 14), q: dat page(n: 15)));
    println(int: rows(r: abs Array[Int, 3]()));
    println(int: seen(p: abs plain(n: 16)));
    for erg i in 0..2 { if look(p: abs page(n: 17 + i)) == 18 && look(p: abs page(n: 20)) > 1 { show(p: abs page(n: 19)); break; } }
    println(int: got(n: 3)); println(int: got(n: 6));
    erg o = Option[Int].Some(look(p: abs page(n: 21))); println(int: case abs o { Option.Some(v) => v, _ => 0, });
    println(int: case look(p: abs page(n: 22)) { 22 => 1, _ => 2, });
    erg y = if x > 2 { look(p: abs page(n: 23)) } else { 0 };
    println(int: y); return 0;
}
"#;
    let expected = "-1 1 2 -2 -3 -5 -4 405 6 9 -6 106 6 -7 7 -8 80 -9 90 -10 100 -11 -12 12 -13 13 \
                    -15 -14 29 0 16 -17 -18 -20 19 -19 -30 -43 159 -46 -6 -21 21 -22 1 -23 23";
    assert_prints("observed", source, expected);
}

/// Values of 64 KiB and more, values that hold a view, and a field that is read out of a value.
///
/// REQ-OWN-0105, REQ-CLEAN-0090, REQ-CLEAN-0093
#[test]
fn a_large_value_and_a_holder_of_a_view_are_observed() {
    let source = r#"
struct Page { erg bytes: Buffer, n: Int, }
struct Seen { abs it: Buffer, n: Int, }
struct Big { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
perform Drop for Big { verb drop(ins self: Big) { println(int: 0 - self.n); } }
verb page(erg n: Int) -> Page { return Page { bytes: Buffer[8], n: n, }; }
verb big(erg n: Int) -> Big { return Big { pad: Array[u8, 70000](), b: Buffer[3], n: n, }; }
verb look(abs p: Page) -> Int { return p.n; }
verb peek(abs b: Big) -> Int { return b.n; }
verb obs(abs s: Seen) -> Int { return s.n + buffer_length(buffer: abs s.it) as Int; }
verb opt(abs o: Option[Page]) -> Int { return case abs o { Option.Some(p) => p.n, Option.None => 0, }; }
verb wide(abs l: Array[u8, 70000]) -> Int { return l[7] as Int; }
verb name(abs s: String) -> Int { return 3; }
struct Two { erg a: Page, erg b: Page, }
verb two() -> Two { return Two { a: page(n: 1), b: page(n: 2), }; }
verb main() -> Int {
    erg b = Buffer[5];
    println(int: obs(s: abs Seen { it: ref b, n: 1, }));
    println(int: peek(b: abs big(n: 4)) + peek(b: abs big(n: 5)));
    peek(b: abs big(n: 6));
    println(int: opt(o: abs Option[Page].Some(page(n: 3))));
    println(int: wide(l: abs Array[u8, 70000]()));
    println(int: look(p: abs two().b));
    println(int: name(s: "x"));
    println(int: peek(b: abs Big { pad: Array[u8, 70000](), b: Buffer[1], n: 9, }));
    erg k = 0;
    for erg i in 0..3 { if i == 1 { continue; } k += peek(b: abs big(n: 10 + i)); }
    println(int: k);
    return 0;
}
"#;
    assert_prints("observed-large", source, "6 -4 -5 9 -6 3 0 2 3 -9 9 -10 -12 22");
}

/// A comparison reads its operands: a value that has no name ends after it, once, the last one
/// first, in a condition, on the path of `&&` and `||` that is taken, beside a `?` and in an arm.
///
/// GitHub issue #347: such a value never ended.
/// REQ-CLEAN-0101
#[test]
fn a_value_without_a_name_ends_after_the_comparison_that_reads_it() {
    let source = r#"
enum C { Red, Green, }
struct W { erg c: C, erg n: Int, }
perform Drop for C { verb drop(ins self: C) { println(int: 7); } }
verb g(erg k: Int) -> C { println(int: 100 + k); if k == 1 { return C.Red; } return C.Green; }
verb w(erg k: Int) -> W { return W { c: g(k: k), n: k, }; }
verb q(erg k: Int) -> Result[Int, Int] { if k == 0 { return Result[Int, Int].Err(5); } return Result[Int, Int].Ok(k); }
verb beside(erg k: Int) -> Result[Int, Int] {
    erg m = C.Red;
    erg b = (m == g(k: 1)) == (q(k: k)? == 1);
    println(bool: b);
    return Result[Int, Int].Ok(1);
}
verb got(erg k: Int) -> Int { erg r = beside(k: k); return case dat r { Result.Ok(v) => v, Result.Err(e) => e, }; }
verb operands(abs m: C) {
    println(bool: m == g(k: 1));
    println(bool: g(k: 1) != g(k: 2));
    println(bool: m == C.Red);
    println(bool: m == ref g(k: 3));
    println(bool: w(k: 1).c == m);
    println(bool: m == if g(k: 4) == m { g(k: 5) } else { g(k: 1) });
}
verb main() -> Int {
    erg m = C.Red;
    operands(m: abs m);
    println(int: 200);
    if m == g(k: 2) && g(k: 1) == m { println(int: 0); } else if g(k: 2) == m || m == g(k: 1) { println(int: 1); }
    loop { if g(k: 1) == m { break; } }
    println(int: 300);
    println(int: got(k: 1)); println(int: got(k: 0));
    println(int: 400);
    return 0;
}
"#;
    let operands = "101 7 true 101 102 7 7 true 7 true 103 7 false 101 7 true 104 7 101 7 true";
    let conditions = "200 102 7 102 7 101 7 1 101 7";
    let beside = "300 101 7 true 7 1 101 7 7 5 400 7";
    assert_prints("compared", source, &format!("{operands} {conditions} {beside}"));
}

/// An element or a field that a call observes stays in its value, and the value ends after the
/// call. An array whose elements a loop counts ends before the first turn.
///
/// REQ-CLEAN-0101, REQ-OWN-0105
#[test]
fn a_value_that_a_part_is_observed_in_ends_after_the_action() {
    let source = r#"
struct T { erg n: Int, erg b: Buffer, }
struct P { erg x: T, erg y: T, }
struct Q { erg v: Array[T, 2], erg z: T, }
perform Drop for T { verb drop(ins self: T) { if self.n > 0 { println(int: self.n); } } }
verb t(erg n: Int) -> T { erg b = Buffer[8]; b[1] = 65u8; return T { n: n, b: b, }; }
verb arr() -> Array[T, 2] { erg a = Array[T, 2](); a[0u32] = t(n: 11); a[1u32] = t(n: 12); return a; }
verb p() -> P { return P { x: t(n: 21), y: t(n: 22), }; }
verb q() -> Q { return Q { v: arr(), z: t(n: 31), }; }
verb see(abs c: T) -> Int { println(int: 0 - c.n); return c.b[1] as Int; }
verb both(abs c: T, abs d: T) -> Int { return c.n * 100 + d.n; }
verb bytes(abs b: Buffer) -> Int { return b[1] as Int; }
verb main() -> Int {
    println(int: see(c: abs arr()[1u32]));
    println(int: see(c: abs p().x));
    println(int: see(c: abs q().v[0u32]));
    println(int: both(c: abs p().y, d: abs arr()[0u32]));
    println(int: bytes(b: abs p().x.b));
    println(int: 200);
    for erg i: u32 in arr() { println(int: i as Int); }
    for erg i: u32 in q().v { break; }
    return 0;
}
"#;
    let parts = "-12 12 11 65 -21 22 21 65 -11 31 12 11 65 12 11 22 21 2211 22 21 65";
    assert_prints("parts", source, &format!("{parts} 200 12 11 0 1 31 12 11"));
}

/// A page is handed to the parameter `dat v: T` of the instance that owns it and observed by the
/// one that is of the type `abs Page`, and it is released once in every form.
///
/// GitHub issue #361.
/// REQ-OWN-0128, REQ-CLEAN-0040
#[test]
fn a_page_is_released_by_the_parameter_that_owns_it() {
    let source = r#"
struct Page { b: Buffer, n: Int, }
struct Hold[T] { erg v: T, }
perform Drop for Page { verb drop(ins self: Page) { println(int: 0 - self.n); } }
verb mk(erg n: Int) -> Page { return Page { b: Buffer[4], n: n, }; }
verb take[T](dat v: T) -> Int { return 1; }
verb own[T](erg v: T) -> Int { return 2; }
verb look[T](abs v: T) -> Int { return 3; }
verb beside[T](abs a: Option[T], abs v: T) -> Int { return 4; }
verb main() -> Int {
    erg p = mk(n: 1);
    println(int: look[abs Page](v: abs p));
    println(int: look[abs Page](v: abs mk(n: 2)));
    println(int: beside(a: abs Option[abs Page].Some(p), v: abs p));
    println(int: take[Page](v: dat p));
    println(int: own[Page](v: erg mk(n: 3)));
    erg k = Hold[Page] { v: mk(n: 4), };
    println(int: take[Page](v: dat k.v));
    return 0;
}
"#;
    assert_prints("owners", source, "3 -2 3 4 -1 1 -3 2 -4 1");
}

/// The same verb takes a page and a view of one, when all that it does with either is to observe it
/// or to hand on the option around it. Each page is released once.
///
/// GitHub issue #371.
/// REQ-OWN-0129, REQ-CLEAN-0040
#[test]
fn a_verb_that_hands_nothing_on_takes_a_page_and_a_view() {
    let source = r#"
struct Page { b: Buffer, n: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: 0 - self.n); } }
verb mk(erg n: Int) -> Page { return Page { b: Buffer[4], n: n, }; }
verb look[T](abs v: T) -> Int { return 1; }
verb whole[T](dat g: Option[T]) -> Int { return 2; }
verb seen[T](dat g: Option[T]) -> Int {
    return case dat g { Option.Some(v) => look(v: abs v), Option.None => 0, };
}
verb packed[T](dat g: Option[T]) -> Int {
    return case dat g { Option.Some(v) => whole(g: dat Option[T].Some(v)), Option.None => 0, };
}
verb main() -> Int {
    erg p = mk(n: 1);
    println(int: seen(g: dat Option[abs Page].Some(p)));
    println(int: packed[abs Page](g: dat Option[abs Page].Some(p)));
    println(int: seen(g: dat Option[Page].Some(mk(n: 3))));
    println(int: packed[Page](g: dat Option[Page].Some(mk(n: 4))));
    println(int: p.n);
    return 0;
}
"#;
    assert_prints("unhanded", source, "1 2 -3 1 -4 2 1 -1");
}

/// GitHub issue #371: the verb that hands its participant on is one of another module, and the
/// error is at the call that gives the view.
/// REQ-OWN-0129
#[test]
fn a_view_is_not_given_to_a_verb_of_another_module_that_hands_it_on() {
    let library = r#""""Verbs that take what an option holds."""
"""Takes `v`."""
open verb take[T](dat v: T) -> Int { return 1; }
"""Hands what `g` holds to `take`."""
open verb first[T](dat g: Option[T]) -> Int {
    return case dat g { Option.Some(v) => take(v: dat v), Option.None => 0, };
}
"""Hands `g` to `first`."""
open verb second[U](dat g: Option[U]) -> Int { return first(g: dat g); }
"#;
    for (verb, call, parameter) in [
        ("first", "first[abs Page](g: dat Option[abs Page].Some(p))", "T"),
        ("first", "first(g: dat Option[abs Page].Some(p))", "T"),
        ("second", "second[abs Page](g: dat Option[abs Page].Some(p))", "U"),
    ] {
        let main = format!(
            "import {{ open library }};\nstruct Page {{ b: Buffer, n: Int, }}\n\
             verb act(abs p: Page) -> Int {{\n return {call}; }}\n\
             verb main() -> Int {{ return 0; }}\n"
        );
        let error = check_error(&[("src/main.act", &main), ("src/library.act", library)]);
        let expected = format!("`{parameter}` in `{verb}`: expected `Page`, found `abs Page`");
        assert!(error.contains("src/main.act: error[E1025] at 4:"), "{main}{error}");
        assert!(error.contains(&expected), "{main}{error}");
    }
}

/// GitHub issue #377: the verb that binds, drops, lends, returns or stores its participant is one
/// of another module.
/// REQ-OWN-0129
#[test]
fn a_view_is_not_given_to_a_verb_of_another_module_that_owns_or_lends_it() {
    for used in [
        "erg h = v; look(v: abs h);",
        "drop(v); 1;",
        "lend(v: ins v);",
        "erg h = Own[T] { v: v, }; 1;",
    ] {
        let library = format!(
            r#""""Verbs that take what an option holds."""
"""An owner of a `T`."""
open struct Own[T] {{ erg v: T, }}
"""Observes `v`."""
open verb look[T](abs v: T) -> Int {{ return 1; }}
"""Is lent `v`."""
open verb lend[T](ins v: T) -> Int {{ return 1; }}
"""Takes what `g` holds."""
open verb first[T](dat g: Option[T]) -> Int {{
    return case dat g {{ Option.Some(v) => {{ {used} }}, Option.None => 0, }};
}}
"""Hands `g` to `first`."""
open verb second[U](dat g: Option[U]) -> Int {{ return first(g: dat g); }}
"#
        );
        let project = |call: &str, statement: &str| {
            format!(
                "import {{ open library }};\nstruct Page {{ b: Buffer, n: Int, }}\n\
                 verb act(dat p: Page) -> Int {{\n return {call}; }}\n\
                 verb main() -> Int {{ {statement} return 0; }}\n"
            )
        };
        for verb in ["first", "second"] {
            let main = project(&format!("{verb}(g: dat Option[abs Page].Some(p))"), "");
            let error = check_error(&[("src/main.act", &main), ("src/library.act", &library)]);
            assert!(error.contains("src/main.act: error[E1025] at 4:"), "{main}{error}");
        }
        let calls = "first(g: dat Option[Page].Some(p)) + second(g: dat Option[Page].None)";
        let main = project(calls, "println(int: act(p: dat Page { b: Buffer[4], n: 1, }));");
        let files = [("src/main.act", main.as_str()), ("src/library.act", library.as_str())];
        assert_project_prints("owned-elsewhere", &files, "1");
    }
}
