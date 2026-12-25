use crate::explicit_receiver_parity::assert_outcome;

const GUARDS: &str = "enum Shape { Circle(Int), Dot, } struct F { v: Int, } \
role Rd { verb add(abs self: Self, erg n: Int) -> Int; verb bump(ins self: Self) -> Int; } \
perform Rd for F { verb add(abs self: F, erg n: Int) -> Int { return self.v + n; } \
verb bump(ins self: F) -> Int { self.v = self.v + 1; return self.v; } } ";

fn guarded(guard: &str, parameter: &str) -> String {
    format!(
        "{GUARDS}verb area(abs s: Shape, {parameter}) -> Int {{ return case s {{ \
         Shape.Circle(r) if {guard} => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }} \
         verb main() {{}}"
    )
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0164
#[test]
fn a_guard_cannot_call_a_role_method_that_takes_ins() {
    assert_outcome("ins self", &guarded("bump(self: ins f) > 0", "ins f: F"), "E1062");
}

/// REQ-VIEW-0008, REQ-OWN-0011
#[test]
fn a_guard_can_call_a_role_method_with_a_number_by_value() {
    assert_outcome("number", &guarded("add(self: abs f, n: 1) > 0", "abs f: F"), "accepted");
}

/// REQ-VIEW-0008, REQ-OWN-0011, BUG-0164
#[test]
fn a_guard_can_call_a_role_method_with_only_abs_parameters() {
    let source = "enum Shape { Circle(Int), Dot, } struct F { v: Int, } \
role Rd { verb get(abs self: Self) -> Int; } \
perform Rd for F { verb get(abs self: F) -> Int { return self.v; } } \
verb area(abs s: Shape, abs f: F) -> Int { return case s { \
Shape.Circle(r) if get(self: abs f) > 0 => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }; } \
verb main() {}";
    assert_outcome("abs method", source, "accepted");
}
