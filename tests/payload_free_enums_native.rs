//! An enum whose variants carry nothing is one word. It is an owner like every
//! other enum: its drop contract runs, and it takes part in a role.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-CLEAN-0027, REQ-CLEAN-0007
#[test]
fn the_drop_contract_of_an_enum_without_payloads_runs() {
    let source = "
enum Gate { Open, Shut, }
struct Wall { erg gate: Gate, n: Int, }
perform Drop for Gate {
    verb drop(ins self: Gate) { println(int: case abs self { Gate.Open => 1, Gate.Shut => 2, }); }
}
verb give(dat g: Gate) -> Gate { return g; }
verb end(dat g: Gate) -> Int { return 5; }
verb run() {
    erg g = Gate.Shut;
    g = Gate.Open;
    erg w = Wall { gate: give(g: dat Gate.Shut), n: 3, };
    erg o = Option[Gate].Some(Gate.Open);
    erg row = Array[Option[Gate], 2]();
    row[1] = Option[Gate].Some(Gate.Shut);
    println(int: end(g: dat g));
    println(int: w.n);
    drop(o);
}
verb main() -> Int { run(); return 0; }
";
    assert_prints("gate-drops", source, "2 1 5 3 1 2 2");
}

/// REQ-CG-0012
#[test]
fn an_enum_without_payloads_is_a_dynamic_object() {
    let source = "
role Says { verb says(abs self: Self, erg n: Int) -> Int; verb twice(abs self: Self) -> Int; }
enum Gate { Open, Shut, }
struct Row { n: Int, m: Int, }
perform Says for Gate {
    verb says(abs self: Gate, erg n: Int) -> Int { return case abs self { Gate.Open => n, Gate.Shut => 2 * n, }; }
    verb twice(abs self: Gate) -> Int { return says(self: abs self, n: 4) * 2; }
}
perform Says for Row {
    verb says(abs self: Row, erg n: Int) -> Int { return self.n + n; }
    verb twice(abs self: Row) -> Int { return self.m * 2; }
}
struct Wall { erg gate: Gate, n: Int, }
verb ask(abs of: dynamic Says) -> Int { return says(self: abs of, n: 3) + twice(self: abs of); }
verb known[T: Says](abs of: T) -> Int { return says(self: abs of, n: 3) + twice(self: abs of); }
verb main() -> Int {
    erg g = Gate.Shut;
    erg r = Row { n: 1, m: 2, };
    erg w = Wall { gate: Gate.Open, n: 1, };
    println(int: ask(of: abs g));
    println(int: ask(of: abs r));
    println(int: ask(of: abs w.gate));
    for erg i: Int in 0..2 { if i == 1 { println(int: says(self: abs g, n: i + 1)); } }
    println(int: known(of: abs g) + known(of: abs w.gate));
    g = Gate.Open;
    println(int: ask(of: abs g));
    return 0;
}
";
    assert_prints("gate-objects", source, "22 8 11 4 33 11");
}

/// What the programs below share: an enum of tags, and a verb that tells the variants apart.
const MODE: &str = "
enum Mode { Idle, Busy, Off, }
verb code(abs m: Mode) -> Int { return case m { Mode.Idle => 1, Mode.Busy => 2, Mode.Off => 3, }; }
";

/// GitHub issue #275.
/// REQ-CG-0069
#[test]
fn a_field_that_observes_an_enum_without_payloads_holds_its_tag() {
    let source = "
struct H { a: u8, abs m: Mode, b: u8, abs n: Mode, }
struct G[T] { abs v: T, n: u8, }
struct Row { m: Mode, h: H, }
role Code { verb coded(abs self: Self) -> Int; }
perform Code for Mode { verb coded(abs self: Mode) -> Int { return code(m: abs self) + 4; } }
verb hold(abs m: Mode, abs n: Mode) -> H { return H { a: 200u8, m: m, b: 100u8, n: n, }; }
verb main() -> Int {
    erg p = Mode.Idle;
    erg q = Mode.Off;
    erg h = hold(m: abs p, n: abs q);
    println(int: h.a as Int + h.b as Int);
    println(int: code(m: abs h.m) * 10 + code(m: abs h.n));
    println(int: coded(self: abs h.n));
    if h.m == Mode.Idle { println(int: 5); }
    erg g = G[Mode] { v: ref q, n: 9u8, };
    println(int: g.n as Int * 10 + code(m: abs g.v));
    erg cells = Array[Mode, 2]();
    cells[1] = Mode.Busy;
    erg row = Row { m: Mode.Busy, h: hold(m: abs cells[1], n: abs p), };
    println(int: code(m: abs row.h.m) * 10 + code(m: abs row.h.n));
    return 0;
}
";
    assert_prints("tag-fields", &format!("{MODE}{source}"), "300 13 7 5 93 21");
}

/// GitHub issue #326.
/// REQ-CG-0069, REQ-CG-0032
#[test]
fn a_payload_that_observes_an_enum_without_payloads_holds_its_tag() {
    let source = "
enum E { N { a: u8, m: abs Mode, }, T(abs Mode, u16, abs Mode), One(abs Mode), Z, }
verb some[T](abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }
verb see(abs o: Option[abs Mode]) -> Int {
    return case o { Option.Some(m) => code(m: abs m), Option.None => 9, };
}
verb told(abs r: Result[abs Mode, abs Mode]) -> Int {
    return case r { Result.Ok(m) => code(m: abs m), Result.Err(m) => 10 * code(m: abs m), };
}
verb all(abs e: E) -> Int {
    return case e {
        E.N { a: a, m: m } => a as Int * 10 + code(m: abs m),
        E.T(x, n, y) => n as Int + code(m: abs x) * 10 + code(m: abs y),
        E.One(m) => code(m: abs m),
        E.Z => 0,
    };
}
verb main() -> Int {
    erg p = Mode.Idle;
    erg q = Mode.Off;
    erg none = Option[abs Mode].None;
    println(int: see(o: abs none));
    erg first = some(t: abs p);
    println(int: see(o: abs first));
    erg last = Option[abs Mode].Some(ref q);
    println(int: see(o: abs last));
    erg ok = Result[abs Mode, abs Mode].Ok(ref p);
    erg err = Result[abs Mode, abs Mode].Err(ref q);
    println(int: told(r: abs ok) + told(r: abs err));
    erg n = E.N(a: 7u8, m: ref q);
    erg t = E.T(ref p, 200u16, ref q);
    erg one = E.One(ref p);
    println(int: all(e: abs n));
    println(int: all(e: abs t));
    println(int: all(e: abs one));
    return 0;
}
";
    assert_prints("tag-payloads", &format!("{MODE}{source}"), "9 1 3 31 73 213 1");
}

/// A comparison reads the tag of an enum that a type argument makes observed, on either side and
/// beside a value, an owner and another observer. The owner is usable afterwards.
/// REQ-VIEW-0125, REQ-CG-0069
#[test]
fn an_observed_enum_without_payloads_is_compared_by_its_tag() {
    let source = "
enum Side { Left, Right, }
struct Mark { abs v: Side, }
struct Cell[T] { v: T, }
struct Nest[T] { c: Cell[T], }
verb bit(erg b: Bool) -> Int { return if b { 1 } else { 0 }; }
verb same(abs s: Side) -> abs Side { return s; }
verb row(abs sides: Array[abs Side, 2], abs c: Cell[abs Side]) -> Int {
    return bit(b: sides[0] == Side.Left) * 10 + bit(b: sides[1] != c.v);
}
verb guarded(abs c: Cell[abs Side], erg n: Int) -> Int {
    return case n { 1 if c.v == Side.Right => 7, _ => 8, };
}
verb main() -> Int {
    erg l = Side.Left; erg r = Side.Right;
    {
        erg c = Cell[abs Side] { v: l, };
        erg n = Nest[abs Side] { c: Cell[abs Side] { v: r, }, };
        erg m = Mark { v: r, };
        println(int: bit(b: c.v == Side.Left) * 10 + bit(b: Side.Left == n.c.v));
        println(int: bit(b: c.v != l) * 10 + bit(b: r == n.c.v));
        println(int: bit(b: m.v == n.c.v) * 10 + bit(b: c.v == m.v));
        println(int: bit(b: same(s: abs r) == n.c.v) * 10 + bit(b: c.v == same(s: abs r)));
        println(int: guarded(c: abs n.c, n: 1) * 10 + guarded(c: abs c, n: 1));
    }
    l = Side.Right;
    println(int: bit(b: l == Side.Right));
    return 0;
}
";
    assert_prints("tag-comparisons", source, "10 1 10 10 78 1");
}
