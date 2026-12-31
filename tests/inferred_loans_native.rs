//! An instrument that a call passes on without the word `ins` comes back changed, as one that is
//! passed on with it (ADR-0060).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct Step { by: Int, }
verb bump(ins k: Int) -> Int { k = k + 1; return k; }
verb add(abs self: Step, ins k: Int) { k = k + self.by; }
verb pair(abs a: Int, abs b: Int) -> Int { return a * 100 + b; }
"#;

/// Runs `go` with the word `ins` at the arguments that `@` marks and without it, and compares both
/// with `expected`: what `go` gives and what it leaves in the lent number, which starts as 5.
fn assert_lends(label: &str, body: &str, expected: &str) {
    for (form, word) in [("omitted", ""), ("written", "ins ")] {
        let body = body.replace('@', word);
        let source = format!(
            "{VERBS}verb go(ins k: Int, abs step: Step) -> Int {{ {body} }}
verb main() -> Int {{
    erg k = 5;
    erg step = Step {{ by: 2, }};
    println(int: go(k: ins k, step: abs step));
    println(int: k);
    return 0;
}}\n"
        );
        assert_prints(&format!("{label}_{form}"), &source, expected);
    }
}

/// REQ-OWN-0133, REQ-VIEW-0084
/// GitHub issue #385
#[test]
fn a_number_that_is_passed_on_comes_back_changed() {
    assert_lends("call", "bump(k: @k); return k;", "6 6");
    assert_lends("method_form", "add(self: abs step, k: @k); return k;", "7 7");
    assert_lends("read_before", "return pair(a: k, b: bump(k: @k));", "506 6");
}

/// REQ-OWN-0133
/// GitHub issue #385
#[test]
fn a_loop_and_an_arm_give_the_change_back() {
    assert_lends("loop", "for erg i in 0..3 { bump(k: @k); } return k;", "8 8");
    assert_lends("arm", "erg x = if k > 2 { bump(k: @k) } else { 0 }; return x + k;", "12 6");
    assert_lends("case", "erg x = case k { 5 => bump(k: @k), _ => 0, }; return x + k;", "12 6");
    assert_lends("condition", "if bump(k: @k) > 5 { return k * 10; } return 0;", "60 6");
}

/// REQ-OWN-0133
/// GitHub issue #385
#[test]
fn a_generic_verb_gives_the_change_back() {
    assert_prints(
        "generic",
        "verb bump(ins k: Int) { k = k + 1; }
verb go[T](ins k: Int, abs t: T) { bump(k: k); }
verb main() -> Int { erg k = 5; go(k: ins k, t: 1); go(k: ins k, t: true); println(int: k); return 0; }\n",
        "7",
    );
}
