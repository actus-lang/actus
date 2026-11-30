//! BUG-0168: a constructor is not a call. The call graph of the `bounded` and
//! `stack_limit` contracts gives it no edge, and a `bounded` call budget counts
//! only the calls of verbs (src/semantic/analyzer/bounded/).

use crate::explicit_receiver_parity::assert_outcome;

const SHAPE: &str = "enum Shape { Circle(Int), Dot, } ";

/// BUG-0168
#[test]
fn a_payload_constructor_in_a_stack_limit_verb_is_accepted() {
    let source = format!(
        "{SHAPE}meta stack_limit(bytes: 256u32) verb make(erg radius: Int) -> Shape {{ \
         return Shape.Circle(radius); }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("payload constructor", &source, "accepted");
}

/// BUG-0168
#[test]
fn a_result_constructor_in_a_stack_limit_verb_is_accepted() {
    let source = "meta stack_limit(bytes: 256u32) verb make(erg count: Int) -> Result[Int, Int] { \
         return Result[Int, Int].Ok(count); } verb main() -> Int { return 0; }";
    assert_outcome("result constructor", source, "accepted");
}

/// BUG-0168
#[test]
fn a_payload_constructor_costs_no_call_of_a_bounded_verb() {
    let source = format!(
        "{SHAPE}meta bounded(max_calls: 0u32) verb make(erg radius: Int) -> Shape {{ \
         return Shape.Circle(radius); }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("zero calls", &source, "accepted");
}

/// The call of `leaf` costs its own call and the one call that `leaf` allows.
/// BUG-0168
#[test]
fn a_bounded_call_budget_counts_the_real_call_in_a_constructor_payload_only() {
    let leaf = "meta bounded(max_calls: 1u32) verb leaf() -> Int { return 1; } ";
    let make = |limit: u32| {
        format!(
            "{SHAPE}{leaf}meta bounded(max_calls: {limit}u32) verb make() -> Shape {{ \
             return Shape.Circle(leaf()); }} verb main() -> Int {{ return 0; }}"
        )
    };
    assert_outcome("exact budget", &make(2), "accepted");
    assert_outcome("one call short", &make(1), "E1130");
}

/// A variant without a payload costs nothing, as before.
/// BUG-0168
#[test]
fn a_variant_without_a_payload_costs_no_call() {
    let source = format!(
        "{SHAPE}meta bounded(max_calls: 0u32) verb make() -> Shape {{ return Shape.Dot; }} \
         verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("unit variant", &source, "accepted");
}
