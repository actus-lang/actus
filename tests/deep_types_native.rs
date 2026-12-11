//! What a value owns and how it may be used does not depend on how many types
//! are nested in its type (ADR-0125, ADR-0130, ADR-0124).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const LEVELS: usize = 12;

/// The structs `L0` to `L11`: `L0` owns a value of `inner`, every other one
/// the struct before it.
fn nested_structs(inner: &str) -> String {
    (0..LEVELS)
        .map(|level| match level {
            0 => format!("struct L0 {{ erg v: {inner}, }}\n"),
            _ => format!("struct L{level} {{ erg v: L{}, }}\n", level - 1),
        })
        .collect()
}

/// A literal of the outermost struct around `inner`.
fn nested_literal(inner: &str) -> String {
    (0..LEVELS).fold(inner.to_owned(), |value, level| format!("L{level} {{ v: {value}, }}"))
}

/// REQ-CLEAN-0018, REQ-CLEAN-0035
#[test]
fn an_owner_many_structs_deep_is_released() {
    let literal = |id: usize| nested_literal(&format!("Tracker {{ id: {id}, }}"));
    let source = format!(
        "struct Tracker {{ id: Int, }}\n\
         perform Drop for Tracker {{ verb drop(ins self: Tracker) {{ println(int: self.id); }} }}\n\
         {}verb main() -> Int {{\n    erg x = {};\n    x = {};\n    println(int: 9);\n    \
         return 0;\n}}\n",
        nested_structs("Tracker"),
        literal(1),
        literal(2),
    );
    assert_prints("deep-owner", &source, "1 9 2");
}

/// REQ-OWN-0042
#[test]
fn an_arena_many_structs_deep_places_a_value() {
    let source = format!(
        "struct Node {{ value: Int, }}\n{}verb main() -> Int {{\n    erg x = {};\n    \
         erg n = place(arena: ins x{}, value: Node {{ value: 4, }});\n    \
         println(int: n.value);\n    return 0;\n}}\n",
        nested_structs("Arena[64]"),
        nested_literal("Arena[64]()"),
        ".v".repeat(LEVELS),
    );
    assert_prints("deep-arena", &source, "4");
}

/// REQ-COPY-0024
#[test]
fn an_array_of_many_dimensions_is_copied() {
    let array = (0..LEVELS).fold("Int".to_owned(), |element, _| format!("Array[{element}, 1]"));
    let first = "[0]".repeat(LEVELS);
    let source = format!(
        "verb main() -> Int {{\n    erg a = {array}();\n    a{first} = 3;\n    \
         erg b = copy(value: abs a);\n    a{first} = 4;\n    println(int: b{first});\n    \
         return 0;\n}}\n"
    );
    assert_prints("deep-array", &source, "3");
}
