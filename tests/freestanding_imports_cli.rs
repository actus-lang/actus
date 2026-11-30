//! A freestanding object imports only the host-runtime symbols it references
//! (BUG-0157). Built through `actus build` on every back end that is built in.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSymbol};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
// Cranelift on the macOS runner has no x86 target, so it cannot build for
// x86_64-unknown-uefi there; tests/std_region_native.rs excludes it the same way.
#[cfg(all(feature = "cranelift", not(target_os = "macos")))]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(all(feature = "cranelift", not(target_os = "macos"))))]
const CRANELIFT: Option<&str> = None;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds `source` as an object for `x86_64-unknown-uefi` on `backend` and
/// returns the names of its undefined symbols.
fn undefined_symbols(label: &str, backend: &str, source: &str) -> Vec<String> {
    let root = std::env::temp_dir()
        .join(format!("actus-freestanding-imports-{label}-{backend}-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create fixture source directory");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"freestanding_imports\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\ntarget = \"x86_64-unknown-uefi\"\nverify_no_float_ir = true\n"
        ),
    )
    .expect("write fixture manifest");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(root.join("src/main.act"), source).expect("write fixture source");
    let output_path = root.join("out.o");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "obj", "-o"])
        .arg(&output_path)
        .current_dir(&root)
        .output()
        .expect("start the build");
    assert!(
        build.status.success(),
        "{label} on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let bytes = fs::read(&output_path).expect("read the object");
    let file = object::File::parse(bytes.as_slice()).expect("object should parse");
    let mut undefined = file
        .symbols()
        .filter(|symbol| symbol.is_undefined())
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect::<Vec<_>>();
    undefined.sort();
    let _ = fs::remove_dir_all(root);
    undefined
}

/// BUG-0157
#[test]
fn region_cleanup_uses_only_the_freestanding_provider_symbol() {
    let source = "verb main(erg region: Region[u8]) -> Int { return 0; }";
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        assert_eq!(
            undefined_symbols("region", backend, source),
            ["actus_region_drop"],
            "undefined symbols on {backend}"
        );
        ran += 1;
    }
    assert!(ran > 0 || cfg!(not(any(feature = "llvm", feature = "cranelift"))), "no back end ran");
}
