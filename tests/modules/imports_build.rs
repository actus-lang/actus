//! Programs that import facades are built with `actus build` on every back end
//! that is built in, and run. The import analysis of the same programs is in
//! `imports.rs`.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn write(root: &Path, relative: &str, source: &str) {
    let path = root.join("src").join(relative);
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
    fs::write(path, source).expect("write fixture source");
}

/// Builds the project made of `files` (paths under `src/`, with `main.act` as
/// the entry) on every back end that is built in and returns the exit status
/// of the program on each.
fn build_and_run(label: &str, files: &[(&str, &str)]) -> Vec<(String, Option<i32>)> {
    let mut results = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root: PathBuf = std::env::temp_dir()
            .join(format!("actus-import-build-{label}-{backend}-{}", unique_suffix()));
        fs::create_dir_all(&root).expect("create fixture root");
        fs::write(
            root.join("Actus.toml"),
            format!(
                "[package]\nname = \"import_build\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\n"
            ),
        )
        .expect("write the manifest");
        for (relative, source) in files {
            write(&root, relative, source);
        }
        let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
        let binary = root.join("program");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", "src/main.act", "--emit", "exe", "-o"])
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
        results.push((backend.to_owned(), status.code()));
        let _ = fs::remove_dir_all(root);
    }
    assert!(
        !results.is_empty() || cfg!(not(any(feature = "llvm", feature = "cranelift"))),
        "no back end ran"
    );
    results
}

fn assert_exit_status(label: &str, files: &[(&str, &str)], expected: i32) {
    for (backend, status) in build_and_run(label, files) {
        assert_eq!(status, Some(expected), "{label} on {backend}");
    }
}

#[test]
fn preserves_abs_scalar_roles_through_nested_facades_when_built() {
    assert_exit_status(
        "nested-facades",
        &[
            ("shared/shared.act", "open codec; open generation;"),
            ("shared/codec.act", "verb append_u32(abs value: u32) -> Int { return 0; }"),
            ("shared/generation/generation.act", "open codec;"),
            (
                "shared/generation/codec.act",
                "open verb split(abs value: u64) -> u32 { erg low: u32 = (value & 4294967295u64) as u32; append_u32(value: abs (low * 2u32)); return 0u32; }",
            ),
            ("main.act", "import shared; verb main() -> Int { return 0; }"),
        ],
        0,
    );
}

#[test]
fn lowers_generic_option_return_through_a_facade() {
    assert_exit_status(
        "option-return",
        &[
            ("dataset/dataset.act", "open manifest;"),
            ("dataset/validation.act", "open enum DatasetError { Invalid, }"),
            (
                "dataset/manifest.act",
                "open validation; open verb read() -> Option[DatasetError] { return Option[DatasetError].Some(DatasetError.Invalid); }",
            ),
            (
                "main.act",
                "import dataset; verb main() -> Int { erg header = dataset::read(); return case dat header { Option.Some(_) => 0, Option.None => 1, }; }",
            ),
        ],
        0,
    );
}

#[test]
fn lowers_nested_generic_option_payload_through_a_facade() {
    assert_exit_status(
        "option-payload",
        &[
            ("dataset/dataset.act", "open manifest;"),
            ("dataset/validation.act", "open enum DatasetError { Invalid, }"),
            (
                "dataset/manifest.act",
                "open validation; open verb read_nested() -> Result[Option[DatasetError], DatasetError] { return Result[Option[DatasetError], DatasetError].Ok(Option[DatasetError].Some(DatasetError.Invalid)); }",
            ),
            (
                "main.act",
                "import dataset; verb main() -> Int { erg result = dataset::read_nested(); return case dat result { Result.Ok(option) => case dat option { Option.Some(_) => 0, Option.None => 1, }, Result.Err(_) => 2, }; }",
            ),
        ],
        0,
    );
}

#[test]
fn resolves_qualified_configuration_constant_when_built() {
    assert_exit_status(
        "qualified-constant",
        &[
            ("config/config.act", "open values;"),
            ("config/values.act", "open const LIMIT: u8 = 30u8;"),
            ("main.act", "import config; verb main() -> Int { return config::LIMIT as Int; }"),
        ],
        30,
    );
}

#[test]
fn resolves_qualified_enum_type_and_variant_when_built() {
    assert_exit_status(
        "qualified-enum",
        &[
            ("colors/colors.act", "open values;"),
            ("colors/values.act", "open enum Color { Red, Blue, }"),
            (
                "main.act",
                "import colors; verb main() -> Int { erg color: colors::Color = colors::Color.Red; return 0; }",
            ),
        ],
        0,
    );
}

#[test]
fn resolves_generic_nested_calls_through_parent_facade_when_built() {
    assert_exit_status(
        "generic-nested",
        &[
            ("device/device.act", "open runtime;"),
            ("device/runtime/runtime.act", "open api;"),
            (
                "device/runtime/api.act",
                "open struct Packet[T] { item: T, } open verb inner[T](erg value: T) -> Packet[T] { return Packet[T] { item: value, }; } open verb outer[T](erg value: T) -> Packet[T] { return inner(value: erg value); }",
            ),
            (
                "main.act",
                "import device; verb main() -> Int { erg value = 41; erg packet = device::outer(value: erg value); return packet.item + 1; }",
            ),
        ],
        42,
    );
}
