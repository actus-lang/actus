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

/// `NUMBER` is the type of number, `A` and `B` are two numbers, and `C` and `D` are `-A` and `-B`.
const BOUND: &str = "
struct Holder[T] { item: T, }
enum Fault { Bad, }
verb id[X](dat x: X) -> X { return x; }
verb look[X](abs x: X) -> Int { return 1; }
verb wrap[X](dat x: X) -> Holder[X] { return Holder[X] { item: x, }; }
verb may[X](dat x: X) -> Result[X, Fault] { return Result[X, Fault].Ok(x); }
verb some[X](dat x: X) -> Option[X] { return Option[X].Some(x); }
verb bound[T: Numeric](erg a: T) -> T { erg c = -a; return id(x: c); }
verb seen[T: Numeric](abs a: T) -> T { erg c = -a; erg d = c; return id(x: d); }
verb given[T: Numeric](dat a: T) -> T { erg c = (-a); return id(x: c); }
verb twice[T: Numeric](erg a: T) -> T { erg c = -(-a); return id(x: c); }
verb called[T: Numeric](erg a: T) -> T { erg c = -id(x: a); return id(x: c); }
verb copied[T: Numeric](erg a: T) -> T { erg c = -copy(value: a); return id(x: c); }
verb field[T: Numeric](erg a: T) -> T { erg c = -wrap(x: a).item; erg h = wrap(x: c); return h.item; }
verb chosen[T: Numeric](erg a: T, erg b: T, erg flag: Bool) -> T {
    erg c = -(if flag { a } else { b }); erg d = if flag { c } else { a }; return id(x: d);
}
verb matched[T: Numeric](erg a: T, erg b: T, erg flag: Bool) -> T {
    erg c = -(case flag { true => a, false => b, });
    erg d = case flag { true => c, false => a, };
    return id(x: d);
}
verb arms[T: Numeric](erg a: T, erg b: T, erg flag: Bool) -> T {
    erg c = if flag { -a } else { -b }; erg o = some(x: c);
    return case dat o { Option.Some(v) => v, Option.None => a, };
}
verb cases[T: Numeric](erg a: T, erg b: T, erg flag: Bool) -> T {
    erg c = case flag { true => -a, false => -b, }; erg r = may(x: c);
    return case dat r { Result.Ok(v) => v, Result.Err(_) => a, };
}
verb looped[T: Numeric](erg a: T) -> T { erg c = a; loop { erg d = -a; c = id(x: d); break; } return c; }
verb looked[T: Numeric](erg a: T) -> Int { erg c = -a; return look(x: abs c); }
verb same(erg found: NUMBER, erg expected: NUMBER) -> Int {
    if found < expected { return 0; }
    if expected < found { return 0; }
    return 1;
}
verb main() -> Int {
    erg a: NUMBER = A; erg b: NUMBER = B; erg c: NUMBER = C; erg d: NUMBER = D;
    print(int: same(found: bound(a: a), expected: c));
    print(int: same(found: seen(a: a), expected: c));
    print(int: same(found: given(a: a), expected: c));
    print(int: same(found: twice(a: a), expected: a));
    print(int: same(found: called(a: b), expected: d));
    print(int: same(found: copied(a: b), expected: d));
    print(int: same(found: field(a: a), expected: c));
    print(int: same(found: chosen(a: a, b: b, flag: true), expected: c));
    print(int: same(found: chosen(a: a, b: b, flag: false), expected: a));
    print(int: same(found: matched(a: a, b: b, flag: true), expected: c));
    print(int: same(found: matched(a: a, b: b, flag: false), expected: a));
    print(int: same(found: arms(a: a, b: b, flag: true), expected: c));
    print(int: same(found: arms(a: a, b: b, flag: false), expected: d));
    print(int: same(found: cases(a: a, b: b, flag: true), expected: c));
    print(int: same(found: cases(a: a, b: b, flag: false), expected: d));
    print(int: same(found: looped(a: a), expected: c));
    println(int: looked(a: a));
    return 0;
}
";

/// A binding without a written type that an operator's value initialises is a number of the
/// operand's type, so it is handed on to a generic verb, bound again, chosen by a conditional
/// and placed in a field or a payload like any number of the type parameter. The compiler ended
/// on each of these verbs: "type `T` reached semantic analysis unresolved".
///
/// BUG-0285, REQ-TYPE-0047
#[test]
fn a_binding_of_a_negated_number_is_handed_on_as_a_number() {
    let numbers = [
        ("Int", ["7", "-3", "-7", "3"]),
        ("i8", ["7", "-3", "-7", "3"]),
        ("i16", ["7", "-3", "-7", "3"]),
        ("i32", ["7", "-3", "-7", "3"]),
        ("i64", ["7", "-3", "-7", "3"]),
        ("f32", ["2.5f32", "-0.5f32", "-2.5f32", "0.5f32"]),
        ("f64", ["2.5", "-0.5", "-2.5", "0.5"]),
    ];
    for (number, literals) in numbers {
        let mut program = BOUND.replace("NUMBER", number);
        for (name, literal) in ["= A;", "= B;", "= C;", "= D;"].iter().zip(literals) {
            program = program.replace(name, &format!("= {literal};"));
        }
        assert_prints(number, &program, "11111111111111111");
    }
}

/// An owner that a generic verb writes with its type parameter holds, in each instance, a
/// number of the type of the instance.
///
/// REQ-TYPE-0047, REQ-CG-0048
#[test]
fn an_owner_written_with_a_type_parameter_has_the_type_of_the_instance() {
    let program = "
verb kept[T: Numeric](dat x: T) -> T { erg r: T = x; return r; }
verb chosen[T: Numeric](dat x: T, erg c: Bool) -> T {
    erg r: T = if c { -x } else { x };
    return r;
}
verb copied[T: Numeric](abs x: T, erg k: Int) -> T {
    erg r: T = case k { 0 => copy(value: abs x), _ => copy(value: abs x), };
    return r;
}
verb main() -> Int {
    erg low: i8 = -7;
    erg high: u8 = 249;
    println(int: kept(x: low) as Int);
    println(int: chosen(x: low, c: false) as Int);
    println(int: chosen(x: low, c: true) as Int);
    println(int: copied(x: abs low, k: 0) as Int);
    println(int: copied(x: abs high, k: 1) as Int);
    return 0;
}
";
    assert_prints("owners of a type parameter", program, "-7 -7 7 -7 249");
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
