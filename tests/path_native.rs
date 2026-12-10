use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::cli::run_with_args;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn library_file(relative: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src").join(relative);
    fs::read_to_string(path).expect("standard library source should exist")
}

fn copy_path_library(root: &Path) {
    for relative in [
        "lib.act",
        "path/path.act",
        "path/types.act",
        "path/storage.act",
        "path/error.act",
        "path/components.act",
        "path/posix.act",
        "path/windows.act",
        "path/predicates.act",
        "path/normalize.act",
        "path/builders.act",
    ] {
        let destination = root.join("src").join(relative);
        fs::create_dir_all(destination.parent().expect("path library parent"))
            .expect("create path library directory");
        fs::write(destination, library_file(relative)).expect("copy path library source");
    }
}

#[test]
fn std_path_file_name_executes_through_the_runtime_bridge() {
    let root = std::env::temp_dir().join(format!("actus-path-native-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create fixture root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"path-fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n",
    )
    .expect("write fixture manifest");
    copy_path_library(&root);
    fs::write(root.join("src/main.act"), path_fixture_source()).expect("write path fixture");
    let output = root.join("path-fixture");
    let status = run_with_args(
        [
            "build",
            root.join("src/main.act").to_str().expect("fixture path"),
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("fixture output"),
        ]
        .into_iter()
        .map(str::to_owned),
    );
    assert_eq!(status, 0);
    let execution = std::process::Command::new(&output).status().expect("run path fixture");
    assert_eq!(execution.code(), Some(0));
    fs::remove_dir_all(root).expect("remove path fixture");
}

fn path_fixture_source() -> &'static str {
    r#"
import path;

verb main() -> Int {
    erg raw = Buffer[0];
    append(ins raw, 47);
    append(ins raw, 97);
    append(ins raw, 98);
    append(ins raw, 99);
    append(ins raw, 46);
    append(ins raw, 116);
    append(ins raw, 120);
    append(ins raw, 116);
    append(ins raw, 0);
    erg result = path::path_from_posix(storage: dat raw);
    return case dat result {
        Result.Err(_) => 1,
        Result.Ok(value) => {
            erg path: Path = value;
            erg found = path::file_name(self: abs path);
            return case dat found {
                Option.Some(component) => case component.length {
                    7 => 0,
                    _ => 2,
                },
                Option.None => 3,
            };
        },
    };
}
"#
}
