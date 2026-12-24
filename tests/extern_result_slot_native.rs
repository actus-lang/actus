//! A C function behind an `unsafe extern "C"` verb returns an aggregate by
//! writing it into the slot that its caller lends as the hidden first
//! argument (ADR-0147). Each program here is built on every back end, linked
//! with the C fixture `tests/fixtures/ffi/result_slot.c` and run; its exit
//! status is 0 only when every value read back is the one the C side wrote.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// The declarations every program shares: the types the C functions return
/// and the foreign verbs.
const DECLARATIONS: &str = r#"
enum Fault { Odd, Negative, }

struct Pair { erg left: Int, erg right: Int, }

pack Word {
    erg storage: u32;
    layout little;
    fields {
        erg low: u8 at 0;
        abs _reserved: u24 at 8 = 0;
    }
}

unsafe extern "C" verb fixture_half(erg value: Int) -> Result[Int, Fault];
unsafe extern "C" verb fixture_pair(erg left: Int, erg right: Int) -> Pair;
unsafe extern "C" verb fixture_bytes(erg first: u8) -> Array[u8, 4];
unsafe extern "C" verb fixture_word(erg low: u8) -> Word;
unsafe extern "C" verb fixture_find(erg value: Int) -> Option[Int];

struct Seen { abs bytes: Buffer, n: Int, }
unsafe extern "C" verb fixture_seen(abs bytes: Buffer, erg wanted: Int) -> Option[abs Buffer];
unsafe extern "C" verb fixture_holder(abs bytes: Buffer, erg n: Int) -> Seen;
unsafe extern "C" verb fixture_count(abs seen: Seen) -> Int;

enum Reading { Wide(u64), Three { a: Int, b: Int, c: Int, }, }
unsafe extern "C" verb fixture_reading(erg wide: Int) -> Reading;
unsafe extern "C" verb fixture_sum(abs reading: Reading) -> u64;
unsafe extern "C" verb fixture_mode(erg wanted: Int) -> Option[abs Fault];
"#;

/// REQ-FFI-0001, REQ-CG-0032
#[test]
fn a_c_function_returns_ok_and_err_through_the_callers_slot() {
    let source = r#"
verb half_of(erg value: Int) -> Int {
    erg half = fixture_half(value: value);
    return case dat half {
        Result.Ok(found) => found,
        Result.Err(fault) => case dat fault { Fault.Odd => 0 - 1, Fault.Negative => 0 - 2, },
    };
}

verb main() -> Int {
    if half_of(value: 84) != 42 { return 1; }
    if half_of(value: 7) != 0 - 1 { return 2; }
    if half_of(value: 0 - 4) != 0 - 2 { return 3; }
    return 0;
}
"#;
    expect_success_on_every_backend("result", source);
}

/// REQ-FFI-0001
#[test]
fn a_c_function_returns_a_struct_through_the_callers_slot() {
    let source = r#"
verb main() -> Int {
    erg pair = fixture_pair(left: 5, right: 9);
    if pair.left != 5 { return 1; }
    if pair.right != 9 { return 2; }
    return 0;
}
"#;
    expect_success_on_every_backend("struct", source);
}

/// REQ-FFI-0001
#[test]
fn a_c_function_returns_an_array_through_the_callers_slot() {
    let source = r#"
verb main() -> Int {
    erg first: u8 = 7u8;
    erg bytes = fixture_bytes(first: first);
    if bytes[0] != 7u8 { return 1; }
    if bytes[3] != 10u8 { return 2; }
    return 0;
}
"#;
    expect_success_on_every_backend("array", source);
}

/// REQ-FFI-0001
#[test]
fn a_c_function_returns_a_pack_through_the_callers_slot() {
    let source = r#"
verb main() -> Int {
    erg low: u8 = 33u8;
    erg word = fixture_word(low: low);
    if word.low != 33u8 { return 1; }
    return 0;
}
"#;
    expect_success_on_every_backend("pack", source);
}

/// REQ-FFI-0001, REQ-CG-0032
#[test]
fn a_c_function_returns_some_and_none_through_the_callers_slot() {
    let source = r#"
verb find(erg value: Int) -> Int {
    erg found = fixture_find(value: value);
    return case dat found { Option.Some(item) => item, Option.None => 0 - 1, };
}

verb main() -> Int {
    if find(value: 12) != 12 { return 1; }
    if find(value: 0) != 0 - 1 { return 2; }
    return 0;
}
"#;
    expect_success_on_every_backend("option", source);
}

/// REQ-FFI-0001, REQ-CG-0045
#[test]
fn a_c_function_reads_and_writes_the_header_of_a_buffer_view() {
    let source = r#"
verb main() -> Int {
    erg bytes = Buffer[6];
    for erg i in 0..6 { bytes[i] = (i * 10) as u8; }
    erg found = fixture_seen(bytes: abs bytes, wanted: 1);
    erg length = case abs found {
        Option.Some(view) => buffer_length(buffer: abs view) + view[5] as Int,
        Option.None => 0,
    };
    if length != 56 { return 1; }
    erg none = fixture_seen(bytes: abs bytes, wanted: 0);
    erg missing = case abs none { Option.Some(_) => false, Option.None => true, };
    if !missing { return 2; }
    erg held = fixture_holder(bytes: abs bytes, n: 4);
    if held.n != 4 { return 3; }
    if held.bytes[2] != 20u8 { return 4; }
    erg seen = Seen { bytes: bytes, n: 7, };
    if fixture_count(seen: abs seen) != 13 { return 5; }
    return 0;
}
"#;
    expect_success_on_every_backend("views", source);
}

/// GitHub issue #276.
/// REQ-CG-0032
#[test]
fn a_c_function_shares_the_place_of_every_payload_of_an_enum() {
    let source = r#"
verb sum(abs reading: Reading) -> u64 {
    return case abs reading {
        Reading.Wide(n) => n,
        Reading.Three { a: a, b: b, c: c } => (a * 100 + b * 10 + c) as u64,
    };
}

verb main() -> Int {
    erg wide = fixture_reading(wide: 1);
    if sum(reading: abs wide) != 18446744073709551615u64 { return 1; }
    erg three = fixture_reading(wide: 0);
    if sum(reading: abs three) != 123u64 { return 2; }
    erg own = Reading.Three(a: 4, b: 5, c: 6);
    if fixture_sum(reading: abs own) != 456u64 { return 3; }
    erg number = Reading.Wide(18446744073709551614u64);
    if fixture_sum(reading: abs number) != 18446744073709551614u64 { return 4; }
    return 0;
}
"#;
    expect_success_on_every_backend("payloads", source);
}

/// GitHub issue #326.
/// REQ-CG-0069
#[test]
fn a_c_function_returns_the_tag_that_a_view_of_an_enum_without_payloads_is() {
    let source = r#"
verb seen(erg wanted: Int) -> Int {
    erg found = fixture_mode(wanted: wanted);
    return case abs found {
        Option.Some(fault) => case fault { Fault.Odd => 1, Fault.Negative => 2, },
        Option.None => 3,
    };
}

verb main() -> Int {
    if seen(wanted: 0) != 1 { return 1; }
    if seen(wanted: 1) != 2 { return 2; }
    if seen(wanted: 2) != 3 { return 3; }
    return 0;
}
"#;
    expect_success_on_every_backend("tags", source);
}

fn expect_success_on_every_backend(label: &str, body: &str) {
    cli_objects::on_every_backend(|backend| {
        assert_eq!(run_fixture(label, backend, body), Some(0), "{label} on {backend}");
    });
}

/// Builds `body` with the shared declarations on `backend`, linked with the C
/// fixture as a static library, runs it and returns its exit status.
fn run_fixture(label: &str, backend: &str, body: &str) -> Option<i32> {
    let root = fixture_root(label, backend);
    build_c_library(&root);
    write_manifest(&root, backend);
    fs::create_dir_all(root.join("src")).expect("source directory should be created");
    fs::write(root.join("src/main.act"), format!("{DECLARATIONS}{body}"))
        .expect("fixture source should be written");
    let executable = root.join("main");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(&root)
        .output()
        .expect("actus build should start");
    assert!(
        build.status.success(),
        "{label} should build on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&executable).status().expect("linked fixture should run");
    fs::remove_dir_all(&root).expect("fixture directory should be removed");
    status.code()
}

fn fixture_root(label: &str, backend: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let suffix = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(format!("actus-result-slot-{label}-{backend}-{suffix}"));
    fs::create_dir_all(&root).expect("fixture directory should be created");
    root
}

fn build_c_library(root: &Path) {
    let source = root.join("result_slot.c");
    fs::copy("tests/fixtures/ffi/result_slot.c", &source).expect("C fixture should be copied");
    let object = root.join("result_slot.o");
    run_command(Command::new("cc").args(["-c"]).arg(&source).arg("-o").arg(&object));
    run_command(Command::new("ar").args(["crs"]).arg(root.join("libslot_fixture.a")).arg(object));
}

fn write_manifest(root: &Path, backend: &str) {
    let manifest = format!(
        "[package]\nname = \"result_slot_fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nbackend = \"{backend}\"\nlibrary_paths = [\".\"]\n\n[[build.libraries]]\nname = \"slot_fixture\"\nkind = \"static\"\n"
    );
    fs::write(root.join("Actus.toml"), manifest).expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
}

fn run_command(command: &mut Command) {
    let status = command.status().expect("native C tool should start");
    assert!(status.success(), "native C tool should succeed: {command:?}");
}
