//! The instances of one generic verb: each is the action for the types that it
//! is given, so the role methods that it calls, the generic verbs that it
//! calls and the values that it makes are its own (ADR-0068). Every program
//! runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, assert_stops};

/// `Small` and `Large` perform `Tell`, and what they tell lies at other places.
const TELL: &str = "
struct Small { n: Int, }
struct Large { pad: Array[Int, 20000], n: Int, erg b: Buffer, }
role Tell { verb tell(abs self: Self) -> Int; verb raise(ins self: Self, erg by: Int); }
perform Tell for Small {
    verb tell(abs self: Small) -> Int { return self.n; }
    verb raise(ins self: Small, erg by: Int) { self.n += by; }
}
perform Tell for Large {
    verb tell(abs self: Large) -> Int { return self.n + buffer_length(buffer: abs self.b) * 100; }
    verb raise(ins self: Large, erg by: Int) { self.n += by * 2; }
}
";

fn assert_tells(label: &str, program: &str, expected: &str) {
    assert_prints(label, &format!("{TELL}{program}"), expected);
}

/// REQ-TYPE-0041
#[test]
fn a_call_of_a_role_method_is_the_one_of_the_type_of_the_instance() {
    let program = "
verb show[T: Tell](abs t: T) -> Int { return tell(self: abs t); }
verb lift[T: Tell](ins t: T) -> Int { raise(self: ins t, by: 5); return tell(self: abs t); }
verb outer[U: Tell](abs t: U) -> Int { erg first = show(t: abs t); return first * 10 + show(t: abs t); }
verb both[A: Tell, B: Tell](abs a: A, abs b: B) -> Int {
    return if tell(self: abs a) > 100 { tell(self: abs b) } else { tell(self: abs b) + 1000 };
}
verb main() -> Int {
    erg s = Small { n: 3, };
    erg l = Large { pad: Array[Int, 20000](), n: 4, b: Buffer[2], };
    println(int: show(t: abs s)); println(int: show(t: abs l));
    println(int: outer(t: abs l)); println(int: outer(t: abs s));
    println(int: both(a: abs s, b: abs l)); println(int: both(a: abs l, b: abs s));
    println(int: lift(t: ins l)); println(int: lift(t: ins s));
    return 0;
}
";
    assert_tells("methods", program, "3 204 2244 33 1204 3 214 8");
}

/// A generic verb without written type arguments, called with several types
/// of the parameters of one caller, also by another name and in an arm.
///
/// REQ-CG-0035
#[test]
fn each_call_reaches_the_instance_for_its_own_types() {
    let program = "
struct Pair[A, B] { erg a: A, erg b: B, }
verb size[T](abs t: T) -> Int { return size_of[T]() as Int; }
verb sizes[X, Y](abs x: X, abs y: Y) -> Int { return size(t: abs x) * 100 + size(t: abs y); }
verb swap[A, B](dat p: Pair[A, B]) -> Pair[B, A] {
    erg x = p.a; erg y = p.b;
    return Pair[B, A] { a: y, b: x, };
}
verb twice[A, B](dat p: Pair[A, B]) -> Pair[A, B] { erg q = swap(p: dat p); return swap(p: dat q); }
verb chosen[X, Y](abs x: X, abs y: Y, erg k: Int) -> Int {
    return if k > 0 { size(t: abs x) } else { size(t: abs y) };
}
verb main() -> Int {
    erg byte = 1u8;
    erg number = 5u32;
    println(int: sizes(x: abs byte, y: abs number)); println(int: sizes(x: abs number, y: abs byte));
    erg made = Pair[Small, Int] { a: Small { n: 7, }, b: 2, };
    erg t = twice(p: dat made);
    println(int: t.a.n * 10 + t.b);
    println(int: chosen(x: abs byte, y: abs number, k: 1)); println(int: chosen(x: abs byte, y: abs number, k: 0));
    return 0;
}
";
    assert_tells("calls", program, "104 401 72 1 4");
}

/// REQ-CG-0035
#[test]
fn a_constant_parameter_is_handed_on_through_two_verbs() {
    let program = "
verb last[M: Usize](abs x: Array[Int, M]) -> Int { return x[M as Int - 1]; }
verb inner[K: Usize](abs x: Array[Int, K]) -> Int { return last(x: abs x); }
verb outer[N: Usize](abs x: Array[Int, N]) -> Int { return inner(x: abs x) + inner[N](x: abs x); }
verb main() -> Int {
    erg a = Array[Int, 3](); erg b = Array[Int, 40]();
    a[2] = 5; b[39] = 100;
    println(int: outer(x: abs a)); println(int: outer(x: abs b));
    return 0;
}
";
    assert_tells("constants", program, "10 200");
}

/// The values that nothing holds in the body of each instance end once.
///
/// REQ-TYPE-0041, REQ-CLEAN-0040
#[test]
fn every_instance_releases_the_values_that_it_makes() {
    let program = "
struct Node { erg id: Int, erg b: Buffer, }
perform Drop for Node { verb drop(ins self: Node) { println(int: 0 - self.id); } }
verb node(erg id: Int) -> Node { return Node { id: id, b: Buffer[4], }; }
verb make[T](abs t: T, erg id: Int) -> Int { node(id: id); return node(id: id + 1).id; }
verb twice[T, U](abs t: T, abs u: U, erg id: Int) -> Int { return make(t: abs t, id: id) + make(t: abs u, id: id + 10); }
verb main() -> Int {
    erg s = Small { n: 3, }; erg b = Buffer[3];
    println(int: twice(t: abs s, u: abs b, id: 1));
    println(int: twice(t: abs b, u: abs s, id: 21));
    return 0;
}
";
    assert_tells("temporaries", program, "-1 -2 -11 -12 14 -21 -22 -31 -32 54");
}

/// Two performances of a role, and two drop contracts, for two types of one
/// generic declaration.
///
/// REQ-TYPE-0041
#[test]
fn a_role_is_performed_for_two_types_of_one_declaration() {
    let program = "
struct Row[T] { erg v: T, n: Int, }
perform Drop for Row[Int] { verb drop(ins self: Row[Int]) { println(int: 0 - self.n); } }
perform Drop for Row[Buffer] { verb drop(ins self: Row[Buffer]) { println(int: 0 - 1000 - self.n); } }
perform Tell for Row[Int] {
    verb tell(abs self: Row[Int]) -> Int { return self.n; }
    verb raise(ins self: Row[Int], erg by: Int) { self.n += by; }
}
perform Tell for Row[Buffer] {
    verb tell(abs self: Row[Buffer]) -> Int { return self.n + buffer_length(buffer: abs self.v); }
    verb raise(ins self: Row[Buffer], erg by: Int) { self.n += by * 2; }
}
verb show[T: Tell](ins t: T) -> Int { raise(self: ins t, by: 1); return tell(self: abs t); }
verb main() -> Int {
    erg a = Row[Int] { v: 3, n: 1, }; erg b = Row[Buffer] { v: Buffer[9], n: 2, };
    println(int: tell(self: abs a)); println(int: tell(self: abs b));
    println(int: show(t: ins a)); println(int: show(t: ins b));
    return 0;
}
";
    assert_tells("performances", program, "1 11 2 13 -1004 -2");
}

/// A drop contract is one of an instance: the value of a `Row[Int]` that an assignment replaces
/// ends with it, in a binding, a field, an element and a generic verb, and a `Row[Bool]` ends
/// without it.
///
/// REQ-CLEAN-0102, REQ-CLEAN-0066
/// GitHub issue #375
#[test]
fn a_replaced_value_ends_with_the_contract_of_its_instance() {
    let program = "
struct Row[T] { erg v: T, n: Int, }
struct Holds[T] { erg row: Row[T], }
perform Drop for Row[Int] { verb drop(ins self: Row[Int]) { println(int: 0 - self.n); } }
verb replace[T](dat old: Row[T], dat new: Row[T]) { erg o = old; o = new; println(int: o.n); }
verb whole() {
    erg o = Row[Int] { v: 1, n: 1, }; o = Row[Int] { v: 1, n: 2, }; println(int: 100);
    erg h = Holds[Int] { row: Row[Int] { v: 1, n: 3, }, }; h.row = Row[Int] { v: 1, n: 4, };
    println(int: 200);
}
verb others() {
    erg o = Row[Bool] { v: true, n: 5, }; o = Row[Bool] { v: true, n: 6, };
    erg h = Holds[Bool] { row: Row[Bool] { v: true, n: 7, }, }; h.row = o; println(int: h.row.n);
}
verb main() -> Int {
    whole(); others();
    erg a = Array[Row[Int], 1](); a[0] = Row[Int] { v: 1, n: 8, }; a[0] = Row[Int] { v: 1, n: 9, };
    replace[Int](old: dat Row[Int] { v: 1, n: 10, }, new: dat Row[Int] { v: 1, n: 11, });
    replace[Bool](old: dat Row[Bool] { v: true, n: 12, }, new: dat Row[Bool] { v: true, n: 13, });
    return 0;
}
";
    assert_prints("replaced", program, "-1 100 -3 200 -4 -2 6 0 -8 -10 11 -11 13 -9");
}

/// The instance that has the contract is the one of a declaration of another module, wherever the
/// contract is written.
///
/// REQ-CLEAN-0102
/// GitHub issue #375
#[test]
fn a_replaced_value_of_another_module_ends_with_the_contract_of_its_instance() {
    let contract = "perform Drop for Row[Int] {
    verb drop(ins self: Row[Int]) { println(int: 0 - self.n); }
}
";
    let library = "\"\"\"Rows.\"\"\"
\"\"\"A row.\"\"\"
open struct Row[T] { erg v: T, n: Int, }
\"\"\"A row with the number `n`.\"\"\"
open verb row[T](dat v: T, erg n: Int) -> Row[T] { return Row[T] { v: v, n: n, }; }
";
    let main = "import { open library };
verb main() -> Int {
    erg o = row(v: dat 1, n: 1); o = row(v: dat 1, n: 2);
    erg p = row(v: dat true, n: 3); p = row(v: dat true, n: 4);
    println(int: o.n + p.n);
    return 0;
}
";
    let with = |source: &str| format!("{source}{contract}");
    for (label, library, main) in [
        ("contract-there", with(library), main.to_owned()),
        ("contract-here", library.to_owned(), with(main)),
    ] {
        let files = [("src/main.act", main.as_str()), ("src/library.act", library.as_str())];
        assert_project_prints(label, &files, "-1 6 -2");
    }
}

/// A type argument that no field has is held by nobody: the paths of a conditional may end a
/// `Row[Buffer]` apart. The type may name a larger one of its own declaration there.
///
/// REQ-CLEAN-0103
/// GitHub issue #376
#[test]
fn a_type_argument_that_nothing_holds_is_no_resource() {
    let program = "
struct Row[T] { n: Int, }
struct Grown[T] { erg v: T, erg row: Row[Grown[Row[T]]], }
struct Twin[T] { erg v: T, erg rows: Array[Row[Twin[Twin[T]]], 2], }
verb eat[T](dat r: Row[T]) -> Bool { return r.n == 1; }
verb either[T](dat o: Row[T], erg c: Bool) -> Int {
    abs v = ref if c { Row[T] { n: 2, } } else { o }; return v.n;
}
verb grown(erg n: Int) -> Grown[Int] {
    return Grown[Int] { v: n, row: Row[Grown[Row[Int]]] { n: n, }, };
}
verb twin(erg n: Int) -> Twin[Int] {
    return Twin[Int] { v: n, rows: Array[Row[Twin[Twin[Int]]], 2](), };
}
verb main() -> Int {
    erg c = true; erg o = Row[Buffer] { n: 1, };
    if c && eat(r: dat o) { println(int: 10); }
    println(int: either(o: dat Row[Buffer] { n: 3, }, c: c));
    println(int: either(o: dat Row[Buffer] { n: 3, }, c: false));
    erg g = grown(n: 4); abs a = ref if c { grown(n: 5) } else { g }; println(int: a.v + a.row.n);
    erg t = twin(n: 6); abs b = ref if c { t } else { twin(n: 7) }; println(int: b.v);
    return 0;
}
";
    assert_prints("named", program, "10 2 3 10 6");
}

/// Two instances make one call in two bodies: the drop contract of `Link` ends values through one
/// of them, and the other is the one whose method makes a `Link`.
///
/// REQ-TYPE-0041, REQ-CLEAN-0092
#[test]
fn a_contract_calls_the_method_of_its_own_instance() {
    let program = "
struct Link { erg n: Int, }
role Go { verb go(abs self: Self) -> Int; }
struct First { n: Int, }
struct Other { n: Int, }
perform Go for First { verb go(abs self: First) -> Int { erg l = Link { n: 4, }; return l.n; } }
perform Go for Other { verb go(abs self: Other) -> Int { return self.n; } }
verb any[T: Go](abs t: T) -> Int { return go(self: abs t); }
perform Drop for Link {
    verb drop(ins self: Link) { erg o = Other { n: 8, }; println(int: any(t: abs o)); }
}
verb main() -> Int {
    erg f = First { n: 1, };
    println(int: any(t: abs f));
    return 0;
}
";
    assert_prints("contract", program, "8 4");
}

/// The role of a view belongs to the participant, and not to its type: a view performs what its
/// type performs.
///
/// REQ-TYPE-0042
#[test]
fn a_view_performs_what_its_type_performs() {
    let program = "
verb show[X: Tell](abs x: X) -> Int { return tell(self: abs x); }
verb again[X: Tell](abs x: X) -> Int { return show(x: abs x) + 1; }
verb pick(abs a: Small, erg k: Int) -> Option[abs Small] {
    if k == 0 { return Option[abs Small].None; }
    return Option[abs Small].Some(a);
}
verb main() -> Int {
    erg s = Small { n: 3, };
    erg o = Option[abs Small].Some(s);
    println(int: case abs o { Option.Some(x) => again(x: abs x), Option.None => 0, });
    erg p = pick(a: abs s, k: 1);
    case abs p { Option.Some(x) => { println(int: show(x: abs x)); }, Option.None => {}, };
    abs v = ref s;
    println(int: show(x: abs v));
    return 0;
}
";
    assert_tells("views", program, "4 3 3");
}

const LIBRARY: &str = r#""""Verbs of a role."""
open role Tell { verb tell(abs self: Self) -> Int; }
struct Cell { n: u16, }
open verb show[T: Tell](abs t: T) -> Int { return tell(self: abs t); }
open verb outer[U: Tell](abs t: U) -> Int { return show(t: abs t) * 10 + show(t: abs t); }
open verb both[A: Tell, B: Tell](abs a: A, abs b: B) -> Int {
    return outer(t: abs a) * 1000 + pair(x: abs b, y: abs a);
}
open verb ends[T](dat v: T) -> Int { return hold(v: dat v) * 10 + hold(v: dat Cell { n: 1u16, }); }
verb hold[T](dat v: T) -> Int { return size_of[T]() as Int; }
verb pair[A: Tell, B: Tell](abs x: A, abs y: B) -> Int { return tell(self: abs x); }
"#;

/// REQ-TYPE-0041, REQ-CG-0035
#[test]
fn the_instances_of_the_verbs_of_another_module_are_their_own() {
    let main = r#"import { lib, };
struct Small { n: Int, }
struct Wide { n: u64, }
struct Large { pad: Array[Int, 20000], n: Int, }
perform lib::Tell for Small { verb tell(abs self: Small) -> Int { return self.n; } }
perform lib::Tell for Large { verb tell(abs self: Large) -> Int { return self.n; } }
verb local[T: lib::Tell](abs t: T) -> Int { return lib::outer(t: abs t); }
verb main() -> Int {
    erg s = Small { n: 3, };
    erg l = Large { pad: Array[Int, 20000](), n: 4, };
    println(int: local(t: abs s)); println(int: local(t: abs l));
    println(int: lib::both(a: abs s, b: abs l)); println(int: lib::both(a: abs l, b: abs s));
    println(int: lib::ends(v: dat Wide { n: 4u64, }) + lib::ends(v: 1u8));
    return 0;
}
"#;
    let files = [("src/main.act", main), ("src/lib/lib.act", LIBRARY)];
    checked_runs::assert_project_prints("instances", &files, "33 44 33004 44003 94");
}

/// REQ-VIEW-0115, REQ-TYPE-0041
#[test]
fn a_value_that_holds_a_view_goes_through_generic_verbs() {
    let source = "
struct S { n: Int, erg b: Buffer, }
struct K { abs seen: S, n: Int, }
struct Held[T] { erg value: T, n: Int, }
verb wrap[T](dat v: T) -> Held[T] { return Held[T] { value: v, n: 4, }; }
verb same[T](dat v: T) -> T { return v; }
verb put[T](ins h: Held[T], dat v: T) { h.value = v; }
verb some[T](dat v: T) -> Option[T] { return Option[T].Some(v); }
verb outer[T](dat v: T, dat w: T) -> Held[T] {
    erg h = wrap(v: dat v);
    put(h: ins h, v: dat w);
    return h;
}
verb see(abs k: K) -> Int { return k.seen.n * 10 + k.n; }
verb main() -> Int {
    erg s = S { n: 3, b: Buffer[3], };
    erg t = S { n: 5, b: Buffer[3], };
    erg h = wrap(v: dat K { seen: s, n: 1, });
    println(int: see(k: abs h.value));
    put(h: ins h, v: dat K { seen: t, n: 2, });
    println(int: see(k: abs h.value));
    erg k = same(v: dat K { seen: s, n: 3, });
    println(int: see(k: abs k));
    erg o = some(v: dat K { seen: t, n: 4, });
    println(int: case abs o { Option.Some(x) => see(k: abs x), Option.None => 0, });
    erg both = outer(v: dat K { seen: s, n: 5, }, w: dat K { seen: t, n: 6, });
    println(int: see(k: abs both.value) + both.n);
    return 0;
}
";
    assert_prints("generic-views", source, "31 52 33 54 60");
}

/// A role method and a generic verb may have one name: the receiver tells which a call means.
/// REQ-TYPE-0041
#[test]
fn a_role_method_has_the_name_of_a_generic_verb() {
    let source = "
struct S { n: Int, }
role Go { verb go(abs self: Self) -> Int; }
perform Go for S { verb go(abs self: S) -> Int { return self.n + 100; } }
verb go[T](dat v: T) -> Int { return 7; }
verb both[T: Go](abs a: T, dat b: T) -> Int { return go(self: abs a) * 10 + go(v: dat b); }
verb main() -> Int {
    erg s = S { n: 1, };
    println(int: go(self: abs s));
    println(int: both(a: abs s, b: dat S { n: 2, }));
    println(int: go(v: dat s));
    return 0;
}
";
    assert_prints("same-name", source, "101 1017 7");
}

/// REQ-TYPE-0047
#[test]
fn a_generic_call_gives_another_one_its_type() {
    let source = "
struct R[X] { erg x: X, n: Int, }
role Tell { verb tell(abs self: Self) -> Int; }
perform Tell for Buffer { verb tell(abs self: Buffer) -> Int { return buffer_length(buffer: abs self); } }
verb id[X](dat x: X) -> X { return x; }
verb lend[X](dat x: X) -> R[X] { return R[X] { x: x, n: 2, }; }
verb opened[Y](dat o: R[Y]) -> Y { erg y = o.x; return y; }
verb some[X](dat x: X) -> Option[X] { return Option[X].Some(x); }
verb or[Y](dat o: Option[Y], dat d: Y) -> Y { return case dat o { Option.Some(v) => v, Option.None => d, }; }
verb both[Z](dat z: Z) -> Z { return opened(o: dat lend(x: dat id(x: dat z))); }
verb show[X: Tell](abs x: X) -> Int { return tell(self: abs x); }
verb main() -> Int {
    println(int: id(x: id(x: id(x: 4))));
    println(int: opened(o: dat lend(x: 5)));
    println(int: opened(o: dat lend[Int](x: 6)) + opened[Int](o: dat lend(x: 1)));
    println(int: or(d: 7, o: dat some(x: 8)));
    println(int: both(z: 9) + lend(x: dat lend(x: 5)).x.n);
    erg four = 4;
    println(int: id(x: id(x: four) + 1) + id(x: -id(x: four)) + id(x: (four * 2)));
    println(int: if id(x: four > 3) { 1 } else { 0 });
    println(int: id(x: 1 + 2));
    erg wide: u8 = id(x: id(x: 200u8));
    println(int: wide as Int);
    erg bytes = Buffer[3];
    erg made = both(z: dat bytes);
    println(int: show(x: abs made));
    return 0;
}
";
    assert_prints("nested-generic-calls", source, "4 5 7 8 11 9 1 3 200 3");
}

/// REQ-MOD-0030
#[test]
fn a_constant_parameter_stands_before_a_constant_of_its_name() {
    let source = "
const N: Int = 9;
struct Row[N: Usize] { a: Array[Int, N], }
verb f[N: Usize](abs a: Array[Int, N]) -> Int { return N as Int + g(); }
verb h[N: Usize](abs r: Row[N]) -> Int { return f(a: abs r.a) + N as Int; }
verb g() -> Int { return N; }
verb main() -> Int {
    erg a = Array[Int, 5]();
    println(int: f(a: abs a));
    erg r = Row[3] { a: Array[Int, 3](), };
    println(int: h(r: abs r));
    return 0;
}
";
    assert_prints("constant-parameter", source, "14 15");
}

/// REQ-TYPE-0048
#[test]
fn a_generic_verb_asks_for_the_size_of_what_it_is_given() {
    let source = "
struct Row[X] { erg x: X, }
verb row[X](abs x: X) -> Int { return size_of[Row[X]]() as Int * 10 + align_of[Row[X]]() as Int; }
verb again[X](abs x: X) -> Int { return row(x: abs x) + size_of[X]() as Int; }
verb main() -> Int {
    println(int: row(x: abs 3u8));
    println(int: again(x: abs 3));
    println(int: size_of[Row[Row[u64]]]() as Int);
    return 0;
}
";
    assert_prints("sizes", source, "11 48 8");
}

/// REQ-CG-0047
#[test]
fn every_instance_has_a_name_of_its_own() {
    let source = "
struct A { x: u8, }
struct A_B { x: u16, }
struct B_C { x: u32, }
struct C { x: u64, }
struct Row[X] { erg x: X, }
struct Row_Int_ { x: u8, }
verb sz[X, Y](abs x: X, abs y: Y) -> Int { return size_of[X]() as Int * 10 + size_of[Y]() as Int; }
verb outer[X, Y](abs x: X, abs y: Y) -> Int { return sz(x: abs x, y: abs y); }
verb one[X](abs x: X) -> Int { return size_of[X]() as Int; }
verb one__Int(abs x: Int) -> Int { return 77; }
verb copy__A(abs value: A) -> Int { return 5; }
verb main() -> Int {
    erg a = A { x: 1u8, }; erg b = A_B { x: 1u16, }; erg c = B_C { x: 1u32, }; erg d = C { x: 1u64, };
    println(int: sz(x: abs a, y: abs c)); println(int: sz(x: abs b, y: abs d));
    println(int: outer(x: abs a, y: abs c)); println(int: outer(x: abs b, y: abs d));
    erg r = Row[Int] { x: 1, }; erg s = Row_Int_ { x: 1u8, };
    println(int: one(x: abs r)); println(int: one(x: abs s));
    println(int: one(x: abs 3)); println(int: one__Int(x: abs 3)); println(int: copy__A(value: abs a));
    return 0;
}
";
    assert_prints("instance-names", source, "14 28 14 28 4 1 4 77 5");
}

/// The length of a buffer is a part of the body of an instance.
///
/// REQ-TYPE-0041
#[test]
fn a_length_is_a_part_of_an_instance() {
    let source = "
struct Held { erg bytes: Buffer, }
verb same[T](dat x: T) -> T { return x; }
verb four[T](abs x: T) -> Int { return 4; }
verb filled[T](abs x: T) -> Buffer { return Buffer[four(x: abs x) + 1]; }
verb row[N: Usize](abs cells: Array[Int, N]) -> Buffer { return Buffer[N as Int]; }
verb main() -> Int {
    erg a = Buffer[same(x: 2)];
    erg b = Held { bytes: Buffer[same[Int](x: 3)], };
    erg c = filled(x: 4u8);
    erg cells = Array[Int, 6]();
    erg d = row(cells: abs cells);
    println(int: buffer_length(buffer: abs a));
    println(int: buffer_length(buffer: abs b.bytes));
    println(int: buffer_length(buffer: abs c));
    println(int: buffer_length(buffer: abs d));
    return 0;
}
";
    assert_prints("instance-lengths", source, "2 3 5 6");
}

/// The read of a const generic parameter is a `Usize` in the instance, as in the verb that is
/// written: held by an owner without a written type, beside another `Usize`, as an operand, a
/// value of a conditional, an argument and a view.
///
/// REQ-CG-0059
#[test]
fn a_const_generic_parameter_keeps_its_type_in_an_instance() {
    let source = "
const SIZE: Usize = 7u64 as Usize;
verb same[T](erg v: T) -> T { return v; }
verb held[N: Usize](abs a: Array[Int, N]) -> Usize { erg n = N; return n; }
verb chosen[N: Usize](abs a: Array[Int, N], erg c: Int) -> Usize {
    erg n = case c { 0 => N, 1 => { N; }, _ => SIZE, };
    return if c == 3 { N } else { n };
}
verb computed[N: Usize](abs a: Array[Int, N]) -> Usize { return N * 2 + 1 - N / N; }
verb large[N: Usize](abs a: Array[Int, N]) -> Usize { return N * 3000000000 / 3000000000; }
verb observed[N: Usize](abs a: Array[Int, N]) -> Usize { abs w = ref N; return copy(value: abs N) + same(v: N) + w; }
verb shifted[N: Usize](abs a: Array[Int, N]) -> Int { return 64 >> N; }
verb main() -> Int {
    erg a = Array[Int, 4]();
    erg b = Array[Int, 5]();
    println(int: held(a: abs a) as Int * 10 + held(a: abs b) as Int);
    println(int: chosen(a: abs a, c: 0) as Int * 100 + chosen(a: abs b, c: 1) as Int * 10 + chosen(a: abs a, c: 2) as Int);
    println(int: chosen(a: abs b, c: 3) as Int);
    println(int: computed(a: abs a) as Int);
    println(int: large(a: abs b) as Int);
    println(int: observed(a: abs a) as Int);
    println(int: shifted(a: abs a) * 10 + shifted(a: abs b));
    return 0;
}
";
    assert_prints("instance-const-values", source, "45 457 5 8 5 12 42");
}

/// An instance is judged by the types of the written verb, not by the numbers that it is made
/// of: a branch that an instance never enters may hold a difference below zero, an index past
/// the end, a shift by too many bits or a cast that does not fit.
///
/// REQ-CG-0066
#[test]
fn a_branch_that_an_instance_never_enters_may_hold_any_number() {
    let source = "
verb rest[N: Usize](abs a: Array[Int, N]) -> Int { if N > 2 { return (N - 3) as Int; } return 9; }
verb last[N: Usize](abs a: Array[Int, N]) -> Int { if N > 2 { return a[2] + a[N - 2]; } return 9; }
verb case_of[N: Usize](abs a: Array[Int, N]) -> Int {
    return case N > 2 { true => (N - 3) as Int, false => (3 - N) as Int, };
}
verb wide[N: Usize](abs a: Array[Int, N]) -> Int { if N < 2 { return 1 << (N + 29); } return 9; }
verb narrow[N: Usize](abs a: Array[Int, N]) -> Int { if N < 2 { return (N as u1) as Int; } return 9; }
verb below[N: Usize](abs a: Array[Int, N]) -> Int { if N > 9 { erg k = -N; return k as Int; } return 9; }
verb main() -> Int {
    erg a = Array[Int, 1]();
    erg b = Array[Int, 4]();
    b[2] = 7;
    println(int: rest(a: abs a) * 10 + rest(a: abs b));
    println(int: last(a: abs a) * 100 + last(a: abs b));
    println(int: case_of(a: abs a) * 10 + case_of(a: abs b));
    println(int: wide(a: abs a) / 1000000 + wide(a: abs b));
    println(int: narrow(a: abs a) * 10 + narrow(a: abs b));
    println(int: below(a: abs a) * 10 + below(a: abs b));
    return 0;
}
";
    assert_prints("instance-unreached", source, "91 914 21 1082 19 99");
}

/// REQ-CG-0066
#[test]
fn a_branch_that_an_instance_enters_is_stopped_by_the_check_of_the_run() {
    let reached = [
        ("(N - 3) as Int", "integer overflow"),
        ("(-N) as Int", "integer overflow"),
        ("a[2]", "index out of bounds"),
        ("1 << (N * 33)", "shift count out of range"),
        ("((N + 1) as u1) as Int", "integer value out of range"),
    ];
    for (index, (value, message)) in reached.into_iter().enumerate() {
        let source = format!(
            "verb reached[N: Usize](abs a: Array[Int, N]) -> Int {{ return {value}; }}\n\
             verb main() -> Int {{\n    erg a = Array[Int, 1]();\n    println(int: 5);\n    \
             println(int: reached(a: abs a));\n    return 0;\n}}\n"
        );
        assert_stops(&format!("instance-reached-{index}"), &source, ("5", message));
    }
}

/// A literal that the author wrote is judged where it stands, in the generic verb as elsewhere.
///
/// REQ-CG-0066
#[test]
fn a_written_number_of_a_generic_verb_is_judged_in_the_verb() {
    let error = checked_runs::check_error(&[(
        "src/main.act",
        "verb narrow[N: Usize](abs a: Array[Int, N]) -> Int { return (300 as u8) as Int; }\n\
         verb main() -> Int { erg a = Array[Int, 1](); return narrow(a: abs a); }\n",
    )]);
    assert!(error.contains("E1091"), "{error}");
}
