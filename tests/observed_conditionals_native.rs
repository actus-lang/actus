//! `ref` of a conditional value observes what the arm that is taken names
//! (ADR-0146, REQ-VIEW-0109): the arm does not hand its owner over, and the
//! owner is frozen while the view lives. Each program runs on every back end
//! that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct Row { count: Int, erg t: Buffer, }
struct Held { abs row: Row, n: Int, }
verb row(erg n: Int) -> Row { return Row { count: n, t: Buffer[n], }; }
verb seen(abs p: Row, abs q: Row, erg k: Int) -> Int { abs v = ref if k == 1 { p } else { q }; return v.count; }
verb held(abs p: Row, abs q: Row, erg k: Int) -> Int { erg h = Held { row: if k == 1 { p } else { q }, n: 2, }; return h.row.count; }
"#;

/// REQ-VIEW-0109, REQ-CG-0011
#[test]
fn a_view_of_a_conditional_observes_the_owner_that_the_arm_names() {
    for (label, body, expected) in [
        (
            "case",
            "abs v = ref case k { 1 => p, _ => q, }; println(int: v.count); println(int: p.count);",
            "8 8",
        ),
        (
            "if",
            "abs v = ref if k == 2 { p } else { q }; println(int: v.count); println(int: q.count);",
            "9 9",
        ),
        ("typed", "abs v: Row = ref if k == 1 { p } else { q }; println(int: v.count);", "8"),
        (
            "field",
            "abs v = ref (if k == 1 { p } else { q }).t; println(int: buffer_length(buffer: abs v));",
            "8",
        ),
        (
            "nested",
            "abs v = ref if k == 1 { case k { 2 => p, _ => q, } } else { p }; println(int: v.count);",
            "9",
        ),
        ("mixed-ref", "abs v = ref if k == 1 { ref p } else { q }; println(int: v.count);", "8"),
        (
            "scalar",
            "erg x = 4; erg y = 5; abs v = ref if k == 1 { x } else { y }; println(int: v);",
            "4",
        ),
        (
            "inner",
            "abs v = ref if k == 1 { erg s = row(n: 3); s } else { row(n: 4) }; println(int: v.count);",
            "3",
        ),
        ("views", "println(int: seen(p: abs p, q: abs q, k: 2));", "9"),
        ("field-of-literal", "println(int: held(p: abs p, q: abs q, k: 2));", "9"),
    ] {
        let source = format!(
            "{VERBS}\nverb main() -> Int {{ erg k = 1; erg p = row(n: 8); erg q = row(n: 9); {body} return 0; }}\n"
        );
        assert_prints(&format!("observed-{label}"), &source, expected);
    }
}
