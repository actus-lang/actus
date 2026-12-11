//! An enum value that a verb builds is a value of its own, and an `Option` of
//! a view is the address that the view is (ADR-0147). Each program runs on
//! every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-CG-0042
#[test]
fn two_values_returned_on_different_paths_do_not_share_their_storage() {
    let source = "
enum E { A(Int), B(u64, Int), C, }
verb f(erg k: Int) -> E {
    erg x = E.A(11);
    erg y = E.B(5u64, 22);
    if k == 1 { return x; }
    if k == 2 { return E.C; }
    return y;
}
verb o(erg k: Int) -> Option[Int] {
    erg x = Option[Int].Some(11);
    erg y = Option[Int].Some(22);
    if k == 1 { return x; }
    if k == 2 { return y; }
    return Option[Int].Some(v(o: abs x) * 100 + v(o: abs y));
}
verb g(erg k: Int) -> Option[Int] {
    erg x = Option[Int].Some(k);
    for erg i in 0..3 { x = Option[Int].Some(v(o: abs x) + i); }
    return x;
}
verb v(abs o: Option[Int]) -> Int { return case abs o { Option.Some(n) => n, Option.None => 0, }; }
verb e(abs o: E) -> Int { return case abs o { E.A(n) => n, E.B(u, n) => n + u as Int, E.C => 0, }; }
verb main() -> Int {
    for erg k in 1..4 {
        erg a = f(k: k);
        erg b = o(k: k);
        println(int: e(o: abs a));
        println(int: v(o: abs b));
    }
    erg z = g(k: 4);
    println(int: v(o: abs z));
    return 0;
}
";
    assert_prints("returned-enums", source, "11 11 0 22 27 1122 7");
}

/// REQ-CG-0032
#[test]
fn an_option_of_a_view_is_the_view_for_every_type() {
    let source = "
struct S { n: Int, erg b: Buffer, pad: Array[Int, 20], }
enum E { A(S), B, }
verb s(erg n: Int) -> S { return S { n: n, b: Buffer[n], pad: Array[Int, 20](), }; }
verb some[T](abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }
verb see(abs o: Option[abs S]) -> Int { return case abs o { Option.Some(s) => s.n, Option.None => 0, }; }
verb take(dat o: Option[abs S]) -> Int { return case dat o { Option.Some(s) => s.n + 1, Option.None => 1, }; }
verb clear(ins o: Option[abs S]) { o = Option[abs S].None; }
verb see_enum(abs o: Option[abs E]) -> Int {
    return case abs o { Option.Some(e) => case abs e { E.A(s) => s.n, E.B => 7, }, Option.None => 0, };
}
verb see_array(abs o: Option[abs Array[Int, 20]]) -> Int {
    return case abs o { Option.Some(a) => a[3], Option.None => 0, };
}
verb main() -> Int {
    erg a = s(n: 4);
    a.pad[3] = 9;
    erg e = E.A(s(n: 5));
    erg o = some(t: abs a);
    println(int: see(o: abs o));
    erg q = some[S](t: abs a);
    println(int: take(o: dat q));
    erg p = some(t: abs e);
    println(int: see_enum(o: abs p));
    erg r = some(t: abs a.pad);
    println(int: see_array(o: abs r));
    clear(o: ins o);
    println(int: see(o: abs o));
    return 0;
}
";
    assert_prints("option-view", source, "4 5 5 9 0");
}

/// An enum is built in its place, whatever its size is.
/// REQ-TYPE-0038
#[test]
fn an_enum_holds_a_large_payload() {
    let source = "
struct W { a: Array[u8, 400000], n: Int, }
enum E { One(W), Two(Int), }
verb f(erg k: Int) -> Option[W] {
    if k == 0 { return Option[W].None; }
    erg w = W { a: Array[u8, 400000](), n: 5, };
    w.a[399999] = 7u8;
    return Option[W].Some(w);
}
verb main() -> Int {
    for erg i in 0..2 {
        erg x = f(k: i);
        println(int: case abs x { Option.Some(v) => v.n * 10 + v.a[399999] as Int, Option.None => 0, });
    }
    erg e = E.Two(4);
    println(int: case abs e { E.One(w) => w.n, E.Two(n) => n, });
    return 0;
}
";
    assert_prints("large-payload", source, "0 57 4");
}
