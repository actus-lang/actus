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
