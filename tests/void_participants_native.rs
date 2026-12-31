//! The instance of a generic verb that gives `Void` to a type parameter keeps every participant
//! that its verb has of that parameter (ADR-0154): the participant is a value without bytes, and
//! the instance binds it, hands it on, lends it, returns it, chooses between two of them and
//! releases it as the instance for `Int` does with a number. Each program runs both instances on
//! every back end that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A payload of the type `T` is bound with and without its type, chosen by an `if` and by a
/// `case`, and dropped. Every verb gets a value that holds something and one that does not.
const BOUND: &str = r#"
verb same[T](dat x: T) -> T { return x; }
verb bound[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w: T = v; erg x = w; Option[T].Some(x); },
        Option.None => Option[T].None,
    };
}
verb chosen[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = if n == 1 { v } else if n == 2 { same[T](x: dat v) } else { v }; Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb picked[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = case n { 1 => v, 2 => { same[T](x: dat v); }, _ => { if n == 3 { v; } else { v; } }, }; Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb released[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { if n == 2 { drop(v); return Option[T].None; } erg w = v; drop(w); Option[T].None; },
        Option.None => Option[T].None,
    };
}
verb nothing(erg o: Option[Void]) -> Int {
    return case o { Option.Some() => 1, Option.None => 0, };
}
verb number(erg o: Option[Int]) -> Int { return case o { Option.Some(v) => v, Option.None => 0, }; }
verb main() -> Int {
    for erg n in 1 .. 4 {
        println(int: nothing(o: bound[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: bound[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: bound[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: chosen[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: chosen[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: chosen[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: picked[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: picked[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: picked[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: released[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: released[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: released[Void](o: dat Option[Void].None, n: n)));
    }
    return 0;
}
"#;

/// A payload of the type `T` is a `dat`, `erg`, `abs` and `ins` participant, alone and between two
/// numbers, and comes back from `return`, a returned conditional and `?`.
const HANDED: &str = r#"
verb same[T](dat x: T) -> T { return x; }
verb keep[T](erg x: T) -> T { return x; }
verb look[T](abs x: T) { println(int: 77); }
verb touch[T](ins x: T) { println(int: 78); }
verb between[T](erg a: Int, dat x: T, erg b: Int) -> T { println(int: a * 10 + b); return x; }
verb pick[T](dat x: T, erg n: Int) -> T {
    return if n == 1 { x } else if n == 2 { same[T](x: dat x) } else { x };
}
verb back[T](dat x: T) -> Result[T, Int] { return Ok(x); }
verb tried[T](dat x: T) -> Result[T, Int] { erg q = back[T](x: dat x)?; return Ok(q); }
verb handed[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { Option[T].Some(same[T](x: dat same[T](x: dat v))); },
        Option.None => Option[T].None,
    };
}
verb owned[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = keep[T](x: erg v); Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb observed[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { look[T](x: abs v); touch[T](x: ins v); Option[T].Some(v); },
        Option.None => Option[T].None,
    };
}
verb framed[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { Option[T].Some(between[T](a: n, x: dat v, b: n + 1)); },
        Option.None => Option[T].None,
    };
}
verb returned[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { Option[T].Some(pick[T](x: dat v, n: n)); },
        Option.None => Option[T].None,
    };
}
verb asked[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg r = tried[T](x: dat v); case dat r { Result.Ok(q) => Option[T].Some(q), Result.Err(_) => Option[T].None, }; },
        Option.None => Option[T].None,
    };
}
verb nothing(erg o: Option[Void]) -> Int {
    return case o { Option.Some() => 1, Option.None => 0, };
}
verb number(erg o: Option[Int]) -> Int { return case o { Option.Some(v) => v, Option.None => 0, }; }
verb main() -> Int {
    for erg n in 1 .. 4 {
        println(int: nothing(o: handed[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: handed[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: handed[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: owned[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: owned[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: owned[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: observed[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: observed[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: observed[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: framed[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: framed[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: framed[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: returned[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: returned[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: returned[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: asked[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: asked[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: asked[Void](o: dat Option[Void].None, n: n)));
    }
    return 0;
}
"#;

/// An owner of the type `T` is assigned, carried by both forms of a loop and moved out of a field.
const COPIED: &str = r#"
struct Held[T] { erg v: T, n: Int, }
verb same[T](dat x: T) -> T { return x; }
verb assigned[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = v; w = same[T](x: dat w); Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb carried[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = v; for erg i in 0 .. n { w = same[T](x: dat w); } Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb looped[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg w = v; loop { w = same[T](x: dat w); if n < 10 { break; } } Option[T].Some(w); },
        Option.None => Option[T].None,
    };
}
verb field[T](dat o: Option[T], erg n: Int) -> Option[T] {
    return case dat o {
        Option.Some(v) => { erg h = Held[T] { v: v, n: n, }; erg z = h.v; Option[T].Some(z); },
        Option.None => Option[T].None,
    };
}
verb nothing(erg o: Option[Void]) -> Int {
    return case o { Option.Some() => 1, Option.None => 0, };
}
verb number(erg o: Option[Int]) -> Int { return case o { Option.Some(v) => v, Option.None => 0, }; }
verb main() -> Int {
    for erg n in 1 .. 4 {
        println(int: nothing(o: assigned[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: assigned[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: assigned[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: carried[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: carried[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: carried[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: looped[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: looped[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: looped[Void](o: dat Option[Void].None, n: n)));
        println(int: nothing(o: field[Void](o: dat Option[Void].Some(), n: n)));
        println(int: number(o: field[Int](o: dat Option[Int].Some(5), n: n)));
        println(int: nothing(o: field[Void](o: dat Option[Void].None, n: n)));
    }
    return 0;
}
"#;

/// The same actions on a struct without fields, whose value has no bytes either.
const EMPTY: &str = r#"
struct Empty { }
enum Slot { Full(Empty), Free, }
struct Holder { erg e: Empty, n: Int, }
verb make() -> Empty { return Empty { }; }
verb same(dat e: Empty) -> Empty { return e; }
verb run() -> Int {
    erg e = make();
    erg k = 0;
    for erg i in 0 .. 3 { e = make(); k = k + 1; }
    loop { e = same(e: dat e); k = k + 1; if k > 5 { break; } }
    erg h = Holder { e: e, n: 1, };
    erg f = h.e;
    erg g = if k == 6 { f } else { make() };
    erg s = Slot.Full(g);
    return case dat s { Slot.Full(q) => { drop(q); k + 1; }, Slot.Free => 0, };
}
verb main() -> Int { println(int: run()); return 0; }
"#;

/// What a program prints for `n` from 1 to 3, when it prints `each` for one `n`.
fn three_times(each: &str) -> String {
    [each; 3].join(" ")
}

/// REQ-CG-0057
#[test]
fn an_instance_with_void_binds_chooses_and_releases_the_participant() {
    assert_prints("void-bound", BOUND, &three_times("1 5 0 1 5 0 1 5 0 0 0 0"));
}

/// REQ-CG-0057
#[test]
fn an_instance_with_void_hands_the_participant_on_in_every_role() {
    let each = |n: i32| {
        let framed = n * 10 + n + 1;
        format!("1 5 0 1 5 0 77 78 1 77 78 5 0 {framed} 1 {framed} 5 0 1 5 0 1 5 0")
    };
    assert_prints("void-handed", HANDED, &[each(1), each(2), each(3)].join(" "));
}

/// REQ-CG-0057, REQ-CG-0064
#[test]
fn an_instance_with_void_assigns_and_carries_the_participant() {
    assert_prints("void-copied", COPIED, &three_times("1 5 0 1 5 0 1 5 0 1 5 0"));
}

/// The assignment in a loop and the move out of a field were reported as an invalid layout.
/// REQ-CG-0064
#[test]
fn a_struct_without_fields_is_assigned_and_carried_like_every_struct() {
    assert_prints("empty-struct", EMPTY, "7");
}
