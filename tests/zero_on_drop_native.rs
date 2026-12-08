use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSymbol};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn compiler() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_actus"))
}

fn is_secure_zero_symbol(symbol: &str) -> bool {
    symbol.trim_start_matches('_') == "actus_secure_zero"
}

#[cfg(all(feature = "llvm", feature = "cranelift"))]
const NATIVE_BACKENDS: &[&str] = &["llvm", "cranelift"];
#[cfg(all(feature = "llvm", not(feature = "cranelift")))]
const NATIVE_BACKENDS: &[&str] = &["llvm"];
#[cfg(all(feature = "cranelift", not(feature = "llvm")))]
const NATIVE_BACKENDS: &[&str] = &["cranelift"];
#[cfg(not(any(feature = "llvm", feature = "cranelift")))]
const NATIVE_BACKENDS: &[&str] = &[];

#[test]
fn zero_on_drop_emits_secure_zero_on_both_native_backends() {
    let root = std::env::temp_dir().join(format!("actus-zero-on-drop-{}", unique_suffix()));
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("create fixture source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"zero_on_drop_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nverify_no_float_ir = true\n",
    )
    .expect("write fixture manifest");
    fs::write(
        source_root.join("main.act"),
        r#"
meta repr(C)
meta zero_on_drop
struct Secret {
    key_a: u64,
    key_b: u64,
}

"""Entry point that builds a Secret holding two keys and returns the first key as Int."""
verb main() -> Int {
    erg secret: Secret = Secret { key_a: 1u64, key_b: 2u64, };
    return secret.key_a as Int;
}
"#,
    )
    .expect("write fixture source");

    for backend in NATIVE_BACKENDS {
        let output = root.join(format!("zero-on-drop-{backend}.o"));
        let build = Command::new(compiler())
            .current_dir(&root)
            .args(["build", "--strict", "--backend", backend, "--emit", "obj", "-o"])
            .arg(&output)
            .output()
            .expect("start Actus object build");
        assert!(
            build.status.success(),
            "{backend} backend failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let bytes = fs::read(&output).expect("read generated object");
        let object = object::File::parse(bytes.as_slice()).expect("parse generated object");
        let symbols = object
            .symbols()
            .filter(|symbol| symbol.is_undefined())
            .filter_map(|symbol| symbol.name().ok())
            .collect::<Vec<_>>();
        assert!(
            symbols.iter().any(|symbol| is_secure_zero_symbol(symbol)),
            "secure-zero runtime bridge missing for {backend}: {symbols:?}"
        );
    }
    fs::remove_dir_all(root).expect("remove zero_on_drop fixture");
}

/// Programs built as executables and run, plain and under valgrind when it is installed: what
/// their `Drop` contracts print shows which cleanup ran, and in which order.
#[cfg(unix)]
mod cleanup_paths {
    use super::{NATIVE_BACKENDS, compiler, unique_suffix};
    use std::fs;
    use std::process::Command;

    /// `Secret` is a `zero_on_drop` owner whose `Drop` contract prints its key and whose field
    /// `Part` prints its word, the key plus one. `peek` and `bump` borrow a secret as `abs` and as
    /// `ins`; `keep` receives one as `dat`.
    const SECRETS: &str = "meta repr(C) struct Part { word: u64, } \
    perform Drop for Part { verb drop(ins self: Part) { println(int: self.word as Int); } } \
    meta repr(C) meta zero_on_drop struct Secret { key: u64, part: Part, } \
    perform Drop for Secret { verb drop(ins self: Secret) { println(int: self.key as Int); } } \
    verb make(erg key: u64) -> Secret { return Secret { key: key, part: Part { word: key + 1u64, }, }; } \
    verb peek(abs s: Secret) -> Int { return s.key as Int; } \
    verb bump(ins s: Secret) { s.key = s.key + 5u64; } \
    verb keep(dat s: Secret) { println(int: 40); } ";

    fn valgrind_installed() -> bool {
        Command::new("valgrind")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    }

    /// Builds `SECRETS` followed by `main` on every native back end, runs it and checks that it
    /// prints `expected` and exits with 5, then, when valgrind is installed, that it runs clean
    /// under it. Returns how many back ends ran.
    fn run_secrets(label: &str, main: &str, expected: &str) -> usize {
        let valgrind = valgrind_installed();
        if !valgrind {
            eprintln!("NOT RUN: valgrind is not installed ({label})");
        }
        for backend in NATIVE_BACKENDS {
            let root = std::env::temp_dir()
                .join(format!("actus-zero-on-drop-{label}-{backend}-{}", unique_suffix()));
            let input = root.with_extension("act");
            let binary = root.with_extension("bin");
            fs::write(&input, format!("{SECRETS}{main}")).expect("write fixture");
            let build = Command::new(compiler())
                .args([
                    "build",
                    input.to_str().unwrap(),
                    "--backend",
                    backend,
                    "--emit",
                    "exe",
                    "-o",
                ])
                .arg(&binary)
                .output()
                .expect("start the build");
            assert!(
                build.status.success(),
                "{label} on {backend}: {}",
                String::from_utf8_lossy(&build.stderr)
            );
            let output = Command::new(&binary).output().expect("run the program");
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
            assert_eq!(output.status.code(), Some(5), "{label} on {backend}");
            if valgrind {
                let checked = Command::new("valgrind")
                    .args([
                        "--error-exitcode=99",
                        "--leak-check=full",
                        "--errors-for-leak-kinds=definite",
                    ])
                    .arg(&binary)
                    .output()
                    .expect("start valgrind");
                assert_eq!(checked.status.code(), Some(5), "{label} on {backend} under valgrind");
            }
            let _ = fs::remove_file(input);
            let _ = fs::remove_file(binary);
        }
        NATIVE_BACKENDS.len()
    }

    /// Lending a secret as `abs` and as `ins` leaves its storage as it was: `peek` reads the key
    /// before and after `bump` changed it. The cleanup of the owner runs the `Drop` contracts of
    /// the secret and of its field first, and they still read the key and the word, so the zeroing
    /// comes after them.
    ///
    /// REQ-CLEAN-0078, REQ-CLEAN-0080
    #[test]
    fn borrowing_a_secret_never_clears_it_and_its_parts_see_their_values_when_released() {
        let main = "verb main() -> Int { erg s: Secret = make(key: 1u64); println(int: peek(s: abs s)); \
    bump(s: ins s); println(int: peek(s: abs s)); println(int: s.part.word as Int); return 5; }";
        assert_eq!(run_secrets("borrows", main, "1\n6\n2\n6\n2\n"), NATIVE_BACKENDS.len());
    }

    /// The cleanup of a secret runs on every path that releases it, on every back end: an explicit
    /// `drop`, an early `return`, a `continue` and a `break`, the end of a callee that received it
    /// as `dat`, and an assignment that replaces the value of a live owner.
    ///
    /// REQ-CLEAN-0079
    #[test]
    fn every_path_that_releases_a_secret_cleans_it_up_natively() {
        let main = "verb dropped() { erg s: Secret = make(key: 20u64); drop(s); println(int: 41); } \
    verb early(erg flag: Bool) -> Int { erg s: Secret = make(key: 30u64); if flag { return 1; } return 0; } \
    verb looped() { erg i: u64 = 0u64; loop { i += 1u64; erg s: Secret = make(key: 50u64 + i * 10u64); \
    if i == 1u64 { continue; } break; } } \
    verb handed() { erg s: Secret = make(key: 80u64); keep(s: dat s); println(int: 42); } \
    verb replaced() { erg s: Secret = make(key: 90u64); s = make(key: 100u64); println(int: 43); } \
    verb main() -> Int { dropped(); erg yes: Bool = true; erg r: Int = early(flag: yes); looped(); \
    handed(); replaced(); return 5; }";
        assert_eq!(
            run_secrets(
                "paths",
                main,
                "20\n21\n41\n30\n31\n60\n61\n70\n71\n40\n80\n81\n42\n90\n91\n43\n100\n101\n"
            ),
            NATIVE_BACKENDS.len()
        );
    }
}
