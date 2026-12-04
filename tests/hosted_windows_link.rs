//! A hosted Windows program links in a plain prompt (bug #36, ADR-0138): no
//! `LIB`, no Visual Studio variables and no linker on `PATH`.
//!
//! The compiler must use its bundled LLD and find the MSVC and Windows SDK
//! libraries itself. The test needs a Windows host with "Build Tools for
//! Visual Studio" installed and a compiler with a bundled toolchain (an LLVM
//! build, or an install). Other hosts do not compile it.

#![cfg(windows)]

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The variables a Developer Command Prompt sets and a plain prompt does not.
const DEVELOPER_VARIABLES: [&str; 6] =
    ["LIB", "LIBPATH", "INCLUDE", "VCToolsInstallDir", "WindowsSdkDir", "WindowsSDKLibVersion"];

/// Programs whose presence in a `PATH` directory would hide the bug: a linker,
/// or the LLVM toolchain the build machine has.
const HIDING_PROGRAMS: [&str; 5] =
    ["lld-link.exe", "link.exe", "ld.lld.exe", "clang.exe", "llvm-config.exe"];

/// `PATH` without every directory that holds one of the hiding programs.
fn path_without_linkers() -> OsString {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let kept = std::env::split_paths(&path).filter(|directory| {
        !HIDING_PROGRAMS.iter().any(|program| directory.join(program).is_file())
    });
    std::env::join_paths(kept).expect("the kept directories form a PATH")
}

/// A command of the built compiler in the environment of a fresh install.
fn fresh_install_command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_actus"));
    command.current_dir(directory).env("PATH", path_without_linkers());
    for variable in DEVELOPER_VARIABLES {
        command.env_remove(variable);
    }
    command
}

/// REQ-CLI-0012, REQ-CLI-0013, REQ-CLI-0014, REQ-CLI-0015, BUG-0036
#[test]
fn a_hosted_program_links_in_a_plain_prompt() {
    let root = std::env::temp_dir().join(format!("actus-windows-link-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create the project directory");
    fs::write(
        root.join("hello.act"),
        "\"\"\"Entry point of the Windows link check: takes no input and exits with status zero.\"\"\"\nverb main() -> Int { return 0; }\n",
    )
    .expect("write the program");

    let build = fresh_install_command(&root)
        .args(["build", "--emit", "exe", "-o", "hello.exe", "hello.act"])
        .output()
        .expect("run actus build");
    assert!(
        build.status.success(),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let program = Command::new(root.join("hello.exe")).output().expect("run the linked program");
    assert_eq!(program.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}
