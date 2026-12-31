//! An action asks its participants what they are before it judges them: their declarations answer,
//! and no owner is read and no index is judged for the question.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Page { n: Int, } struct Pair { erg q: Page, erg r: Page, } \
     struct Cell[T] { v: Option[T], } struct Inner { erg a: Arena[64], } \
     struct Outer { erg i: Inner, } struct Seen { abs p: Page, } \
     struct Shelf { erg seen: Array[Seen, 2], } \
     role Weigh { verb weigh(abs self: Self) -> Int; } \
     perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.n; } } \
     verb mk(abs k: Int) -> Page { return Page { n: k, }; } verb eat(dat q: Page) { } \
     verb none[T]() -> Cell[T] { return Cell[T] { v: Option[T].None, }; } \
     verb taken(dat self: Cell[Int], erg k: Int) -> Int { return k; } \
     verb seen(abs self: Cell[Int]) -> Int { return 5; } \
     verb same[T](dat x: T, dat y: T) -> T { return x; } \
     verb or_else[T](dat r: Result[T, Bool], erg d: T) -> T { \
     return case dat r { Result.Ok(v) => { drop(d); v; }, Result.Err(_) => d, }; } ";

/// Judges `body` as the body of a verb that returns an `Int` and has the participants `c`, `a`,
/// `pages`, `o` and `shelf`.
fn assert_judged(body: &str, expected: &str) {
    let source = format!(
        "{PRELUDE} verb act(erg c: Bool, erg a: u8, dat pages: Array[Page, 2], dat o: Option[u8], \
         ins shelf: Shelf) -> Int {{ {body} }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(body, &source, expected);
}

/// The other arguments and the place of the call give what an argument alone does not say.
/// REQ-TYPE-0084
#[test]
fn an_argument_offers_what_its_declarations_name() {
    for body in [
        "erg r: u8 = same(x: a, y: 4); return r as Int;",
        "erg r: u8 = same(x: a + 1, y: 4); return r as Int;",
        "erg r: u8 = same(x: if c { a } else { 2 }, y: 4); return r as Int;",
        "erg r: u8 = same(x: same(x: a, y: 1), y: 4); return r as Int;",
        "erg r: u8 = same(y: a, x: if c { if c { 1 } else { 2 } } else { a }); return r as Int;",
        "erg r: u8 = or_else(r: Ok(5), d: a); return r as Int;",
        "return same(x: mk(k: 3).n, y: 4);",
        "return same(x: (if c { mk(k: 1) } else { mk(k: 2) }).n, y: 4);",
        "return same(x: pages[0].n, y: pages[1].n);",
        "erg r: u8 = same(x: case o { Option.Some(v) => v, Option.None => 0u8, }, y: 4); \
         return r as Int;",
        "return taken(self: dat none(), k: 6);",
        "return seen(self: abs none());",
    ] {
        assert_judged(body, "accepted");
    }
}

/// REQ-TYPE-0084
#[test]
fn a_question_before_the_judgement_does_not_read_the_owner() {
    for body in [
        "erg t = Pair { q: mk(k: 1), r: mk(k: 2), }; eat(q: dat t.q); return t.r.n;",
        "erg t = Pair { q: mk(k: 1), r: mk(k: 2), }; eat(q: dat t.q); t.r.n = 7; return t.r.n;",
        "erg t = Pair { q: mk(k: 1), r: mk(k: 2), }; eat(q: dat t.q); \
         return case a { 1 if t.r.n == 2 => 5, _ => 6, };",
        "erg t = Pair { q: mk(k: 1), r: mk(k: 2), }; eat(q: dat t.q); return weigh(self: abs t.r);",
        "return case a { 1 if mk(k: 1).n == 1 => 5, _ => 6, };",
        "erg x = 1; x += mk(k: 3).n; return x;",
        "erg h = Outer { i: Inner { a: Arena[64](), }, }; \
         erg n = place(arena: ins h.i.a, value: dat mk(k: 3)); return n.n;",
    ] {
        assert_judged(body, "accepted");
    }
    let whole =
        "erg t = Pair { q: mk(k: 1), r: mk(k: 2), }; eat(q: dat t.q); eat(q: dat t.q); return 0;";
    assert_judged(whole, "E1005");
}

/// A field of an element is looked up in the type of the element, whatever the index is, and then
/// the index is judged.
/// REQ-TYPE-0084
#[test]
fn a_wrong_index_is_no_unknown_field() {
    for (body, code) in [
        ("return pages[missing].n;", "E1003"),
        ("return pages[\"a\"].n;", "E1084"),
        ("return pages[0].missing;", "E1031"),
        ("shelf.seen[missing].p.n = 1; return 0;", "E1095"),
        ("shelf.seen[true].p.n = 1; return 0;", "E1095"),
    ] {
        assert_judged(body, code);
    }
}

/// REQ-TYPE-0084
#[test]
fn a_participant_without_an_offer_leaves_the_type_to_the_others() {
    for (body, code) in [
        ("erg x = none(); return 0;", "E1052"),
        (
            "erg b = Buffer[3]; \
             erg n = same(x: buffer_length(buffer: abs b), y: buffer_length(buffer: abs b)); \
             return n;",
            "E1052",
        ),
        ("erg b = Buffer[3]; return same(x: buffer_length(buffer: abs b), y: 4);", "accepted"),
        ("erg b = Buffer[3]; return weigh(self: abs buffer_length(buffer: abs b));", "E1069"),
        ("return weigh(self: abs none());", "E1052"),
        ("return weigh(self: abs missing);", "E1003"),
    ] {
        assert_judged(body, code);
    }
}

const STEPS: &str = "struct Page { n: Int, } struct Case { erg page: Page, } struct Bare { n: Int, } \
     role Next { verb next(erg self: Self) -> Int; } \
     perform Next for Int { verb next(erg self: Int) -> Int { return self + 1; } } \
     role Turn { verb turn(abs self: Self) -> Page; } \
     perform Turn for Page { verb turn(abs self: Page) -> Page { return Page { n: self.n + 1, }; } } \
     role Cover { verb cover(abs self: Self) -> Case; } \
     perform Cover for Page { verb cover(abs self: Page) -> Case { \
         return Case { page: Page { n: self.n, }, }; } } \
     role Hand { verb hand(dat self: Self) -> Page; } role Weigh { verb weigh(abs self: Self) -> Int; } \
     perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.n; } } \
     perform Hand for Page { verb hand(dat self: Page) -> Page { return self; } } \
     role Put { verb put(erg self: Self, ins bytes: Buffer) -> Int; } \
     perform Put for Int { verb put(erg self: Int, ins bytes: Buffer) -> Int { return self; } } \
     verb bare(abs of: Page) -> Bare { return Bare { n: of.n, }; } \
     verb same[T](dat x: T) -> T { return x; }";

/// Judges `body` as the body of a verb that has the participants `page`, `bytes` and `other`.
fn assert_step(body: &str, expected: &str) {
    let source = format!(
        "{STEPS} verb act(erg page: Page, erg bytes: Buffer, erg other: Buffer) -> Int {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(body, &source, expected);
}

/// A receiver that a role method or an action of the language gives offers nothing: it is judged
/// first, once, and the method is searched by its record.
/// REQ-TYPE-0084
#[test]
fn a_receiver_without_an_offer_is_judged_before_its_method_is_searched() {
    for (body, expected) in [
        ("return next(self: next(self: 3));", "accepted"),
        ("return next(self: next(self: next(self: 3)));", "accepted"),
        ("return next(self: buffer_length(buffer: abs bytes));", "accepted"),
        ("return next(self: append(handle: ins bytes, byte: 1u8));", "accepted"),
        ("erg k = turn(self: abs turn(self: abs page)); return k.n;", "accepted"),
        ("erg k = turn(self: abs cover(self: abs page).page); return k.n;", "accepted"),
        ("return next(self: hand(self: dat page).n);", "accepted"),
        ("return next(self: hand(self: dat page).n) + page.n;", "E1005"),
        ("return next(self: turn(self: abs page));", "E1069"),
        ("return next(self: same(x: next(self: 3)));", "accepted"),
        ("return next(self: buffer_length(buffer: 3));", "E1021"),
        ("return next(self: next(self: missing));", "E1003"),
        ("return nowhere(self: next(self: 3));", "E1069"),
    ] {
        assert_step(body, expected);
    }
}

/// The action has begun when its receiver is judged: a place that it lends with `ins` is not
/// written by the receiver, whether the call writes the role or leaves it to the parameter.
/// REQ-TYPE-0084, REQ-VIEW-0046
#[test]
fn a_receiver_that_is_judged_first_does_not_write_what_the_call_lends() {
    let append = "append(handle: ins bytes, byte: 1u8)";
    for (receiver, bytes, expected) in [
        (append, "bytes: ins bytes", "E1065"),
        (append, "bytes: bytes", "E1065"),
        (append, "bytes: ins other", "accepted"),
        ("buffer_length(buffer: abs bytes)", "bytes: ins bytes", "accepted"),
        ("next(self: 3)", "bytes: ins bytes", "accepted"),
    ] {
        assert_step(&format!("return put(self: {receiver}, {bytes});"), expected);
    }
}

/// A guard judges a receiver without an offer only when no role method of the name takes more than
/// a guard may give.
/// REQ-TYPE-0084, REQ-OWN-0011
#[test]
fn a_guard_asks_every_method_before_it_judges_the_receiver() {
    for (guard, expected) in [
        ("weigh(self: abs turn(self: abs page)) > 2", "accepted"),
        ("same(x: 3) > 2", "accepted"),
        ("next(self: next(self: 3)) > 2", "accepted"),
        ("put(self: next(self: 3), bytes: ins bytes) > 2", "E1062"),
        ("nowhere(self: next(self: 3)) > 2", "E1069"),
    ] {
        assert_step(&format!("return case page.n {{ 1 if {guard} => 5, _ => 6, }};"), expected);
    }
}

/// The type of a call is asked once for each call, however deep its receiver is a call too.
/// REQ-CG-0095, REQ-TYPE-0084
#[test]
fn a_call_in_the_receiver_of_a_call_is_asked_once() {
    let step = |inner: String, _| format!("step(self: dat {inner})");
    let nested = (0..60).fold("mk(k: 1)".to_owned(), step);
    let source = format!(
        "{PRELUDE} role Step {{ verb step(dat self: Self) -> Page; }} \
         perform Step for Page {{ verb step(dat self: Page) -> Page {{ return self; }} }} \
         verb step(dat self: Inner) -> Int {{ return 1; }} \
         verb main() -> Int {{ return same(x: {nested}, y: mk(k: 2)).n; }}"
    );
    assert_outcome("sixty calls", &source, "accepted");
}
