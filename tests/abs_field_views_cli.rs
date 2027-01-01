//! An `abs` struct field is a read-only view that freezes its source while the
//! holder lives (ADR-0046 2.3). A program that dropped or moved the source
//! while the holder still pointed at it used to be accepted. These tests drive
//! the CLI so that the diagnostic code and the exit status are part of the
//! contract, and run the accepted form.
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

fn actus(label: &str, command: &str, source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-abs-field-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([command, input.to_str().unwrap()])
        .output()
        .expect("start actus");
    let _ = fs::remove_file(input);
    output
}

const PRELUDE: &str = "struct Plain { number: Int, } struct ViewBuffer { abs held: Buffer, } \
struct ViewPlain { abs held: Plain, } ";

/// REQ-VIEW-0011
#[test]
fn check_rejects_changing_a_source_while_an_abs_field_views_it() {
    for (label, body, code) in [
        (
            "drop",
            "erg buf: Buffer = Buffer[4]; erg holder = ViewBuffer { held: buf, }; drop(buf);",
            "E1009",
        ),
        (
            "move",
            "erg buf: Buffer = Buffer[4]; erg holder = ViewBuffer { held: buf, }; erg other = buf;",
            "E1011",
        ),
        (
            "explicit-ref",
            "erg buf: Buffer = Buffer[4]; erg holder = ViewBuffer { held: ref buf, }; drop(buf);",
            "E1009",
        ),
        (
            "mutate-field",
            "erg plain = Plain { number: 1, }; erg holder = ViewPlain { held: plain, }; plain.number = 5;",
            "E1035",
        ),
        (
            "abs-payload",
            "erg buf: Buffer = Buffer[4]; erg holder = Option[abs Buffer].Some(buf); drop(buf);",
            "E1009",
        ),
    ] {
        let output = actus(label, "check", &format!("{PRELUDE}verb main() {{ {body} }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains(code), "{label}: {stderr}");
    }
}

/// REQ-VIEW-0106
#[test]
fn check_keeps_the_view_of_a_lent_participant_in_the_action() {
    for (label, verb, code) in [
        ("held", "verb see(ins buf: Buffer) { erg holder = ViewBuffer { held: buf, }; }", None),
        (
            "returned",
            "verb give(ins buf: Buffer) -> ViewBuffer { return ViewBuffer { held: buf, }; }",
            Some("E1018"),
        ),
        (
            "changed",
            "verb add(ins buf: Buffer) { erg holder = ViewBuffer { held: buf, }; append(handle: ins buf, byte: 1u8); }",
            Some("E1016"),
        ),
    ] {
        let output = actus(label, "check", &format!("{PRELUDE}{verb} verb main() {{ }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.success(), code.is_none(), "{label}: {stderr}");
        assert!(code.is_none_or(|code| stderr.contains(code)), "{label}: {stderr}");
    }
}

#[test]
fn check_accepts_a_source_once_the_holder_block_has_ended() {
    for (label, body) in [
        (
            "inner-block",
            "erg buf: Buffer = Buffer[4]; { erg holder = ViewBuffer { held: buf, }; } drop(buf);",
        ),
        (
            "read-while-viewed",
            "erg plain = Plain { number: 1, }; erg holder = ViewPlain { held: plain, }; println(int: plain.number);",
        ),
    ] {
        let output = actus(label, "check", &format!("{PRELUDE}verb main() {{ {body} }}"));
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

#[test]
fn executes_a_read_through_an_abs_field() {
    let source = "struct Plain { number: Int, } struct View { abs plain: Plain, } \
verb main() -> Int { erg plain = Plain { number: 42, }; erg holder = View { plain: plain, }; return holder.plain.number; }";
    let root = std::env::temp_dir().join(format!("actus-abs-field-run-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--emit", "exe", "-o", output.to_str().unwrap()])
        .output()
        .expect("start build");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let status = Command::new(&output).status().expect("run fixture");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

/// REQ-VIEW-0015, REQ-VIEW-0128
#[test]
fn check_rejects_an_abs_field_of_a_scalar_type_and_accepts_viewable_types() {
    for (label, field) in [
        ("int", "abs held: Int"),
        ("u8", "abs held: u8"),
        ("bool", "abs held: Bool"),
        ("string", "abs text: String"),
    ] {
        let output =
            actus(label, "check", &format!("struct Count {{ {field}, }} verb main() {{}}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains("E1147"), "{label}: {stderr}");
    }
    for (label, field) in [("buffer", "abs held: Buffer"), ("array", "abs held: Array[Int, 2]")] {
        let output = actus(label, "check", &format!("struct View {{ {field}, }} verb main() {{}}"));
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// An `abs` field or payload only observes, so a fresh owner made there is owned by no
/// participant; `check` names the holder, the value and the binding to write.
/// REQ-VIEW-0098, BUG-0215
#[test]
fn check_rejects_a_fresh_owner_in_an_abs_field_and_accepts_it_bound_first() {
    const HELD: &str = "\"\"\"A holder that observes a buffer.\"\"\"\nstruct Held { abs b: Buffer, }\n\
\"\"\"Makes a fresh buffer.\"\"\"\nverb make() -> Buffer { return Buffer[3]; }\n";
    for (label, body, holder) in [
        ("field", "erg held = Held { b: make() };", "the `abs` field `b` of `Held`"),
        (
            "payload",
            "erg slot = Option[abs Buffer].Some(make());",
            "the `abs` payload of `Option.Some`",
        ),
    ] {
        let source =
            format!("{HELD}\"\"\"Entry point.\"\"\"\nverb main() -> Int {{ {body} return 0; }}\n");
        let output = actus(label, "check", &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains("error[E1160]"), "{label}: {stderr}");
        assert!(stderr.contains(holder), "{label}: {stderr}");
        assert!(stderr.contains("the call to `make` makes a fresh owner"), "{label}: {stderr}");
        assert!(
            stderr.contains("erg buffer = make(); erg held = Held { b: buffer };"),
            "{label}: {stderr}"
        );
    }
    let fixed = format!(
        "{HELD}\"\"\"Entry point.\"\"\"\nverb main() -> Int {{ erg buffer = make(); \
         erg held = Held {{ b: buffer }}; return buffer_length(buffer: abs held.b); }}\n"
    );
    let output = actus("bound-first", "check", &fixed);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
