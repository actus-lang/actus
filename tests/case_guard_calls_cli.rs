//! A `case` guard may call a verb that takes each participant held outside it with
//! `abs`: such a call only reads (ADR-0016, E1062). A number, a `Bool` and an owner
//! that the guard makes itself are handed over. Any other call is rejected with a message that names the rule. The
//! tests drive the CLI so the code is the contract.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn check(label: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-guard-call-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

fn guarded_area(callee: &str, guard: &str) -> String {
    format!(
        "{callee}\nenum Shape {{ Circle(Int), Dot, }}\n\
         verb area(abs s: Shape) -> Int {{ return case s {{ \
         Shape.Circle(r) if {guard} => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }}\n\
         verb main() {{}}"
    )
}

fn assert_guard_call_rejected(output: &Output, name: &str) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    assert!(stderr.contains("E1062"), "{stderr}");
    assert!(stderr.contains(&format!("case guard `{name}`")), "{stderr}");
    assert!(
        stderr.contains(
            "a guard may read bindings, call verbs that take each participant held outside it with `abs`, and hand over what it makes itself, a number or a `Bool`; bind anything else before the `case`"
        ),
        "{stderr}"
    );
}

/// REQ-VIEW-0008
#[test]
fn guard_may_call_a_verb_whose_parameters_are_all_abs() {
    let source =
        guarded_area("verb positive(abs n: Int) -> Bool { return n > 0; }", "positive(n: r)");
    let output = check("abs-only", &source);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-VIEW-0008
#[test]
fn guard_may_pass_an_abs_view_of_the_subject_payload() {
    let source = "verb big(abs b: Buffer) -> Bool { return true; }\n\
        enum Holder { Full(Buffer), Empty, }\n\
        verb pick(abs h: Holder) -> Int { return case h { \
        Holder.Full(b) if big(b: abs b) => 1, Holder.Full(b) => 2, Holder.Empty => 3, }; }\n\
        verb main() {}";
    let output = check("abs-view", source);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// REQ-OWN-0011
#[test]
fn guard_rejects_a_verb_with_an_erg_parameter() {
    let source = guarded_area(
        "struct Kept { n: Int, } verb positive(erg k: Kept) -> Bool { return k.n > 0; }",
        "positive(k: erg kept)",
    )
    .replace("abs s: Shape", "abs s: Shape, dat kept: Kept");
    assert_guard_call_rejected(&check("erg", &source), "positive");
}

/// REQ-OWN-0011
#[test]
fn guard_rejects_a_verb_with_a_dat_parameter() {
    let source = guarded_area(
        "struct Kept { n: Int, } verb positive(dat k: Kept) -> Bool { return k.n > 0; }",
        "positive(k: dat kept)",
    )
    .replace("abs s: Shape", "abs s: Shape, dat kept: Kept");
    assert_guard_call_rejected(&check("dat", &source), "positive");
}

/// REQ-OWN-0011
#[test]
fn guard_rejects_a_method_call_that_takes_ins() {
    let callee = "struct Counter { count: Int, }\n\
        verb bump(ins self: Counter) -> Bool { return self.count > 0; }";
    let source = format!(
        "{callee}\nenum Shape {{ Circle(Int), Dot, }}\n\
         verb area(abs s: Shape, ins c: Counter) -> Int {{ return case s {{ \
         Shape.Circle(r) if bump(self: ins c) => 1, Shape.Circle(r) => 2, Shape.Dot => 3, }}; }}\n\
         verb main() {{}}"
    );
    assert_guard_call_rejected(&check("ins", &source), "bump");
}
