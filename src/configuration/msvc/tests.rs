//! Unit tests of the Windows library discovery. They use temporary directory
//! trees and a fixed probe, so they run on every host (ADR-0138).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::discovery::{HostProbe, discover};
use super::environment::{
    parse_installation_path, parse_kits_root, search_paths, windows_architecture,
};
use crate::diagnostics::STRICT_WINDOWS_LIBRARIES_MISSING;
use crate::target::TargetSpec;

/// A directory tree in the temporary directory, removed when it is dropped.
struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-msvc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).expect("create the tree root");
        Self { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn file(&self, relative: &str) -> PathBuf {
        let path = self.path(relative);
        std::fs::create_dir_all(path.parent().expect("a file has a parent")).expect("mkdir");
        std::fs::write(&path, b"").expect("write the empty library");
        path
    }

    /// A toolset `VC\Tools\MSVC\<version>` with `libcmt.lib` for `arch`.
    fn toolset(&self, installation: &str, version: &str, arch: &str) -> PathBuf {
        let relative = format!("{installation}/VC/Tools/MSVC/{version}/lib/{arch}/libcmt.lib");
        self.file(&relative).parent().expect("lib directory").to_path_buf()
    }

    /// An SDK `Lib\<version>` with `kernel32.lib` and `libucrt.lib` for `arch`.
    fn sdk(&self, root: &str, version: &str, arch: &str) -> (PathBuf, PathBuf) {
        let user_mode = self.file(&format!("{root}/Lib/{version}/um/{arch}/kernel32.lib"));
        let universal = self.file(&format!("{root}/Lib/{version}/ucrt/{arch}/libucrt.lib"));
        (
            user_mode.parent().expect("um directory").to_path_buf(),
            universal.parent().expect("ucrt directory").to_path_buf(),
        )
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[derive(Default)]
struct FixedProbe {
    variables: BTreeMap<String, String>,
    installation: Option<PathBuf>,
    kits_root: Option<PathBuf>,
}

impl FixedProbe {
    fn with(mut self, name: &str, value: &Path) -> Self {
        self.variables.insert(name.to_owned(), value.display().to_string());
        self
    }
}

impl HostProbe for FixedProbe {
    fn variable(&self, name: &str) -> Option<String> {
        self.variables.get(name).cloned().filter(|value| !value.is_empty())
    }

    fn visual_studio_installation(&self) -> Option<PathBuf> {
        self.installation.clone()
    }

    fn windows_kits_root(&self) -> Option<PathBuf> {
        self.kits_root.clone()
    }
}

fn target(triple: &str) -> TargetSpec {
    TargetSpec::parse(triple).expect("a Windows target parses")
}

/// REQ-CLI-0013
#[test]
fn lib_set_adds_nothing() {
    let probe = FixedProbe::default().with("LIB", Path::new("C:\\somewhere"));
    let paths = search_paths(&probe, &target("x86_64-pc-windows-msvc"))
        .expect("LIB set needs no discovery");
    assert!(paths.is_empty());
}

/// REQ-CLI-0013
#[test]
fn an_empty_lib_counts_as_unset() {
    let probe = FixedProbe::default().with("LIB", Path::new(""));
    let error = search_paths(&probe, &target("x86_64-pc-windows-msvc"))
        .expect_err("an empty LIB must not hide a missing library");
    assert_eq!(error.code(), STRICT_WINDOWS_LIBRARIES_MISSING);
}

/// REQ-CLI-0014, REQ-CLI-0015
#[test]
fn the_developer_prompt_variables_are_used() {
    let tree = Tree::new();
    let toolset = tree.toolset("vs", "14.40.1", "x64");
    let (user_mode, universal) = tree.sdk("kits", "10.0.22621.0", "x64");
    let probe = FixedProbe::default()
        .with("VCToolsInstallDir", &tree.path("vs/VC/Tools/MSVC/14.40.1"))
        .with("WindowsSdkDir", &tree.path("kits"))
        .with("WindowsSDKLibVersion", Path::new("10.0.22621.0\\"));
    let paths = discover(&probe, "x64").expect("the variables name complete libraries");
    assert_eq!(paths, [toolset, user_mode, universal]);
}

/// REQ-CLI-0014
#[test]
fn vswhere_picks_the_highest_toolset_that_has_libcmt() {
    let tree = Tree::new();
    tree.toolset("vs", "14.9.0", "x64");
    let expected = tree.toolset("vs", "14.10.5", "x64");
    // A newer toolset without libcmt.lib for x64 is skipped.
    std::fs::create_dir_all(tree.path("vs/VC/Tools/MSVC/14.11.0/lib/arm64")).expect("mkdir");
    tree.sdk("kits", "10.0.1.0", "x64");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        kits_root: Some(tree.path("kits")),
        ..FixedProbe::default()
    };
    let paths = discover(&probe, "x64").expect("vswhere finds a complete toolset");
    assert_eq!(paths[0], expected, "14.10 is above 14.9 and 14.11 has no libcmt.lib");
}

/// REQ-CLI-0014
#[test]
fn an_incomplete_environment_toolset_falls_back_to_vswhere() {
    let tree = Tree::new();
    let expected = tree.toolset("vs", "14.40.1", "x64");
    tree.sdk("kits", "10.0.1.0", "x64");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        kits_root: Some(tree.path("kits")),
        ..FixedProbe::default().with("VCToolsInstallDir", &tree.path("elsewhere"))
    };
    assert_eq!(discover(&probe, "x64").expect("fallback")[0], expected);
}

/// REQ-CLI-0015
#[test]
fn the_registry_root_precedes_the_default_root() {
    let tree = Tree::new();
    tree.toolset("vs", "14.40.1", "x64");
    let (registry_um, _) = tree.sdk("registry", "10.0.1.0", "x64");
    tree.sdk("files/Windows Kits/10", "10.0.9.0", "x64");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        kits_root: Some(tree.path("registry")),
        ..FixedProbe::default().with("ProgramFiles(x86)", &tree.path("files"))
    };
    assert_eq!(discover(&probe, "x64").expect("registry root")[1], registry_um);
}

/// REQ-CLI-0015
#[test]
fn the_default_root_is_used_without_a_registry_value() {
    let tree = Tree::new();
    tree.toolset("vs", "14.40.1", "x64");
    let (default_um, _) = tree.sdk("files/Windows Kits/10", "10.0.9.0", "x64");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        ..FixedProbe::default().with("ProgramFiles(x86)", &tree.path("files"))
    };
    assert_eq!(discover(&probe, "x64").expect("default root")[1], default_um);
}

/// REQ-CLI-0015
#[test]
fn the_highest_sdk_with_both_um_and_ucrt_wins() {
    let tree = Tree::new();
    tree.toolset("vs", "14.40.1", "x64");
    tree.sdk("kits", "10.0.19041.0", "x64");
    let (expected_um, expected_ucrt) = tree.sdk("kits", "10.0.22000.0", "x64");
    // The newest version has `um` only: it is skipped.
    tree.file("kits/Lib/10.0.26100.0/um/x64/kernel32.lib");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        kits_root: Some(tree.path("kits")),
        ..FixedProbe::default()
    };
    let paths = discover(&probe, "x64").expect("a complete SDK exists");
    assert_eq!(paths[1..], [expected_um, expected_ucrt]);
}

/// REQ-CLI-0017
#[test]
fn the_architecture_names_the_library_directory() {
    for (triple, expected) in [
        ("x86_64-pc-windows-msvc", Some("x64")),
        ("aarch64-pc-windows-msvc", Some("arm64")),
        ("i686-pc-windows-msvc", Some("x86")),
        ("i586-pc-windows-msvc", Some("x86")),
        ("riscv64gc-unknown-linux-gnu", None),
    ] {
        assert_eq!(windows_architecture(&target(triple).architecture), expected, "{triple}");
    }
}

/// REQ-CLI-0017
#[test]
fn the_libraries_are_taken_from_the_architecture_directory() {
    let tree = Tree::new();
    let toolset = tree.toolset("vs", "14.40.1", "arm64");
    tree.toolset("vs", "14.40.1", "x64");
    let (user_mode, universal) = tree.sdk("kits", "10.0.1.0", "arm64");
    let probe = FixedProbe {
        installation: Some(tree.path("vs")),
        kits_root: Some(tree.path("kits")),
        ..FixedProbe::default()
    };
    let paths = search_paths(&probe, &target("aarch64-pc-windows-msvc")).expect("arm64 libraries");
    assert_eq!(paths, [toolset, user_mode, universal]);
}

/// REQ-CLI-0016
#[test]
fn nothing_found_names_both_missing_parts_and_what_to_install() {
    let tree = Tree::new();
    let probe = FixedProbe::default().with("ProgramFiles(x86)", &tree.path("files"));
    let error =
        search_paths(&probe, &target("x86_64-pc-windows-msvc")).expect_err("nothing is installed");
    assert_eq!(error.code(), STRICT_WINDOWS_LIBRARIES_MISSING);
    let message = error.to_string();
    assert!(
        message.contains("the MSVC toolset and the Windows SDK libraries were not found"),
        "{message}"
    );
    assert!(message.contains("VCToolsInstallDir is not set"), "{message}");
    assert!(message.contains("vswhere.exe found no Visual Studio"), "{message}");
    assert!(message.contains("registry KitsRoot10 is not set"), "{message}");
    assert!(message.contains("default root"), "{message}");
    assert!(message.contains("\"Build Tools for Visual Studio\""), "{message}");
    assert!(message.contains("\"Desktop development with C++\""), "{message}");
    assert!(message.contains("Developer Command Prompt"), "{message}");
}

/// REQ-CLI-0016
#[test]
fn the_failure_prints_without_a_file_under_its_code() {
    let tree = Tree::new();
    let probe = FixedProbe::default().with("ProgramFiles(x86)", &tree.path("files"));
    let error = search_paths(&probe, &target("x86_64-pc-windows-msvc")).expect_err("nothing");
    let report = error.report();
    assert!(
        report.starts_with(
            "error[E1883]: cannot link for `x86_64-pc-windows-msvc`: LIB is not set and the MSVC toolset and the Windows SDK libraries were not found. Searched: MSVC toolset: "
        ),
        "{report}"
    );
    let link_error = crate::codegen::NativeLinkError::from(error);
    assert_eq!(link_error.code(), Some(STRICT_WINDOWS_LIBRARIES_MISSING));
    assert_eq!(link_error.report().as_deref(), Some(report.as_str()));
}

/// REQ-CLI-0016
#[test]
fn only_the_missing_part_is_named() {
    let tree = Tree::new();
    tree.toolset("vs", "14.40.1", "x64");
    let probe = FixedProbe { installation: Some(tree.path("vs")), ..FixedProbe::default() };
    let sdk = discover(&probe, "x64").expect_err("no SDK is installed");
    assert!(sdk.toolset.is_none() && sdk.sdk.is_some());
    let message = sdk.message("x86_64-pc-windows-msvc");
    assert!(message.contains("the Windows SDK libraries were not found"), "{message}");
    assert!(!message.contains("MSVC toolset:"), "{message}");

    tree.sdk("kits", "10.0.1.0", "x64");
    let probe = FixedProbe { kits_root: Some(tree.path("kits")), ..FixedProbe::default() };
    let toolset = discover(&probe, "x64").expect_err("no toolset is installed");
    assert!(toolset.toolset.is_some() && toolset.sdk.is_none());
    let message = toolset.message("x86_64-pc-windows-msvc");
    assert!(message.contains("the MSVC toolset libraries were not found"), "{message}");
    assert!(!message.contains("Windows SDK:"), "{message}");
}

/// REQ-CLI-0016, REQ-CLI-0017
#[test]
fn an_architecture_without_a_windows_layout_fails_with_the_same_code() {
    let error = search_paths(&FixedProbe::default(), &target("riscv64gc-unknown-linux-gnu"))
        .expect_err("riscv64 has no Windows library layout");
    assert_eq!(error.code(), STRICT_WINDOWS_LIBRARIES_MISSING);
    assert!(error.to_string().contains("no Windows library layout"), "{error}");
}

#[test]
fn vswhere_and_registry_output_are_parsed() {
    assert_eq!(
        parse_installation_path("\r\nC:\\VS\\BuildTools\r\n"),
        Some(PathBuf::from("C:\\VS\\BuildTools"))
    );
    assert_eq!(parse_installation_path("  \r\n"), None);
    let registry = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows Kits\\Installed Roots\r\n    KitsRoot10    REG_SZ    C:\\Program Files (x86)\\Windows Kits\\10\\\r\n";
    assert_eq!(
        parse_kits_root(registry),
        Some(PathBuf::from("C:\\Program Files (x86)\\Windows Kits\\10\\"))
    );
    assert_eq!(parse_kits_root("    KitsRoot81    REG_SZ    C:\\x\r\n"), None);
}
