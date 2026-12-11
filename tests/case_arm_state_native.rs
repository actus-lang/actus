//! What an arm of a `case` statement assigns is the state after the statement,
//! whichever of its arms is taken (ADR-0133).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A `Node` prints its number when it ends.
const TYPES: &str = r#"
enum Step { First, Second, Third(Int), Fourth, }
struct Node { erg id: Int, erg bytes: Buffer, }

perform Drop for Node { verb drop(ins self: Node) { println(int: self.id); } }

verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; }
verb step(erg n: Int) -> Step {
    if n == 0 { return Step.First; }
    if n == 1 { return Step.Second; }
    if n == 2 { return Step.Third(20); }
    return Step.Fourth;
}
"#;

fn assert_main_prints(label: &str, body: &str, expected: &str) {
    let source =
        format!("{TYPES}\nverb run() {{\n{body}\n}}\nverb main() -> Int {{ run(); return 0; }}\n");
    assert_prints(label, &source, expected);
}

/// REQ-CG-0010
#[test]
fn each_of_four_arms_leaves_the_scalar_it_assigned() {
    assert_main_prints(
        "scalar",
        "    for erg i: Int in 0..4 {
        erg at = step(n: i);
        erg n = 5;
        case at {
            Step.First => { n = 10; },
            Step.Second => { println(int: n); },
            Step.Third(k) => { n += k; },
            Step.Fourth => { n = 40; },
        };
        println(int: n);
    }",
        "10 5 5 25 40",
    );
}

/// REQ-CG-0010, REQ-CLEAN-0035
#[test]
fn each_of_three_arms_leaves_the_owner_it_assigned() {
    assert_main_prints(
        "owner",
        "    erg held = node(id: 100);
    for erg i: Int in 0..4 {
        erg at = step(n: i);
        case at {
            Step.First => { held = node(id: 1); },
            Step.Second => { println(int: held.id + 1000); held = node(id: 2); },
            _ => { println(int: held.id + 2000); },
        };
        println(int: held.id + 3000);
    }",
        "100 3001 1001 1 3002 2002 3002 2002 3002 2",
    );
}

/// REQ-CG-0010, REQ-OWN-0012
#[test]
fn guarded_arms_leave_the_state_of_the_arm_that_was_taken() {
    assert_main_prints(
        "guards",
        "    for erg i: Int in 0..4 {
        erg at = step(n: i);
        erg n = 0;
        case at {
            Step.Third(k) if k > 30 => { n = 1; },
            Step.Third(k) if k > 10 => { n = k; },
            Step.First => { n = 3; if i == 0 { n += 1; } },
            _ => { n -= 1; },
        };
        println(int: n);
    }",
        "4 -1 20 -1",
    );
}
