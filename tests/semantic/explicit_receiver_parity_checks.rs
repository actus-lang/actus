//! Parity of the explicit receiver call with the method form for the checks
//! that look at a call as an expression position: `case` guards, `?` positions
//! and the bounded and `stack_limit` contracts (ADR-0134, step B0). Each
//! program is written only in the explicit form and must give the outcome
//! that the method form gave when the audit was made.

use crate::explicit_receiver_parity::assert_outcome;

const GUARDS: &str = "enum Shape { Circle(Int), Dot, } struct F { v: Int, } \
role Rd { verb bump(ins self: Self) -> Int; } \
perform Rd for F { verb bump(ins self: F) -> Int { self.v = self.v + 1; return self.v; } } \
verb plain_add(abs self: F, erg n: Int) -> Int { return self.v + n; } \
verb plain_bump(ins self: F) -> Int { self.v = self.v + 1; return self.v; } ";

fn guarded(guard: &str, parameter: &str) -> String {
    format!(
        "{GUARDS}verb area(abs s: Shape, {parameter}) -> Int {{ return case s {{ \
         Shape.Circle(r) if {guard} => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }} \
         verb main() {{}}"
    )
}

/// REQ-VIEW-0008, REQ-OWN-0011
#[test]
fn a_guard_cannot_call_a_plain_verb_that_takes_ins() {
    assert_outcome("ins self", &guarded("plain_bump(self: ins f) > 0", "ins f: F"), "E1062");
}

/// REQ-VIEW-0008, REQ-OWN-0011
#[test]
fn a_guard_can_call_a_plain_verb_with_a_number_by_value() {
    assert_outcome("number", &guarded("plain_add(self: abs f, n: 1) > 0", "abs f: F"), "accepted");
}

const FAILING: &str = "enum Fail { Bad, } struct F { v: Int, } \
role Rd { verb add(abs self: Self, erg n: Int) -> Int; } \
perform Rd for F { verb add(abs self: F, erg n: Int) -> Int { return self.v + n; } } \
verb plain_add(abs self: F, erg n: Int) -> Int { return self.v + n; } \
verb count(erg ok: Bool) -> Result[Int, Fail] { if ok { return Result[Int, Fail].Ok(10); } \
return Result[Int, Fail].Err(Fail.Bad); } ";

fn in_run(body: &str) -> String {
    format!(
        "{FAILING}verb run(erg ok: Bool) -> Result[Int, Fail] {{ erg f = F {{ v: 1, }}; \
         abs v = ref f; {body} return Result[Int, Fail].Ok(1); }} verb main() {{ }}"
    )
}

/// REQ-TYPE-0010
#[test]
fn a_try_in_an_argument_of_an_explicit_receiver_call_cannot_return_early() {
    assert_outcome(
        "performed",
        &in_run("erg x: Int = add(self: abs v, n: count(ok: ok)?);"),
        "E1016",
    );
    assert_outcome(
        "plain",
        &in_run("erg x: Int = plain_add(self: abs v, n: count(ok: ok)?);"),
        "E1016",
    );
    assert_outcome("condition", &in_run("if add(self: abs v, n: count(ok: ok)?) > 0 { }"), "E1016");
}

const STEPS: &str = "struct S { v: Int, } \
role Step { verb first(abs self: Self) -> Int; verb second(abs self: Self) -> Int; } ";

fn performed_steps(first: &str, second: &str) -> String {
    format!(
        "{STEPS}perform Step for S {{ \
         meta bounded(max_call_depth: 8u32) verb first(abs self: S) -> Int {{ {first} }} \
         meta bounded(max_call_depth: 7u32) verb second(abs self: S) -> Int {{ {second} }} }} \
         verb main() -> Int {{ return 0; }}"
    )
}

/// ADR-0095
/// REQ-EFF-0004, BUG-0204
#[test]
fn a_bounded_role_method_that_calls_itself_is_rejected() {
    assert_outcome(
        "self recursion",
        &performed_steps("return first(self: abs self);", "return 0;"),
        "E1130",
    );
    assert_outcome(
        "no recursion",
        &performed_steps("return second(self: abs self);", "return 0;"),
        "accepted",
    );
}

/// ADR-0095
#[test]
fn a_bounded_verb_that_calls_itself_with_a_self_parameter_is_rejected() {
    let source = "struct S { v: Int, } meta bounded(max_call_depth: 8u32) \
         verb again(abs self: S) -> Int { return again(self: abs self); } \
         verb main() -> Int { return 0; }";
    assert_outcome("plain self recursion", source, "E1130");
}

/// ADR-0095
#[test]
fn a_bounded_call_budget_needs_a_contract_on_the_role_method_it_calls() {
    let source = format!(
        "{STEPS}perform Step for S {{ verb first(abs self: S) -> Int {{ return 1; }} \
         verb second(abs self: S) -> Int {{ return 2; }} }} \
         meta bounded(max_calls: 4u32) verb main() -> Int {{ erg s = S {{ v: 1, }}; \
         abs v = ref s; return first(self: abs v); }}"
    );
    assert_outcome("uncontracted callee", &source, "E1130");
}

/// ADR-0103
#[test]
fn a_stack_limit_with_a_closed_dynamic_set_calls_through_the_explicit_form() {
    let source = "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } \
         perform Writer for File { verb write(abs self: File) -> Int { return self.value; } } \
         meta stack_limit(bytes: 256u32) verb send(abs writer: dynamic Writer) -> Int { \
         return write(self: abs writer); } verb main() -> Int { return 0; }";
    assert_outcome("closed set", source, "accepted");
}
