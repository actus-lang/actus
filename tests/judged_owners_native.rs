//! What the analysis keeps of a node belongs to the verb that owns the node: two verbs of one shape
//! give their nodes the same identities, and neither is judged by what the other one is.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, check_error};

/// REQ-CG-0048, REQ-CG-0050, REQ-EFF-0004
///
/// The call of `second` is an action of the language and costs one call; the call of a verb at the
/// same node of `first` costs nine iterations.
#[test]
fn a_call_costs_what_its_own_verb_calls() {
    let source = r#"
"""Costs nothing."""
meta bounded(max_iterations: 9u32, max_calls: 0u32, max_call_depth: 0u32)
verb heavy(abs x: Buffer) -> Int {
    return 9;
}
"""First owner: the call is a verb."""
meta bounded(max_iterations: 9u32, max_calls: 1u32, max_call_depth: 1u32)
verb first(abs b: Buffer) -> Int {
    return heavy(x: abs b);
}
"""Second owner of the same shape: the call is an action of the language."""
meta bounded(max_iterations: 0u32, max_calls: 1u32, max_call_depth: 1u32)
verb second(abs b: Buffer) -> Int {
    return buffer_length(buffer: abs b);
}
verb main() -> Int {
    erg b = Buffer[4];
    erg n = first(b: abs b) + second(b: abs b);
    println(int: n);
    return 0;
}
"#;

    assert_prints("signatures", source, "13");
}

/// REQ-CG-0048, REQ-EFF-0004
#[test]
fn a_call_that_costs_more_than_its_verb_declares_is_rejected() {
    let source = r#"
"""Costs nine iterations."""
meta bounded(max_iterations: 9u32, max_calls: 0u32, max_call_depth: 0u32)
verb heavy(abs x: Buffer) -> Int {
    return 9;
}
"""Declares less than the call costs."""
meta bounded(max_iterations: 0u32, max_calls: 1u32, max_call_depth: 1u32)
verb second(abs b: Buffer) -> Int {
    return heavy(x: abs b);
}
verb main() -> Int {
    erg b = Buffer[4];
    println(int: second(b: abs b));
    return 0;
}
"#;

    assert!(check_error(&[("src/main.act", source)]).contains("error[E1130]"));
}

/// REQ-CG-0048, REQ-CG-0050, REQ-OWN-0043
///
/// `second` gives back a value that a verb made; the call at the same node of `first` places its
/// value in an arena that ends with the verb.
#[test]
fn a_value_lies_in_the_arena_of_its_own_verb() {
    let source = r#"
struct Cell { n: Int, }
verb make(erg on: Bool, erg n: Int) -> Cell { if on { return Cell { n: n, }; } return Cell { n: 0, }; }
verb first(erg on: Bool) -> Int {
    erg room: Arena[64] = Arena[64]();
    erg c = place(arena: ins room, value: Cell { n: 4, });
    return c.n;
}
verb second(erg on: Bool) -> Cell {
    erg room: Arena[64] = Arena[64]();
    erg c = make(on: on, n: 5 as Int);
    return c;
}
verb main() -> Int {
    println(int: first(on: true));
    erg c = second(on: true);
    println(int: c.n);
    return 0;
}
"#;

    assert_prints("arenas", source, "4 5");
}

/// REQ-CG-0048, REQ-VIEW-0074
#[test]
fn a_value_that_is_placed_does_not_leave_with_its_arena() {
    let source = r#"
struct Cell { n: Int, }
verb second(erg on: Bool) -> Cell {
    erg room: Arena[64] = Arena[64]();
    erg c = place(arena: ins room, value: Cell { n: 4, });
    return c;
}
verb main() -> Int {
    erg c = second(on: true);
    println(int: c.n);
    return 0;
}
"#;

    assert!(check_error(&[("src/main.act", source)]).contains("error[E1077]"));
}

/// REQ-CG-0048, REQ-CG-0050, REQ-OWN-0111
///
/// The owner that only one arm of `second` hands over is released after the call that ends the other
/// one, which is a statement there; the call at the same node of `first` is the value of its arm.
#[test]
fn an_owner_is_released_after_the_last_statement_of_the_arm() {
    let source = r#"
struct Page { room: Buffer, }
verb look(abs p: Page) -> Int { return buffer_length(buffer: abs p.room); }
verb twice(erg n: Int) -> Int { return n + n; }
verb first(erg on: Bool) -> Int {
    erg p = Page { room: Buffer[3], };
    erg n = if on { twice(n: look(p: abs p)) } else { 3 };
    return n;
}
verb second(erg on: Bool) -> Int {
    erg p = Page { room: Buffer[5], };
    if on { println(int: look(p: abs p)); } else { drop(p); }
    return 5;
}
verb main() -> Int {
    println(int: first(on: true));
    println(int: second(on: true));
    return 0;
}
"#;

    assert_prints("tails", source, "6 5 5");
}
