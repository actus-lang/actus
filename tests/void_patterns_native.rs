//! A pattern writes no sub-pattern for a payload slot of the type `Void`
//! (REQ-TYPE-0058 in ADR-0154): its sub-patterns stand for the slots that hold
//! something, in the order of the declaration, and lowering pairs them with
//! those slots (REQ-CG-0057). An instance of a generic verb whose type
//! parameter is `Void` keeps the sub-pattern and the argument that the verb
//! writes for the slot of that parameter. Each program runs on every back end
//! that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// Guards on a pattern without a sub-pattern, a `Void` slot before, between
/// and beside slots that hold something, a named payload, a declared enum and
/// `Option[Void]`.
const PATTERNS: &str = r#"
enum Pair { Both(Void, Int), One(Int), }
enum Mid { Three(Int, Void, String), Nil, }
enum Named { Rec { a: Void, b: Int }, Nil, }
enum Done { Yes(Void), No, }
verb finish(erg done: Bool) -> Result[Void, String] {
    if done { return Ok(); }
    return Err("failed");
}
verb grade(erg done: Bool, erg limit: Int) -> Int {
    erg r = finish(done: done);
    return case abs r {
        Result.Ok() if limit > 3 => 30,
        Result.Ok() => 3,
        Result.Err(_) if limit > 3 => 40,
        Result.Err(_) => 4,
    };
}
verb pair(erg p: Pair, erg limit: Int) -> Int {
    return case abs p {
        Pair.Both(n) if n > limit => n,
        Pair.Both(n) => 0 - n,
        Pair.One(n) => n + 100,
    };
}
verb said(erg m: Mid) {
    case dat m {
        Mid.Three(n, text) => { println(int: n); println(string: abs text); },
        Mid.Nil => { println(int: 0); },
    };
}
verb named(erg r: Named) -> Int {
    return case abs r { Named.Rec(b: n) if n > 5 => n, Named.Rec(b: n) => n + 50, Named.Nil => 9, };
}
verb done(erg d: Done) -> Int {
    return case dat d { Done.Yes() => 1, Done.No => 2, };
}
verb some(erg o: Option[Void]) -> Int {
    if case abs o { Option.Some() => true, Option.None => false, } { return 5; }
    return 6;
}
verb main() -> Int {
    println(int: grade(done: true, limit: 4));
    println(int: grade(done: true, limit: 1));
    println(int: grade(done: false, limit: 4));
    println(int: grade(done: false, limit: 1));
    println(int: pair(p: Pair.Both(7), limit: 2));
    println(int: pair(p: Pair.Both(7), limit: 9));
    println(int: pair(p: Pair.One(7), limit: 2));
    said(m: Mid.Three(11, "mid"));
    said(m: Mid.Nil);
    println(int: named(r: Named.Rec(b: 8)));
    println(int: named(r: Named.Rec(b: 2)));
    println(int: named(r: Named.Nil));
    println(int: done(d: Done.Yes()) + done(d: Done.No));
    println(int: some(o: Option[Void].Some()) + some(o: Option[Void].None));
    return 0;
}
"#;

/// Generic verbs that observe and rebuild a `Result[T, E]` and a declared
/// `Held[T]`, each instantiated with `Void` and with `Int`.
const INSTANCES: &str = r#"
enum Held[T] { Full(T), Empty, }
verb is_ok[T, E](abs r: Result[T, E]) -> Bool {
    return case abs r { Result.Ok(_) => true, Result.Err(_) => false, };
}
verb keep[T, E](dat r: Result[T, E]) -> Result[T, E] {
    return case dat r { Result.Ok(x) => Result[T, E].Ok(x), Result.Err(e) => Result[T, E].Err(e), };
}
verb is_full[T](abs h: Held[T]) -> Bool {
    return case abs h { Held.Full(_) => true, Held.Empty => false, };
}
verb again[T](dat h: Held[T]) -> Held[T] {
    return case dat h { Held.Full(x) => Held[T].Full(x), Held.Empty => Held[T].Empty, };
}
verb finish(erg done: Bool) -> Result[Void, String] {
    if done { return Ok(); }
    return Err("failed");
}
verb count(erg done: Bool) -> Result[Int, String] {
    if done { return Ok(21); }
    return Err("none");
}
verb flag(erg b: Bool) -> Int { if b { return 1; } return 0; }
verb main() -> Int {
    erg a = finish(done: true);
    erg b = finish(done: false);
    erg c = count(done: true);
    println(int: flag(b: is_ok[Void, String](r: abs a)) * 100 + flag(b: is_ok[Void, String](r: abs b)) * 10 + flag(b: is_ok[Int, String](r: abs c)));
    erg kept = keep[Void, String](r: dat a);
    println(int: case dat kept { Result.Ok() => 7, Result.Err(_) => 1, });
    erg failed = keep[Void, String](r: dat b);
    case dat failed { Result.Ok() => { println(int: 0); }, Result.Err(text) => { println(string: abs text); }, };
    erg number = keep[Int, String](r: dat c);
    println(int: case dat number { Result.Ok(n) => n, Result.Err(_) => 1, });
    erg h: Held[Void] = Held[Void].Full();
    erg i: Held[Int] = Held[Int].Full(3);
    erg e: Held[Void] = Held[Void].Empty;
    println(int: flag(b: is_full[Void](h: abs h)) * 100 + flag(b: is_full[Int](h: abs i)) * 10 + flag(b: is_full[Void](h: abs e)));
    erg k = again[Void](h: dat h);
    println(int: case dat k { Held.Full() => 8, Held.Empty => 2, });
    erg m = again[Int](h: dat i);
    println(int: case dat m { Held.Full(n) => n, Held.Empty => 2, });
    return 0;
}
"#;

/// A generic enum with a written `Void` slot beside a slot of its type parameter: the verb
/// writes `Mid.Three(x)` for the second slot, also in the instance for `Void`.
const WRITTEN_VOID_SLOT: &str = r#"
enum Mid[T] { Three(Void, T), Nil, }
verb pick[T](dat m: Mid[T]) -> Int {
    return case dat m { Mid.Three(x) => 7, Mid.Nil => 1, };
}
verb again[T](dat m: Mid[T]) -> Mid[T] {
    return case dat m { Mid.Three(x) => Mid[T].Three(x), Mid.Nil => Mid[T].Nil, };
}
verb value(dat m: Mid[Int]) -> Int {
    return case dat m { Mid.Three(x) => x, Mid.Nil => 0, };
}
verb run() -> Int {
    erg a: Mid[Void] = Mid[Void].Three();
    erg b: Mid[Int] = Mid[Int].Three(40);
    erg c: Mid[Void] = Mid[Void].Nil;
    erg total = pick[Void](m: dat again[Void](m: dat a)) + pick[Int](m: dat Mid[Int].Three(5));
    return total + value(m: dat again[Int](m: dat b)) + pick[Void](m: dat again[Void](m: dat c));
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// A generic enum of two type parameters, in the instances that give `Void` to the first, to
/// the second, to both and to none; the instance rebuilds the value with the slots swapped.
const TWO_PARAMETERS: &str = r#"
enum Two[A, B] { Both(A, B), Left(A), Right(B), Neither, }
verb swap[A, B](dat t: Two[A, B]) -> Two[B, A] {
    return case dat t {
        Two.Both(a, b) => Two[B, A].Both(b, a),
        Two.Left(a) => Two[B, A].Right(a),
        Two.Right(b) => Two[B, A].Left(b),
        Two.Neither => Two[B, A].Neither,
    };
}
verb tag[A, B](abs t: Two[A, B]) -> Int {
    return case t { Two.Both(a, b) => 1, Two.Left(a) => 2, Two.Right(b) => 3, Two.Neither => 4, };
}
verb run() -> Int {
    erg vi: Two[Void, Int] = Two[Void, Int].Both(30);
    erg iv = swap[Void, Int](t: dat vi);
    erg first: Int = case dat iv { Two.Both(n) => n, Two.Left(n) => n + 100, Two.Right() => 200, Two.Neither => 250, };
    erg vv = swap[Void, Void](t: dat Two[Void, Void].Left());
    erg second = tag[Void, Void](t: abs vv);
    erg ii = swap[Int, Int](t: dat Two[Int, Int].Both(1, 2));
    erg third: Int = case dat ii { Two.Both(a, b) => a * 10 + b, Two.Left(a) => 0, Two.Right(b) => 0, Two.Neither => 0, };
    erg left = swap[Int, Void](t: dat Two[Int, Void].Left(4));
    erg fourth: Int = case dat left { Two.Both(n) => 0, Two.Left() => 0, Two.Right(n) => n, Two.Neither => 0, };
    return first + second + third + fourth;
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// A variant with named fields, one written as `Void` and one of the type parameter.
const NAMED_FIELDS: &str = r#"
enum Rec[T] { R { v: Void, t: T, n: Int }, Nil, }
verb count[T](abs r: Rec[T]) -> Int {
    return case r { Rec.R(t: t, n: n) => n, Rec.Nil => 0, };
}
verb again[T](dat r: Rec[T]) -> Rec[T] {
    return case dat r { Rec.R(n: n, t: t) => Rec[T].R(t: t, n: n + 1), Rec.Nil => Rec[T].Nil, };
}
verb run() -> Int {
    erg a: Rec[Void] = Rec[Void].R(n: 5);
    erg b: Rec[Int] = Rec[Int].R(t: 9, n: 20);
    erg x = again[Void](r: dat a);
    erg y = again[Int](r: dat b);
    erg held: Int = case y { Rec.R(t: t, n: n) => t, Rec.Nil => 0, };
    return count[Void](r: abs x) + count[Int](r: abs y) + held;
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// `Option` and `Result` rebuilt from one another in the instance for `Void`.
const OPTION_AND_RESULT: &str = r#"
verb wrap[T](dat r: Result[T, Int]) -> Option[T] {
    return case dat r { Result.Ok(x) => Option[T].Some(x), Result.Err(e) => Option[T].None, };
}
verb back[T](dat o: Option[T]) -> Result[T, Int] {
    return case dat o { Option.Some(x) => Result[T, Int].Ok(x), Option.None => Result[T, Int].Err(3), };
}
verb run() -> Int {
    erg ok: Result[Void, Int] = Ok();
    erg bad: Result[Void, Int] = Err(7);
    erg a = back[Void](o: dat wrap[Void](r: dat ok));
    erg b = back[Void](o: dat wrap[Void](r: dat bad));
    erg c = back[Int](o: dat wrap[Int](r: dat Result[Int, Int].Ok(40)));
    erg first: Int = case dat a { Result.Ok() => 1, Result.Err(e) => e, };
    erg second: Int = case dat b { Result.Ok() => 1, Result.Err(e) => e, };
    erg third: Int = case dat c { Result.Ok(n) => n, Result.Err(e) => e, };
    return first * 100 + second * 10 + third;
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// The instance for `[Void, Void]` of a verb that rebuilds a `Result[T, E]`: the value stores
/// no payload and is its tag.
const NO_PAYLOAD_AT_ALL: &str = r#"
verb keep[T, E](dat r: Result[T, E]) -> Result[T, E] {
    return case dat r { Result.Ok(x) => Result[T, E].Ok(x), Result.Err(e) => Result[T, E].Err(e), };
}
verb run() -> Int {
    erg k = keep[Void, Void](r: dat Result[Void, Void].Err());
    return case dat k { Result.Ok() => 1, Result.Err() => 2, };
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// A variant whose named fields all have the type `Void` is built and matched with empty
/// parentheses, and a named pattern leaves the name of a `Void` field out.
const NAMED_VOID_FIELDS: &str = r#"
enum N { Rec { a: Void, b: Void }, Nil, }
enum Named { Rec { a: Void, b: Int }, Nil, }
verb run() -> Int {
    erg n: N = N.Rec();
    erg first: Int = case dat n { N.Rec() => 3, N.Nil => 100, };
    erg named: Named = Named.Rec(b: 6);
    erg second: Int = case dat named { Named.Rec(b: x) => x, Named.Nil => 100, };
    return first * 10 + second;
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// REQ-TYPE-0058, REQ-CG-0057
#[test]
fn the_sub_patterns_of_a_pattern_take_the_slots_that_hold_something() {
    assert_prints("void-patterns", PATTERNS, "30 3 40 4 7 -7 107 11 mid 0 8 52 9 3 11");
}

/// REQ-CG-0057, REQ-CG-0056
#[test]
fn an_instance_of_a_generic_verb_with_void_observes_and_rebuilds_the_slot() {
    assert_prints("void-instances", INSTANCES, "101 7 failed 21 110 8 3");
}

/// An instance is paired as its verb is written, by the slot
/// that each sub-pattern and each argument stands for there, never by counting.
/// REQ-CG-0057, REQ-CG-0056
#[test]
fn an_instance_is_paired_with_the_slots_that_its_verb_writes_for() {
    assert_prints("void-written-slot", WRITTEN_VOID_SLOT, "55");
    assert_prints("void-two-parameters", TWO_PARAMETERS, "58");
    assert_prints("void-named-fields", NAMED_FIELDS, "36");
    assert_prints("void-option-result", OPTION_AND_RESULT, "170");
    assert_prints("void-no-payload", NO_PAYLOAD_AT_ALL, "2");
}

/// The pattern `N.Rec()` of a variant whose named fields are
/// all `Void` was `E1048`.
/// REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn a_variant_whose_named_fields_are_all_void_is_built_and_matched() {
    assert_prints("void-named-void", NAMED_VOID_FIELDS, "36");
}
