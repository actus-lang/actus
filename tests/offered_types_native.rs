//! What a participant offers chooses the verb and its type arguments, and the program that runs
//! takes each participant as it was judged afterwards (ADR-0068).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-TYPE-0084
#[test]
fn an_argument_is_taken_with_the_type_that_it_offers() {
    let source = "
struct P { n: Int, }
verb mk(abs k: Int) -> P { return P { n: k, }; }
verb same[T](dat x: T, dat y: T) -> T { return x; }
verb or_else[T](dat r: Result[T, Bool], erg d: T) -> T {
    return case dat r { Result.Ok(v) => { drop(d); v; }, Result.Err(_) => d, };
}
verb pick(dat o: Option[u16]) -> u16 {
    return same(x: case o { Option.Some(v) => v, Option.None => 0u16, }, y: 9);
}
verb first(abs c: Bool) -> Int {
    return same(x: (if c { P { n: 1, } } else { P { n: 2, } }).n, y: 4);
}
verb main() -> Int {
    erg a: u8 = 3;
    erg xs = Array[u16, 2]();
    xs[1] = 8;
    println(int: or_else(r: Ok(5), d: a));
    println(int: same(x: same(x: a, y: 1), y: 4));
    println(int: same(x: mk(k: 6).n, y: 4));
    println(int: same(x: xs[1], y: 4) as Int);
    println(int: pick(o: dat Option[u16].Some(7)) as Int);
    println(int: first(c: false));
    return 0;
}
";
    assert_prints("arguments", source, "5 3 6 8 7 2");
}

/// The part that stays has its page, and the one that was handed over is released by its owner.
/// REQ-TYPE-0084
#[test]
fn a_part_is_looked_up_when_another_part_has_left() {
    let source = "
struct Page { b: Buffer, n: Int, }
struct Pair { erg q: Page, erg r: Page, }
struct Cell[T] { v: Option[T], }
struct Inner { erg a: Arena[64], }
struct Outer { erg i: Inner, }
role Weigh { verb weigh(abs self: Self) -> Int; }
perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.n; } }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.n); } }
verb page(erg n: Int) -> Page { return Page { b: Buffer[n], n: n, }; }
verb eat(dat q: Page) { println(int: 100); }
verb none[T]() -> Cell[T] { return Cell[T] { v: Option[T].None, }; }
verb taken(dat self: Cell[Page], erg k: Int) -> Int { return k; }
verb main() -> Int {
    erg t = Pair { q: page(n: 1), r: page(n: 2), };
    eat(q: dat t.q);
    println(int: weigh(self: abs t.r));
    println(int: taken(self: dat none(), k: 6));
    erg h = Outer { i: Inner { a: Arena[64](), }, };
    erg cell = place(arena: ins h.i.a, value: dat 9);
    println(int: cell);
    return 0;
}
";
    assert_prints("parts", source, "100 1 2 6 9 2");
}

/// A receiver that only its judgement types is evaluated once and first, and the owners on the way
/// are released once each.
/// REQ-TYPE-0084
#[test]
fn a_receiver_without_an_offer_acts_once_before_its_method() {
    let source = "
struct Page { b: Buffer, n: Int, }
struct Case { erg page: Page, }
role Next { verb next(erg self: Self) -> Int; }
perform Next for Int { verb next(erg self: Int) -> Int { println(int: self); return self + 1; } }
role Turn { verb turn(abs self: Self) -> Page; }
perform Turn for Page { verb turn(abs self: Page) -> Page { return page(n: self.n + 1); } }
role Cover { verb cover(abs self: Self) -> Case; }
perform Cover for Page { verb cover(abs self: Page) -> Case { return Case { page: page(n: self.n * 10), }; } }
role Weigh { verb weigh(abs self: Self) -> Int; }
perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.n; } }
role Hand { verb hand(dat self: Self, ins log: Buffer) -> Page; }
perform Hand for Page {
    verb hand(dat self: Page, ins log: Buffer) -> Page { append(handle: ins log, byte: 1u8); return self; }
}
perform Drop for Page { verb drop(ins self: Page) { println(int: self.n + 100); } }
verb page(erg n: Int) -> Page { return Page { b: Buffer[n], n: n, }; }
verb main() -> Int {
    println(int: next(self: next(self: next(self: 3))));
    erg first = page(n: 1);
    erg third = turn(self: abs turn(self: abs first));
    println(int: third.n);
    println(int: turn(self: abs cover(self: abs first).page).n);
    println(int: case third.n { 3 if weigh(self: abs turn(self: abs first)) == 2 => 1, _ => 2, });
    erg log = Buffer[4];
    println(int: next(self: hand(self: dat third, log: ins log).n));
    println(int: buffer_length(buffer: abs log));
    println(int: next(self: append(handle: ins log, byte: 1u8)));
    return 0;
}
";
    assert_prints("receivers", source, "3 4 5 6 102 3 110 111 11 102 1 103 3 4 5 1 2 101");
}
