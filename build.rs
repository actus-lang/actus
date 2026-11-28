use std::env;
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;

fn main() {
    println!("cargo:rerun-if-changed=src/runtime");
    println!("cargo:rerun-if-changed=.cargo/config.toml");
    println!("cargo:rerun-if-changed=docs/language/diagnostics");
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_LLVM");
    println!("cargo:rerun-if-env-changed=DEP_LLVM_23_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=LLVM_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=LLVM_SYS_231_PREFIX");
    println!("cargo:rustc-check-cfg=cfg(coverage)");
    println!("cargo:rustc-check-cfg=cfg(actus_test_faults)");

    if env::var_os("CARGO_FEATURE_LLVM").is_some() {
        emit_llvm_identity_rerun_directives();
    }

    let output_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo must provide OUT_DIR"));
    generate_diagnostic_catalog(&output_dir);
    let archive = output_dir.join("libactus_runtime.a");
    let rustc = env::var_os("RUSTC").expect("Cargo must provide RUSTC");
    let mut command = Command::new(rustc);
    command
        .args(["--edition", "2024", "--crate-type", "staticlib"])
        .arg("--crate-name")
        .arg("actus_runtime")
        .arg("src/runtime/mod.rs");
    if env::var_os("CARGO_FEATURE_TEST_FAULT_INJECTION").is_some() {
        command.args(["--cfg", "actus_test_faults"]);
    }
    let status = command
        .arg("-o")
        .arg(&archive)
        .status()
        .expect("failed to invoke rustc for the native runtime");
    assert!(status.success(), "native runtime compilation failed");
    println!("cargo:rustc-env=ACTUS_RUNTIME_ARCHIVE={}", archive.display());

    if env::var_os("CARGO_FEATURE_LLVM").is_some() {
        let identity = validate_llvm_selection();
        emit_identity(&identity);
        build_llvm_target_options_shim();
    } else {
        emit_identity(&LlvmBuildIdentity::not_built());
    }
}

/// Writes `diagnostic_catalog.txt` into `output_dir`: every catalog entry
/// `docs/language/diagnostics/E####.md`, sorted by code and joined with the
/// ASCII record separator U+001E, so the compiler carries the explanations it
/// ships with (ADR-0123). The directory is read from the package root, so an
/// archived package builds the same text. Each entry must begin with the
/// heading `# <code>: ` and must not contain U+001E, which the runtime
/// splitting relies on.
fn generate_diagnostic_catalog(output_dir: &std::path::Path) {
    const RECORD_SEPARATOR: char = '\u{1e}';
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo must provide it"));
    let directory = root.join("docs/language/diagnostics");
    let mut codes: Vec<String> = std::fs::read_dir(&directory)
        .expect("the diagnostic catalog directory must exist")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".md").map(str::to_owned))
        .filter(|code| {
            code.len() == 5
                && code.starts_with('E')
                && code[1..].bytes().all(|byte| byte.is_ascii_digit())
        })
        .collect();
    codes.sort();
    let mut catalog = String::new();
    for (index, code) in codes.iter().enumerate() {
        let path = directory.join(format!("{code}.md"));
        let markdown = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read `{}`: {error}", path.display()));
        assert!(
            !markdown.contains(RECORD_SEPARATOR),
            "`{}` contains the record separator U+001E, which the catalog reserves",
            path.display()
        );
        assert!(
            markdown.starts_with(&format!("# {code}: ")),
            "`{}` must begin with the heading `# {code}: `",
            path.display()
        );
        if index > 0 {
            catalog.push(RECORD_SEPARATOR);
        }
        catalog.push_str(&markdown);
    }
    std::fs::write(output_dir.join("diagnostic_catalog.txt"), catalog)
        .expect("failed to write the diagnostic catalog");
}

#[derive(Deserialize)]
struct BundledToolchainManifest {
    llvm_version: String,
    source_revision: String,
    host_triple: Option<String>,
}

#[derive(Deserialize)]
struct ArchiveManifest {
    sha256: String,
}

#[derive(Deserialize)]
struct ReleaseManifest {
    release_tag: String,
    archives: std::collections::BTreeMap<String, ArchiveManifest>,
}

struct LlvmBuildIdentity {
    version: String,
    status: &'static str,
    release_tag: String,
    archive_sha256: String,
    source_revision: String,
    host_triple: String,
}

impl LlvmBuildIdentity {
    fn not_built() -> Self {
        Self {
            version: "not-built".to_owned(),
            status: "not-built",
            release_tag: String::new(),
            archive_sha256: String::new(),
            source_revision: String::new(),
            host_triple: env::var("HOST").unwrap_or_else(|_| "unknown".to_owned()),
        }
    }
}

fn validate_llvm_selection() -> LlvmBuildIdentity {
    let repository_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bundled_prefix = repository_root.join(".actus-toolchain/llvm-23.1.2");
    let selected_prefix = selected_llvm_prefix(&repository_root);

    let bundled_identity = bundled_prefix.canonicalize().unwrap_or_else(|_| bundled_prefix.clone());
    let selected_identity =
        selected_prefix.canonicalize().unwrap_or_else(|_| selected_prefix.clone());
    if selected_identity == bundled_identity {
        if !selected_prefix.is_dir() {
            panic!(
                "the verified LLVM toolchain is missing at `{}`; run scripts/bootstrap_llvm.sh or scripts/bootstrap_llvm.ps1",
                selected_prefix.display()
            );
        }
        let bundled_manifest = selected_prefix.join("share/actus/toolchain.json");
        let bundled_manifest: BundledToolchainManifest = read_json(&bundled_manifest);
        let host_triple = bundled_manifest
            .host_triple
            .clone()
            .unwrap_or_else(|| env::var("HOST").unwrap_or_else(|_| "unknown".to_owned()));
        let release_manifest_path = repository_root.join("toolchains/llvm/llvm-23.1.2.json");
        let release_manifest: ReleaseManifest = read_json(&release_manifest_path);
        let archive = release_manifest.archives.get(&host_triple).unwrap_or_else(|| {
            panic!("LLVM release manifest has no archive for bundled host `{host_triple}`")
        });
        assert_eq!(
            bundled_manifest.llvm_version, "23.1.2",
            "bundled LLVM manifest has an unsupported version"
        );
        return LlvmBuildIdentity {
            version: bundled_manifest.llvm_version,
            status: "verified",
            release_tag: release_manifest.release_tag,
            archive_sha256: archive.sha256.clone(),
            source_revision: bundled_manifest.source_revision,
            host_triple,
        };
    }

    let llvm_config_name = if cfg!(windows) { "bin/llvm-config.exe" } else { "bin/llvm-config" };
    let llvm_config = selected_prefix.join(llvm_config_name);
    if !llvm_config.is_file() {
        panic!(
            "LLVM_SYS_231_PREFIX points to `{}`, but `{}` is missing",
            selected_prefix.display(),
            llvm_config.display()
        );
    }
    let version = command_output(&llvm_config, "--version");
    println!(
        "cargo:warning=LLVM toolchain override is unverified: prefix `{}`, version `{}`",
        selected_prefix.display(),
        version.trim()
    );
    LlvmBuildIdentity {
        version: version.trim().to_owned(),
        status: "unverified",
        release_tag: String::new(),
        archive_sha256: String::new(),
        source_revision: String::new(),
        host_triple: env::var("HOST").unwrap_or_else(|_| "unknown".to_owned()),
    }
}

fn selected_llvm_prefix(repository_root: &std::path::Path) -> PathBuf {
    env::var_os("LLVM_SYS_231_PREFIX")
        .map(PathBuf::from)
        .map(|prefix| if prefix.is_absolute() { prefix } else { repository_root.join(prefix) })
        .unwrap_or_else(|| repository_root.join(".actus-toolchain/llvm-23.1.2"))
}

fn emit_llvm_identity_rerun_directives() {
    let repository_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let selected_prefix = selected_llvm_prefix(&repository_root);
    let bundled_prefix = repository_root.join(".actus-toolchain/llvm-23.1.2");
    let bundled_manifest = selected_prefix.join("share/actus/toolchain.json");
    if bundled_manifest.is_file() {
        println!("cargo:rerun-if-changed={}", bundled_manifest.display());
    }
    if selected_prefix.canonicalize().ok() == bundled_prefix.canonicalize().ok() {
        let release_manifest = repository_root.join("toolchains/llvm/llvm-23.1.2.json");
        if release_manifest.is_file() {
            println!("cargo:rerun-if-changed={}", release_manifest.display());
        }
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &std::path::Path) -> T {
    let contents = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read `{}`: {error}", path.display()));
    serde_json::from_str(&contents)
        .unwrap_or_else(|error| panic!("invalid JSON in `{}`: {error}", path.display()))
}

fn emit_identity(identity: &LlvmBuildIdentity) {
    println!("cargo:rustc-env=ACTUS_LLVM_VERSION={}", identity.version);
    println!("cargo:rustc-env=ACTUS_LLVM_STATUS={}", identity.status);
    println!("cargo:rustc-env=ACTUS_LLVM_RELEASE_TAG={}", identity.release_tag);
    println!("cargo:rustc-env=ACTUS_LLVM_ARCHIVE_SHA256={}", identity.archive_sha256);
    println!("cargo:rustc-env=ACTUS_LLVM_SOURCE_REVISION={}", identity.source_revision);
    println!("cargo:rustc-env=ACTUS_HOST_TRIPLE={}", identity.host_triple);
    println!("cargo:rustc-env=ACTUS_GIT_COMMIT={}", git_commit());
}

/// The source commit, from `ACTUS_SOURCE_COMMIT` when a release build sets it
/// (a build container may not be allowed to read the checkout's git metadata),
/// otherwise from `git rev-parse`.
fn git_commit() -> String {
    println!("cargo:rerun-if-env-changed=ACTUS_SOURCE_COMMIT");
    if let Ok(commit) = env::var("ACTUS_SOURCE_COMMIT") {
        assert!(
            commit.len() >= 12 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "ACTUS_SOURCE_COMMIT must be a hexadecimal commit id of at least 12 characters"
        );
        return commit[..12].to_ascii_lowercase();
    }
    Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|commit| commit.trim().to_owned())
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

fn build_llvm_target_options_shim() {
    let llvm_config = env::var_os("DEP_LLVM_23_CONFIG_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("LLVM feature enabled but llvm-sys did not provide llvm-config"));
    println!("cargo:rustc-env=ACTUS_LLVM_CONFIG_PATH={}", llvm_config.display());
    let version = command_output(&llvm_config, "--version");
    let version = version.split_whitespace().next().unwrap_or_default();
    let mut components = version.split('.');
    let compatible = components.next() == Some("23") && components.next() == Some("1");
    assert!(
        compatible,
        "LLVM target-options shim requires LLVM 23.1, found `{version}` from `{}`",
        llvm_config.display()
    );
    let cxxflags = command_output(&llvm_config, "--cxxflags");
    let mut build = cc::Build::new();
    build.cpp(true).file("src/codegen/llvm/shim/target_options.cpp");
    for flag in cxxflags.split_whitespace() {
        build.flag(flag);
    }
    build.compile("actus_llvm_target_options");
    println!("cargo:rerun-if-changed=src/codegen/llvm/shim/target_options.cpp");
}

fn command_output(program: &std::path::Path, argument: &str) -> String {
    let output = Command::new(program)
        .arg(argument)
        .output()
        .unwrap_or_else(|error| panic!("failed to run `{}`: {error}", program.display()));
    assert!(
        output.status.success(),
        "`{} {argument}` failed: {}",
        program.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap_or_else(|error| {
        panic!("`{} {argument}` returned non-UTF-8 output: {error}", program.display())
    })
}
