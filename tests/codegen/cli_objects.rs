//! Builds Actus programs the way a user does, with `actus build`, and gives
//! back the native object. Every test that uses it runs on each back end that
//! is built in, so the object under test is the one a real build produces
//! (shared lowering, then LLVM or the Cranelift contract back end).
//!
//! Included by several test crates, each of which uses a part of it.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSection, ObjectSymbol};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// The back ends built into this test run.
pub fn backends() -> Vec<&'static str> {
    [LLVM, CRANELIFT].into_iter().flatten().collect()
}

/// Runs `check` once for each back end that is built in; a run with no back
/// end at all is a failure, never a skip.
pub fn on_every_backend(mut check: impl FnMut(&str)) {
    let backends = backends();
    for backend in &backends {
        check(backend);
    }
    assert!(
        !backends.is_empty() || cfg!(not(any(feature = "llvm", feature = "cranelift"))),
        "no back end ran"
    );
}

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn fixture_root(label: &str, backend: &str) -> PathBuf {
    let root = std::env::temp_dir()
        .join(format!("actus-native-object-{label}-{backend}-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create fixture directory");
    root
}

fn build_object(root: &Path, input: &Path, backend: &str) -> Result<Vec<u8>, String> {
    let output = root.join("out.o");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build"])
        .arg(input)
        .args(["--backend", backend, "--emit", "obj", "-o"])
        .arg(&output)
        .current_dir(root)
        .output()
        .expect("start the build");
    if !build.status.success() {
        return Err(String::from_utf8_lossy(&build.stderr).into_owned());
    }
    Ok(fs::read(&output).expect("read the object"))
}

/// The object of the single file `source` built on `backend`, or the
/// diagnostics the build printed.
pub fn object_of(label: &str, backend: &str, source: &str) -> Result<Vec<u8>, String> {
    let root = fixture_root(label, backend);
    let input = root.join("main.act");
    fs::write(&input, source).expect("write the source");
    let result = build_object(&root, &input, backend);
    let _ = fs::remove_dir_all(root);
    result
}

/// The object of `source` built on `backend`; the build must succeed.
pub fn object_of_valid(label: &str, backend: &str, source: &str) -> Vec<u8> {
    object_of(label, backend, source)
        .unwrap_or_else(|diagnostics| panic!("{label} on {backend}: {diagnostics}"))
}

/// The object of `source` built as the project of a manifest whose `[build]`
/// table has `build_settings` (one setting per line) and whose entry verb is
/// `entry`.
pub fn project_object_of(
    label: &str,
    backend: &str,
    (entry, build_settings): (&str, &str),
    source: &str,
) -> Result<Vec<u8>, String> {
    let root = fixture_root(label, backend);
    fs::create_dir_all(root.join("src")).expect("create the source directory");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"native_object\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"{entry}\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\n{build_settings}\n"
        ),
    )
    .expect("write the manifest");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(root.join("src/main.act"), source).expect("write the source");
    let result = build_object(&root, Path::new("src/main.act"), backend);
    let _ = fs::remove_dir_all(root);
    result
}

/// Builds the single file `source` on `backend` as an executable, runs it and
/// returns its exit status; the build must succeed.
pub fn exit_status_of(label: &str, backend: &str, source: &str) -> Option<i32> {
    let root = fixture_root(label, backend);
    let input = root.join("main.act");
    let binary = root.join("program");
    fs::write(&input, source).expect("write the source");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build"])
        .arg(&input)
        .args(["--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("start the build");
    assert!(
        build.status.success(),
        "{label} on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&binary).status().expect("run the program");
    let _ = fs::remove_dir_all(root);
    status.code()
}

/// The names of the symbols of `bytes`.
pub fn symbol_names(bytes: &[u8]) -> Vec<String> {
    let file = object::File::parse(bytes).expect("object format should parse");
    file.symbols().filter_map(|symbol| symbol.name().ok().map(str::to_owned)).collect()
}

/// The names of the undefined symbols of `bytes`.
pub fn undefined_symbol_names(bytes: &[u8]) -> Vec<String> {
    let file = object::File::parse(bytes).expect("object format should parse");
    file.symbols()
        .filter(|symbol| symbol.is_undefined())
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect()
}

/// The bytes of the text section of `bytes`.
pub fn text_section(bytes: &[u8]) -> Vec<u8> {
    let file = object::File::parse(bytes).expect("object format should parse");
    file.sections()
        .find(|section| section.kind() == object::SectionKind::Text)
        .expect("text section should exist")
        .data()
        .expect("text section should have bytes")
        .to_vec()
}

/// Whether `actual` names `expected`, with the leading underscore of Mach-O.
pub fn symbol_matches(actual: &str, expected: &str) -> bool {
    actual == expected || actual.strip_prefix('_') == Some(expected)
}
