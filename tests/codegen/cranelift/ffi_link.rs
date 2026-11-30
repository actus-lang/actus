#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::LibraryKind;

#[path = "../cli_objects.rs"]
mod cli_objects;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[test]
fn links_static_and_shared_c_libraries_from_an_actus_manifest() {
    cli_objects::on_every_backend(|backend| {
        for kind in [LibraryKind::Static, LibraryKind::Shared] {
            link_fixture(kind, backend);
        }
    });
}

fn link_fixture(kind: LibraryKind, backend: &str) {
    let root = fixture_root(kind);
    fs::create_dir_all(&root).expect("fixture directory should be created");
    let fixture_source = Path::new("tests/fixtures/ffi/add.c");
    let c_source = root.join("add.c");
    fs::copy(fixture_source, &c_source).expect("C fixture should be copied");
    build_c_library(&root, &c_source, kind);
    write_manifest(&root, kind, backend);

    let source = "unsafe extern \"C\" verb actus_fixture_add(erg left: Int, erg right: Int) -> Int; verb main() -> Int { erg left = 40; erg right = 2; return actus_fixture_add(left: left, right: right); }";
    fs::create_dir_all(root.join("src")).expect("source directory should be created");
    fs::write(root.join("src/main.act"), source).expect("fixture source should be written");
    let executable = root.join("main");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(&root)
        .output()
        .expect("actus build should start");
    assert!(
        build.status.success(),
        "C library should link on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let mut command = Command::new(&executable);
    command.env("LD_LIBRARY_PATH", &root);
    let status = command.status().expect("linked fixture should run");
    assert_eq!(status.code(), Some(42));
    fs::remove_dir_all(&root).expect("fixture directory should be removed");
}

fn fixture_root(kind: LibraryKind) -> PathBuf {
    let suffix = match kind {
        LibraryKind::Static => "static",
        LibraryKind::Shared => "shared",
    };
    std::env::temp_dir().join(format!("actus-ffi-{suffix}-{}", unique_suffix()))
}

fn build_c_library(root: &Path, source: &Path, kind: LibraryKind) {
    let object = root.join("add.o");
    run_command(Command::new("cc").args(["-c", source.to_str().unwrap(), "-o"]).arg(&object));
    match kind {
        LibraryKind::Static => {
            run_command(
                Command::new("ar").args(["crs"]).arg(root.join("libactus_fixture.a")).arg(object),
            );
        }
        LibraryKind::Shared => {
            run_command(
                Command::new("cc")
                    .args(["-shared", "-fPIC"])
                    .arg(source)
                    .arg("-o")
                    .arg(root.join("libactus_fixture.so")),
            );
        }
    }
}

fn write_manifest(root: &Path, kind: LibraryKind, backend: &str) {
    let kind = match kind {
        LibraryKind::Static => "static",
        LibraryKind::Shared => "shared",
    };
    let manifest = format!(
        "[package]\nname = \"ffi_fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nbackend = \"{backend}\"\nlibrary_paths = [\".\"]\n\n[[build.libraries]]\nname = \"actus_fixture\"\nkind = \"{kind}\"\n"
    );
    fs::write(root.join("Actus.toml"), manifest).expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
}

fn run_command(command: &mut Command) {
    let status = command.status().expect("native C tool should start");
    assert!(status.success(), "native C tool should succeed: {command:?}");
}
