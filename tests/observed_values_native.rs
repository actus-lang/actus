//! A value that nothing holds takes part as `abs`: the verb that writes the call owns it, and it
//! ends after the call (ADR-0129).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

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
