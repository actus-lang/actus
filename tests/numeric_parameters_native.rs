//! A value of a type parameter with the bound `Numeric` is a number, so a generic verb reads it
//! like a scalar, out of a view, a field, an element and a payload, for every number type. Every
//! program runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, check_error};

/// `NUMBER` is the type of number, and `A` to `D` are four numbers.
const READS: &str = "
struct Cell[T] { v: T, erg w: T, }
struct Own[T: Numeric] { v: T, o: Option[T], }
enum Kind[T] { One(T), Two { v: T, }, Empty, }
role Mark { verb mark(abs self: Self) -> Int; }
perform Mark for NUMBER { verb mark(abs self: NUMBER) -> Int { return 7; } }
verb field[T: Numeric](abs c: Cell[T]) -> T { return c.v; }
verb lent[T: Numeric](ins c: Cell[T], abs v: T) -> T { erg old = c.w; c.w = v; c.v = c.w; return old; }
verb element[T: Numeric, N: Usize](abs a: Array[T, N], erg i: Int) -> T { return a[i]; }
verb put[T: Numeric, N: Usize](ins a: Array[T, N], erg i: Int, dat v: T) { a[i] = v; }
verb payload[T: Numeric](abs k: Kind[T], erg other: T) -> T {
    return case abs k { Kind.One(v) => v, Kind.Two { v: v } => v, Kind.Empty => other, };
}
verb option[T: Numeric](abs o: Own[T]) -> T { return case abs o.o { Option.Some(v) => v, Option.None => o.v, }; }
verb first[T: Numeric](dat v: T) -> Cell[T] { return Cell[T] { v: v, w: v, }; }
verb kept[T: Numeric](erg v: T) -> T { erg a = v; erg b = copy(value: v); erg c: T = a; b = c; return b; }
verb any[U](dat v: U) -> Int { return 1; }
verb seen[U](abs v: U) -> Int { return 2; }
verb inner[T: Numeric](abs v: T) -> T { erg n = any(v: v) + seen(v: v); return kept(v: v); }
verb marked[T: Numeric + Mark](abs v: T) -> Int { erg a = v; erg b = a; return mark(self: abs a) + mark(self: abs b); }
verb ended[T: Numeric](dat c: Cell[T]) -> T { erg taken = c.w; return taken; }
verb same(erg found: NUMBER, erg expected: NUMBER) -> Int {
    if found < expected { return 0; }
    if expected < found { return 0; }
    return 1;
}
verb main() -> Int {
    erg a: NUMBER = A; erg b: NUMBER = B; erg c: NUMBER = C; erg d: NUMBER = D;
    erg cell = first(v: a);
    print(int: same(found: field(c: abs cell), expected: a));
    print(int: same(found: lent(c: ins cell, v: b), expected: a));
    print(int: same(found: cell.v, expected: b));
    erg row = Array[NUMBER, 3](); put(a: ins row, i: 1, v: c);
    print(int: same(found: element(a: abs row, i: 1), expected: c));
    erg one = Kind[NUMBER].One(d); erg two = Kind[NUMBER].Two(v: c); erg empty = Kind[NUMBER].Empty;
    print(int: same(found: payload(k: abs one, other: a), expected: d));
    print(int: same(found: payload(k: abs two, other: a), expected: c));
    print(int: same(found: payload(k: abs empty, other: a), expected: a));
    erg own = Own[NUMBER] { v: a, o: Option[NUMBER].None, };
    erg full = Own[NUMBER] { v: a, o: Option[NUMBER].Some(d), };
    print(int: same(found: option(o: abs own), expected: a));
    print(int: same(found: option(o: abs full), expected: d));
    print(int: same(found: inner(v: d), expected: d));
    print(int: same(found: ended(c: dat cell), expected: b));
    println(int: marked(v: a));
    return 0;
}
";

fn assert_reads(number: &str, literals: [&str; 4]) {
    let mut program = READS.replace("NUMBER", number);
    for (name, literal) in ["= A;", "= B;", "= C;", "= D;"].iter().zip(literals) {
        program = program.replace(name, &format!("= {literal};"));
    }
    assert_prints(number, &program, "1111111111114");
}

/// REQ-COPY-0032
#[test]
fn an_integer_is_read_as_a_value() {
    for number in ["Int", "Usize", "u8", "u16", "u32", "u64"] {
        assert_reads(number, ["2", "3", "4", "5"]);
    }
    for number in ["Int", "i8", "i16", "i32", "i64"] {
        assert_reads(number, ["-2", "3", "-4", "5"]);
    }
}

/// REQ-COPY-0032
#[test]
fn a_float_is_read_as_a_value() {
    assert_reads("f32", ["2.5f32", "-3.25f32", "4.0f32", "0.5f32"]);
    assert_reads("f64", ["2.5", "-3.25", "4.0", "0.5"]);
}

/// A module makes views of what it is given, so no module gives it a number.
///
/// REQ-VIEW-0016
#[test]
fn a_number_is_given_to_no_view_of_another_module() {
    let lib = "\"\"\"A library.\"\"\"
open struct Seen[T] { abs x: T, n: Int, }
open verb see[T](abs a: T) -> Int { erg s = Seen[T] { x: a, n: 1, }; return s.n; }
open verb again[T](abs a: T) -> Int { return see(a: abs a); }
";
    for body in [
        "println(int: lib::see(a: abs n));",
        "println(int: lib::again(a: abs n));",
        "erg s = lib::Seen[Int] { x: n, n: 1, };",
    ] {
        let main = format!("import {{ lib, }};\nverb main() {{ erg n = 4; {body} }}\n");
        let error = check_error(&[("src/main.act", main.as_str()), ("src/lib/lib.act", lib)]);
        assert!(error.contains("src/main.act: error[E1147] at 2:"), "{body}: {error}");
    }
}

/// A type that views itself with a larger type argument has instances without end, and the search
/// for the view of a scalar builds none of them.
///
/// REQ-VIEW-0016
#[test]
fn a_type_that_views_larger_ones_of_its_own_is_finite() {
    let lib = "\"\"\"A library.\"\"\"
open struct Row[T] { v: Int, next: Option[abs Row[Option[T]]], }
open verb made[T](abs x: T) -> Int {
    erg row = Row[T] { v: 5, next: Option[abs Row[Option[T]]].None, };
    return row.v;
}
";
    let main = "import { lib, };
struct Phantom[T] { v: Int, }
struct Held[T] { p: Phantom[Held[Option[T]]], v: Int, }
struct Pair[A, B] { v: Int, next: Option[abs Pair[Option[B], Array[A, 2]]], }
enum Kind[T] { One(abs Option[Kind[Option[T]]]), Two(Int), }
struct Left[T] { v: Int, right: Result[abs Right[T], Int], }
struct Right[T] { w: Int, left: Option[abs Left[Option[T]]], }
struct Own[T] { next: Option[abs Own[Option[T]]], erg b: Buffer, }
struct End { own: Own[Int], }
perform Drop for End { verb drop(ins self: End) { println(int: buffer_length(buffer: abs self.own.b)); } }
verb main() -> Int {
    erg outer = lib::Row[Option[Int]] { v: 1, next: Option[abs lib::Row[Option[Option[Int]]]].None, };
    erg row = lib::Row[Int] { v: 2, next: Option[abs lib::Row[Option[Int]]].Some(outer), };
    println(int: case abs row.next { Option.Some(n) => n.v + row.v, Option.None => 0, });
    erg text = \"a\";
    println(int: lib::made(x: abs text));
    erg held = Held[Int] { p: Phantom[Held[Option[Int]]] { v: 3, }, v: 4, };
    erg pair = Pair[Int, u8] { v: 5, next: Option[abs Pair[Option[u8], Array[Int, 2]]].None, };
    erg kind = Kind[Int].Two(6);
    println(int: held.p.v + pair.v + (case abs kind { Kind.One(k) => 0, Kind.Two(n) => n, }));
    erg right = Right[Int] { w: 7, left: Option[abs Left[Option[Int]]].None, };
    erg left = Left[Int] { v: 8, right: Result[abs Right[Int], Int].Ok(right), };
    println(int: case abs left.right { Result.Ok(r) => r.w + left.v, Result.Err(n) => n, });
    erg own = Own[Int] { next: Option[abs Own[Option[Int]]].None, b: Buffer[9], };
    erg end = End { own: own, };
    return 0;
}
";
    let files = [("src/main.act", main), ("src/lib/lib.act", lib)];
    assert_project_prints("types-without-end", &files, "3 5 14 15 9");
}
