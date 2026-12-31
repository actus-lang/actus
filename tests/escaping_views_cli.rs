//! A struct, enum payload or `Option` that holds a view may leave a verb only
//! when every view in it comes from the verb's own `abs` parameters
//! (ADR-0021, ADR-0046 2.3). A view of a local used to leave through a struct
//! and dangle. These tests drive the CLI so that the diagnostic code and the
//! exit status are part of the contract, and run the forms that stay valid.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A number no other call in this test process has used, so tests that run in
/// parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn actus(label: &str, args: &[&str], source: &str) -> Output {
    let input = std::env::temp_dir()
        .join(format!("actus-escaping-views-{label}-{}", unique_suffix()))
        .with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let mut command = Command::new(env!("CARGO_BIN_EXE_actus"));
    command.arg(args[0]).arg(&input).args(&args[1..]);
    let output = command.output().expect("start actus");
    let _ = fs::remove_file(input);
    output
}

const PRELUDE: &str = "struct Hv { abs b: Buffer, } struct Holder { erg kept: Hv, } \
verb make(abs src: Buffer) -> Hv { return Hv { b: src, }; } ";

/// REQ-VIEW-0013
#[test]
fn check_rejects_returning_a_view_of_a_local_inside_an_aggregate() {
    for (label, declarations) in [
        ("literal", "verb f() -> Hv { erg buf: Buffer = Buffer[4]; return Hv { b: buf, }; }"),
        (
            "binding",
            "verb f() -> Hv { erg buf: Buffer = Buffer[4]; erg h = Hv { b: buf, }; return h; }",
        ),
        (
            "option",
            "verb f() -> Option[abs Buffer] { erg buf: Buffer = Buffer[4]; return Option[abs Buffer].Some(buf); }",
        ),
        (
            "result",
            "verb f() -> Result[Hv, Int] { erg buf: Buffer = Buffer[4]; return Result[Hv, Int].Ok(Hv { b: buf, }); }",
        ),
        ("owned-parameter", "verb f(erg own: Buffer) -> Hv { return Hv { b: own, }; }"),
        ("call", "verb f() -> Hv { erg local: Buffer = Buffer[4]; return make(src: abs local); }"),
    ] {
        let output =
            actus(label, &["check"], &format!("{PRELUDE}{declarations} verb main() {{ }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains("E1018"), "{label}: {stderr}");
        assert!(stderr.contains("cannot escape its scope"), "{label}: {stderr}");
    }
}

/// REQ-VIEW-0104
#[test]
fn check_rejects_storing_a_view_through_an_ins_parameter() {
    for (label, declarations) in [
        (
            "field",
            "verb f(ins out: Holder) { erg buf: Buffer = Buffer[4]; out.kept = Hv { b: buf, }; }",
        ),
        (
            "binding",
            "verb f(ins out: Holder) { erg buf: Buffer = Buffer[4]; erg h = Hv { b: buf, }; out.kept = h; }",
        ),
        (
            "a participant of the call",
            "verb f(ins out: Holder, abs src: Buffer) { out.kept = Hv { b: src, }; }",
        ),
    ] {
        let output =
            actus(label, &["check"], &format!("{PRELUDE}{declarations} verb main() {{ }}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains("E1018"), "{label}: {stderr}");
    }
}

#[test]
fn check_accepts_views_of_abs_parameters_and_views_that_stay_in_the_verb() {
    for (label, declarations) in [
        ("literal", "verb f(abs src: Buffer) -> Hv { return Hv { b: src, }; }"),
        ("binding", "verb f(abs src: Buffer) -> Hv { erg h = Hv { b: src, }; return h; }"),
        (
            "result",
            "verb f(abs src: Buffer) -> Result[Hv, Int] { return Result[Hv, Int].Ok(Hv { b: src, }); }",
        ),
        (
            "dat-parameter",
            "verb sink(dat held: Hv) { } verb f() { erg buf: Buffer = Buffer[4]; erg h = Hv { b: buf, }; sink(held: dat h); }",
        ),
    ] {
        let output =
            actus(label, &["check"], &format!("{PRELUDE}{declarations} verb main() {{ }}"));
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// REQ-VIEW-0017
#[test]
fn executes_a_returned_aggregate_that_views_an_abs_parameter() {
    let source = format!(
        "{PRELUDE}verb main() -> Int {{ erg data: Buffer = Buffer[4]; erg h = make(src: abs data); \
return buffer_length(buffer: abs h.b); }}"
    );
    let output = std::env::temp_dir().join(format!("actus-escaping-views-run-{}", unique_suffix()));
    let build = actus("run", &["build", "--emit", "exe", "-o", output.to_str().unwrap()], &source);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let status = Command::new(&output).status().expect("run fixture");
    assert_eq!(status.code(), Some(4));
    let _ = fs::remove_file(output);
}

/// The source of a view stored in an outer binding: `local` ends with the inner block.
const STORED_OUTSIDE: &str = "struct Hv { abs b: Buffer, }\nverb main() { erg keep: Buffer = Buffer[1]; \
erg h = Hv { b: keep, }; { erg local: Buffer = Buffer[4]; h = Hv { b: local, }; } }\n";

/// REQ-DIAG-0001, BUG-0212
#[test]
fn the_escaping_view_diagnostic_names_the_field_the_origin_and_the_scope() {
    for (label, source, expected) in [
        (
            "stored outside",
            STORED_OUTSIDE.to_owned(),
            "borrow `local` cannot escape its scope: field `b` holds a view of `local`, which ends with the block that declares it",
        ),
        (
            "returned in a nested field",
            format!(
                "{PRELUDE}struct Wrap {{ erg inner: Hv, }} verb f() -> Wrap {{ erg buf: Buffer = Buffer[4]; return Wrap {{ inner: Hv {{ b: buf, }}, }}; }} verb main() {{ }}"
            ),
            "borrow `buf` cannot escape its scope: field `inner.b` holds a view of `buf`, which ends with the block that declares it",
        ),
        (
            "returned in an enum payload",
            format!(
                "{PRELUDE}verb f() -> Option[abs Buffer] {{ erg buf: Buffer = Buffer[4]; return Option[abs Buffer].Some(buf); }} verb main() {{ }}"
            ),
            "borrow `buf` cannot escape its scope: field `Some` holds a view of `buf`, which ends with the block that declares it",
        ),
        (
            "a temporary value",
            format!(
                "{PRELUDE}verb f() -> Hv {{ return Hv {{ b: Buffer[4], }}; }} verb main() {{ }}"
            ),
            "borrow `temporary value` cannot escape its scope: field `b` holds a view of a temporary value, which ends with its statement",
        ),
    ] {
        let output = actus(label, &["check"], &source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label}: must be rejected");
        assert!(stderr.contains("E1018"), "{label}: {stderr}");
        assert!(stderr.contains(expected), "{label}: {stderr}");
    }
}

/// REQ-DIAG-0001, BUG-0212
#[test]
fn the_escaping_view_json_locates_the_origin_and_the_end_of_its_scope() {
    let output = actus("json", &["check", "--format", "json"], STORED_OUTSIDE);
    let report: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("the check prints JSON");
    let diagnostic = &report["diagnostics"][0];
    assert_eq!(diagnostic["code"], "E1018");
    let related = diagnostic["related"].as_array().expect("related locations");
    let located: Vec<_> = related
        .iter()
        .map(|location| {
            let span = &location["span"];
            let (start, end) = (span["start"].as_u64().unwrap(), span["end"].as_u64().unwrap());
            (location["message"].as_str().unwrap(), &STORED_OUTSIDE[start as usize..end as usize])
        })
        .collect();
    assert_eq!(
        located,
        [
            ("`local` is declared here", "erg local: Buffer = Buffer[4];"),
            ("`local` ends here", "}"),
        ]
    );
    let end = related[1]["span"]["end"].as_u64().unwrap() as usize;
    assert!(STORED_OUTSIDE[..end].ends_with("h = Hv { b: local, }; }"), "the inner block ends");
}

/// The field is named by the type of the value that leaves, for a binding of a generic struct, for
/// one whose type a call gave and for a call that control leaves before it acts.
/// REQ-DIAG-0001, REQ-CG-0079
#[test]
fn the_escaping_view_diagnostic_names_the_field_of_a_value_by_its_type() {
    let declarations = "struct T { id: Int, erg b: Buffer, } struct H { abs t: T, n: Int, } \
        struct Seen[X] { abs x: X, n: Int, } verb hold(abs t: T, erg n: Int) -> H { return H { t: t, n: n, }; } \
        verb make() -> T { return T { id: 1, b: Buffer[4], }; } verb main() { }";
    for (label, verb, field) in [
        (
            "generic binding",
            "verb f() -> Seen[T] { erg l = make(); erg h = Seen[T] { x: l, n: 1, }; return h; }",
            "x",
        ),
        (
            "binding of a call",
            "verb f() -> H { erg l = make(); erg h = hold(t: abs l, n: 1); return h; }",
            "t",
        ),
        (
            "binding in a loop",
            "verb f(abs t: T) -> H { erg l = make(); erg h = hold(t: abs t, n: 1); \
             for erg i in 0..3 { if i == 2 { erg k = H { t: h.t, n: 2, }; return k; } h = hold(t: abs l, n: 1); } \
             return hold(t: abs t, n: 1); }",
            "t",
        ),
        (
            "call that control leaves",
            "verb f(abs t: T, erg c: Bool) -> H { erg l = make(); return hold(t: abs l, \
             n: if c { return hold(t: abs t, n: 1); } else { return hold(t: abs t, n: 2); }); }",
            "t",
        ),
    ] {
        let output = actus(label, &["check"], &format!("{declarations} {verb}"));
        let stderr = String::from_utf8_lossy(&output.stderr);
        let expected = format!("scope: field `{field}` holds a view of `l`");
        assert!(stderr.contains("error[E1018]") && stderr.contains(&expected), "{label}: {stderr}");
    }
}
