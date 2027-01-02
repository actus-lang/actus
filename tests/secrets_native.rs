//! No byte of a `zero_on_drop` value stays where the value was (ADR-0102). Each program gets a key
//! from C, lets one verb take part with it, and then asks C how many words of the key still lie in
//! the stack that the verb has used. It is built on every back end, linked with the C fixture
//! `tests/fixtures/ffi/remains.c`, and run.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// `Key` is the secret: the attribute stands before it in all programs but the one that shows that
/// a word that stays is found.
const DECLARED: &str = "struct Key { a: u64, b: u64, c: u64, d: u64, }
struct Holder { n: Int, erg key: Key, }
enum Slot { Empty, Full(Key), }

unsafe extern \"C\" verb fixture_key() -> Key;
unsafe extern \"C\" verb fixture_same(abs left: Key) -> Int;
unsafe extern \"C\" verb fixture_remains() -> Int;

verb taken(dat key: Key) -> Int { return fixture_same(left: abs key); }
verb passed(dat key: Key) -> Key { return key; }
verb held(dat key: Key) -> Holder { return Holder { n: 1, key: key, }; }
verb touched(ins key: Key) { key = fixture_key(); }
";

/// The words of the key that stay behind when `body`, which gives 1, has run.
fn remains(attribute: &str, body: &str, backend: &str) -> Option<i32> {
    let source = format!(
        "meta repr(C)\n{attribute}{DECLARED}verb acts(erg flag: Bool) -> Int {{ {body} }}
verb main() -> Int {{
    erg yes = true;
    if acts(flag: yes) != 1 {{ return 100; }}
    return fixture_remains();
}}
"
    );
    let root = fixture_root(backend);
    build_c_library(&root);
    write_project(&root, backend, &source);
    let executable = root.join("main");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(&root)
        .output()
        .expect("start the build");
    let report = String::from_utf8_lossy(&build.stderr);
    assert!(build.status.success(), "{backend}: {body}: {report}");
    let status = Command::new(&executable).status().expect("run the program");
    fs::remove_dir_all(&root).expect("remove the fixture directory");
    status.code()
}

fn fixture_root(backend: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let suffix = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let root = std::env::temp_dir().join(format!("actus-secrets-{backend}-{suffix}"));
    fs::create_dir_all(root.join("src")).expect("create the fixture directory");
    root
}

/// The optimized C function keeps no copy of the key beside the place that its caller gives.
fn build_c_library(root: &Path) {
    let object = root.join("remains.o");
    let source = "tests/fixtures/ffi/remains.c";
    run(Command::new("cc").args(["-O2", "-c", source, "-o"]).arg(&object));
    run(Command::new("ar").arg("crs").arg(root.join("libremains.a")).arg(object));
}

fn write_project(root: &Path, backend: &str, source: &str) {
    let manifest = format!(
        "[package]\nname = \"secrets_fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nbackend = \"{backend}\"\nlibrary_paths = [\".\"]\n\n[[build.libraries]]\nname = \"remains\"\nkind = \"static\"\n"
    );
    fs::write(root.join("src/main.act"), source).expect("write the source");
    fs::write(root.join("Actus.toml"), manifest).expect("write the manifest");
    actus::configuration::ActusLock::sync(&root.join("Actus.toml")).expect("write the lock file");
}

fn run(command: &mut Command) {
    let status = command.status().expect("start the C tool");
    assert!(status.success(), "{command:?}");
}

fn assert_nothing_remains(bodies: &[&str]) {
    cli_objects::on_every_backend(|backend| {
        for body in bodies {
            assert_eq!(remains("meta zero_on_drop\n", body, backend), Some(0), "{backend}: {body}");
        }
    });
}

/// The search finds what stays: a key without the attribute is not overwritten.
#[test]
fn the_words_of_an_ordinary_value_stay_behind() {
    cli_objects::on_every_backend(|backend| {
        let body = "erg key = fixture_key(); return fixture_same(left: abs key);";
        let found = remains("", body, backend).expect("an exit status");
        assert!((4..100).contains(&found), "{backend}: {found}");
    });
}

/// REQ-CLEAN-0079
#[test]
fn a_secret_is_overwritten_on_every_path_that_ends_it() {
    assert_nothing_remains(&[
        "erg key = fixture_key(); return fixture_same(left: abs key);",
        "erg key = fixture_key(); erg same = fixture_same(left: abs key); drop(key); return same;",
        "erg key = fixture_key(); if flag { return fixture_same(left: abs key); } return 0;",
        "erg n = 0; loop { erg key = fixture_key(); n += fixture_same(left: abs key); \
         if n == 1 { continue; } break; } return n - 1;",
        "erg key = fixture_key(); key = fixture_key(); return fixture_same(left: abs key);",
    ]);
}

/// REQ-CLEAN-0108
#[test]
fn a_secret_that_is_handed_over_leaves_nothing_behind() {
    assert_nothing_remains(&[
        "erg key = fixture_key(); return taken(key: dat key);",
        "erg key = fixture_key(); erg next = key; return fixture_same(left: abs next);",
        "erg key = passed(key: dat fixture_key()); return fixture_same(left: abs key);",
        "erg key = fixture_key(); touched(key: ins key); return fixture_same(left: abs key);",
    ]);
}

/// REQ-CLEAN-0108, REQ-CLEAN-0078
#[test]
fn a_secret_inside_another_value_is_overwritten_with_it() {
    assert_nothing_remains(&[
        "erg holder = Holder { n: 1, key: fixture_key(), }; return fixture_same(left: abs holder.key);",
        "erg holder = held(key: dat fixture_key()); holder.key = fixture_key(); \
         return fixture_same(left: abs holder.key);",
        "erg holder = held(key: dat fixture_key()); return taken(key: dat holder.key);",
        "erg slot = Slot.Full(fixture_key()); return case dat slot { \
         Slot.Full(key) => fixture_same(left: abs key), Slot.Empty => 0, };",
        "erg found = Option[Key].Some(fixture_key()); return case found { \
         Option.Some(key) => fixture_same(left: abs key), Option.None => 0, };",
    ]);
}
