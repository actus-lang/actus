use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::manifest::{
    ActusManifest, BuildManifest, BuildProfile, OptimizationLevel, ProfilesManifest, RuntimeProfile,
};
use super::types::{CompilerConfiguration, LinkLibrary, NativeBackendConfiguration};
use super::{ConfigurationError, EntryContract, LinkerFlavor};
use crate::diagnostics::{STRICT_BUNDLED_COMPONENT_MISSING, STRICT_LINKER_IDENTITY_MISMATCH};
use crate::target::{TargetSpec, TargetSpecError};

pub(super) fn build_settings(
    build: BuildManifest,
    profiles: ProfilesManifest,
    environment: &CompilerConfiguration,
    directory: &Path,
) -> (BuildProfile, NativeBackendConfiguration, Vec<LinkLibrary>, Vec<PathBuf>, Option<PathBuf>) {
    let profile = build.profile.unwrap_or(environment.profile);
    let verify_no_float_ir = build.verify_no_float_ir.unwrap_or(false);
    let native_backend = NativeBackendConfiguration::new(
        build.native_module.unwrap_or_else(|| environment.native_backend.module_name().to_owned()),
        build.position_independent.unwrap_or(environment.native_backend.position_independent()),
    )
    .with_backend(build.backend.unwrap_or(environment.native_backend.backend()))
    .with_optimization_level(optimization_level(profile, profiles));
    let native_backend = if verify_no_float_ir {
        native_backend.with_no_float_ir_verification()
    } else {
        native_backend
    };
    let libraries = build
        .libraries
        .into_iter()
        .map(|library| LinkLibrary::new(library.name, library.kind))
        .collect();
    let library_paths = build.library_paths.into_iter().map(|path| directory.join(path)).collect();
    let linker_script = build.linker_script.map(|path| directory.join(path));
    (profile, native_backend, libraries, library_paths, linker_script)
}

pub(super) fn optimization_level(
    profile: BuildProfile,
    profiles: ProfilesManifest,
) -> OptimizationLevel {
    let configured = match profile {
        BuildProfile::Debug => profiles.debug.opt_level,
        BuildProfile::Release => profiles.release.opt_level,
        BuildProfile::Size => profiles.size.opt_level,
    };
    configured.unwrap_or(match profile {
        BuildProfile::Debug => OptimizationLevel::None,
        BuildProfile::Release => OptimizationLevel::Speed,
        BuildProfile::Size => OptimizationLevel::Size,
    })
}

pub(super) fn resolve_manifest_target(
    manifest: &ActusManifest,
    environment: &CompilerConfiguration,
) -> Result<(TargetSpec, LinkerFlavor, EntryContract, OsString, bool), ConfigurationError> {
    let target = manifest
        .build
        .target
        .as_deref()
        .map(TargetSpec::parse)
        .transpose()
        .map_err(|error: TargetSpecError| {
            ConfigurationError::new(error.to_string()).at_key("build.target")
        })?
        .unwrap_or_else(|| environment.target.clone());
    let linker_flavor = manifest.build.linker_flavor.unwrap_or(target.linker_flavor());
    let entry_contract = manifest.build.entry_contract.unwrap_or_else(|| target.entry_contract());
    let environment_linker = std::env::var_os(super::types::LINKER_ENVIRONMENT_VARIABLE);
    let manifest_linker = manifest.build.linker.as_deref().map(OsString::from);
    let linker_explicit = environment_linker.is_some() || manifest_linker.is_some();
    let linker = if let Some(linker) = environment_linker {
        linker
    } else if let Some(linker) = manifest_linker {
        linker
    } else if cfg!(feature = "llvm")
        && entry_contract == EntryContract::Freestanding
        && target.arm32_profile().is_some()
    {
        bundled_component(&target, "ld.lld")?
    } else {
        default_linker(&target)
    };
    Ok((target, linker_flavor, entry_contract, linker, linker_explicit))
}

/// The bundled `ld.lld` of the toolchain, in the version-checked form of
/// [`bundled_component`], when there is a bundled toolchain at all; `None`
/// when there is none, so the caller keeps the default `lld-link.exe` from
/// `PATH`. A hosted `*-windows-msvc` link without an explicit linker uses it,
/// in the COFF flavor (REQ-CLI-0012).
pub(crate) fn bundled_hosted_coff_linker(
    target: &TargetSpec,
) -> Result<Option<OsString>, ConfigurationError> {
    if bundled_toolchain_root(target).is_none() {
        return Ok(None);
    }
    bundled_component(target, "ld.lld").map(Some)
}

pub(crate) fn bundled_component(
    target: &TargetSpec,
    component: &str,
) -> Result<OsString, ConfigurationError> {
    let kind =
        if target.entry_contract() == EntryContract::Hosted { "hosted" } else { "freestanding" };
    let missing = || {
        ConfigurationError::environment(
            STRICT_BUNDLED_COMPONENT_MISSING,
            format!(
                "bundled component `{component}` is missing for {kind} target `{}`; run scripts/bootstrap_llvm.sh or scripts/bootstrap_llvm.ps1",
                target.triple()
            ),
        )
    };
    let root = bundled_toolchain_root(target).ok_or_else(missing)?;
    let candidate =
        root.join("lib/actus/bin").join(format!("{component}{}", std::env::consts::EXE_SUFFIX));
    if !candidate.is_file() {
        return Err(missing());
    }
    if component == "ld.lld" {
        validate_bundled_linker_version(&candidate)?;
    }
    Ok(candidate.into_os_string())
}

fn validate_bundled_linker_version(path: &Path) -> Result<(), ConfigurationError> {
    let output = std::process::Command::new(path).arg("--version").output().map_err(|error| {
        ConfigurationError::environment(
            STRICT_LINKER_IDENTITY_MISMATCH,
            format!("cannot verify bundled linker `{}`: {error}", path.display()),
        )
    })?;
    let version = String::from_utf8_lossy(&output.stdout);
    if output.status.success() && version.contains("LLD 23.1.2") {
        return Ok(());
    }
    let message = if output.status.success() && !version.trim().is_empty() {
        format!("bundled linker `{}` is not LLVM LLD 23.1.2: {}", path.display(), version.trim())
    } else {
        format!(
            "bundled linker `{}` is not LLVM LLD 23.1.2: `--version` {}{}",
            path.display(),
            describe_run_end(&output),
            describe_run_output(&output)
        )
    };
    Err(ConfigurationError::environment(STRICT_LINKER_IDENTITY_MISMATCH, message))
}

/// How a linker version run ended, so E1881 is never blank (bug #178). On
/// Windows the exit code is also shown as the hexadecimal NTSTATUS.
fn describe_run_end(output: &std::process::Output) -> String {
    match output.status.code() {
        Some(code) if cfg!(windows) => {
            format!("ended with exit code {code} ({:#010X})", code as u32)
        }
        Some(code) => format!("ended with exit code {code}"),
        None => format!("was stopped without an exit code ({})", output.status),
    }
}

/// The version text and standard error a failed linker version run printed.
fn describe_run_output(output: &std::process::Output) -> String {
    let printed = String::from_utf8_lossy(&output.stdout);
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    let mut text = String::new();
    if printed.trim().is_empty() {
        text.push_str(" and printed no version");
    } else {
        text.push_str(&format!(" and printed `{}`", printed.trim()));
    }
    if !diagnostics.trim().is_empty() {
        text.push_str(&format!("; stderr: {}", diagnostics.trim()));
    }
    text
}

pub(crate) fn bundled_builtins(target: &TargetSpec) -> Result<PathBuf, ConfigurationError> {
    let root = bundled_toolchain_root(target).ok_or_else(|| {
        ConfigurationError::environment(
            STRICT_BUNDLED_COMPONENT_MISSING,
            format!("bundled component `libclang_rt.builtins.a` is missing for freestanding target `{}`; run scripts/bootstrap_llvm.sh or scripts/bootstrap_llvm.ps1", target.triple()),
        )
    })?;
    let manifest = root.join("share/actus/toolchain.json");
    let contents = std::fs::read_to_string(&manifest).map_err(|error| {
        ConfigurationError::environment(
            STRICT_BUNDLED_COMPONENT_MISSING,
            format!("cannot read bundled toolchain manifest `{}`: {error}", manifest.display()),
        )
    })?;
    let value: serde_json::Value = serde_json::from_str(&contents).map_err(|error| {
        ConfigurationError::environment(
            STRICT_BUNDLED_COMPONENT_MISSING,
            format!("cannot parse bundled toolchain manifest `{}`: {error}", manifest.display()),
        )
    })?;
    let target_name = target.triple().to_string();
    let relative = value
        .get("compiler_rt_builtins")
        .and_then(|entries| entries.get(&target_name))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            ConfigurationError::environment(
                STRICT_LINKER_IDENTITY_MISMATCH,
                format!("bundled toolchain has no builtins entry for target `{target_name}`"),
            )
        })?;
    let builtins = root.join(relative);
    if !builtins.is_file() {
        return Err(ConfigurationError::environment(
            STRICT_BUNDLED_COMPONENT_MISSING,
            format!(
                "bundled component `libclang_rt.builtins.a` is missing at `{}`",
                builtins.display()
            ),
        ));
    }
    Ok(builtins)
}

fn bundled_toolchain_root(target: &TargetSpec) -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let install_root = executable.parent()?.join("..");
    if install_root.join("share/actus/toolchain.json").is_file() {
        return Some(install_root);
    }
    let config = option_env!("ACTUS_LLVM_CONFIG_PATH")?;
    let prefix = Path::new(config).parent()?.parent()?;
    let uses_bundled_linker = target.arm32_profile().is_some() || is_hosted_msvc(target);
    (uses_bundled_linker && prefix.join("share/actus/toolchain.json").is_file())
        .then(|| prefix.to_path_buf())
}

/// A hosted `*-windows-msvc` target, which links with the bundled LLD in the
/// COFF flavor (REQ-CLI-0012).
fn is_hosted_msvc(target: &TargetSpec) -> bool {
    target.linker_flavor() == LinkerFlavor::Msvc && target.entry_contract() == EntryContract::Hosted
}

pub(super) fn default_linker(target: &TargetSpec) -> OsString {
    OsString::from(target.default_linker())
}

pub(super) fn runtime_source_root(
    runtime: RuntimeProfile,
) -> Result<Option<PathBuf>, ConfigurationError> {
    if runtime != RuntimeProfile::Std {
        return Ok(None);
    }
    compiler_owned_std_source_root().map(Some).ok_or_else(|| {
        ConfigurationError::environment(
            crate::diagnostics::STRICT_RUNTIME_METADATA_MISSING,
            "runtime profile `std` cannot locate the compiler-owned standard library".to_owned(),
        )
    })
}

/// The source root of the compiler-owned standard library, as configured:
/// the first candidate directory that exists. The path keeps the spelling it
/// was configured with, so diagnostics and tools show the path the user gave.
pub(super) fn compiler_owned_std_source_root() -> Option<PathBuf> {
    builtin_root_candidates().into_iter().find(|path| path.is_dir())
}

/// The canonical form of that source root. Package identity compares paths
/// only in this form, so a symlinked or differently spelled path to the same
/// directory (`/var` and `/private/var` on macOS, `\\?\` prefixes on
/// Windows) names the same package.
pub(super) fn compiler_owned_std_canonical_root() -> Option<PathBuf> {
    compiler_owned_std_source_root().and_then(|root| fs::canonicalize(root).ok())
}

pub(super) fn runtime_identity(
    runtime: RuntimeProfile,
    source_root: Option<&Path>,
) -> Result<(Option<String>, Option<String>), ConfigurationError> {
    let Some(source_root) = source_root else {
        return Ok((None, None));
    };
    let package_root = source_root.parent().ok_or_else(|| {
        ConfigurationError::environment(
            crate::diagnostics::STRICT_RUNTIME_METADATA_MISSING,
            "builtin standard-library root has no package parent".to_owned(),
        )
    })?;
    let manifest_path = package_root.join("Actus.toml");
    let manifest = super::manifest::read_with_compiler_std(&manifest_path, Some(&manifest_path))?;
    let checksum = super::checksum::content_checksum(package_root)?;
    if runtime != RuntimeProfile::Std {
        return Ok((None, None));
    }
    Ok((Some(manifest.package.version), Some(checksum)))
}

pub(super) fn runtime_module_roots(
    runtime: RuntimeProfile,
    entry_contract: EntryContract,
) -> Result<std::collections::BTreeMap<String, PathBuf>, ConfigurationError> {
    let Some(source_root) = runtime_source_root(runtime)? else {
        return Ok(std::collections::BTreeMap::new());
    };
    let package_root = source_root.parent().ok_or_else(|| {
        ConfigurationError::environment(
            crate::diagnostics::STRICT_RUNTIME_METADATA_MISSING,
            "builtin standard-library root has no package parent".to_owned(),
        )
    })?;
    let manifest_path = package_root.join("Actus.toml");
    let manifest = super::manifest::read_with_compiler_std(&manifest_path, Some(&manifest_path))?;
    let Some(runtime_manifest) = manifest.runtime else {
        return Err(ConfigurationError::environment(
            crate::diagnostics::STRICT_RUNTIME_METADATA_MISSING,
            "builtin standard library is missing its runtime registry".to_owned(),
        ));
    };
    let mut roots = std::collections::BTreeMap::new();
    for module in runtime_manifest.modules {
        if !module.targets.iter().any(|target| target.applies_to(entry_contract)) {
            continue;
        }
        let module_root = package_root.join(module.path);
        if !module_root.is_dir() {
            return Err(ConfigurationError::environment(
                crate::diagnostics::STRICT_CONFIGURATION_FAILURE,
                format!(
                    "builtin standard-library module `{}` path does not exist: {}",
                    module.name,
                    module_root.display()
                ),
            ));
        }
        roots.insert(module.name, module_root);
    }
    Ok(roots)
}

fn builtin_root_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(sysroot) = std::env::var_os("ACTUS_SYSROOT") {
        let root = PathBuf::from(sysroot);
        candidates.push(root.join("std/src"));
        candidates.push(root.join("library/std/src"));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(parent) = executable.parent()
    {
        candidates.push(parent.join("../lib/actus/std/src"));
        candidates.push(parent.join("../share/actus/std/src"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std/src"));
    candidates
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::validate_bundled_linker_version;

    /// Runs the version check of the fake linker at `path`, again while the
    /// kernel reports the script busy. Another test thread that forks while
    /// this one still has the script open for writing keeps the write handle
    /// in its child until that child calls exec, and running the script in
    /// that short window fails with "Text file busy" (os error 26).
    #[cfg(unix)]
    fn check_fake_linker(path: &std::path::Path) -> super::ConfigurationError {
        for _ in 0..100 {
            let error = validate_bundled_linker_version(path).expect_err("the fake linker fails");
            if !error.report().contains("(os error 26)") {
                return error;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the fake linker at `{}` stayed busy", path.display());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_bundled_linker_with_the_wrong_version() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!("actus-fake-ld-{}", std::process::id()));
        std::fs::write(&path, "#!/bin/sh\nprintf 'LLD 22.1.0\\n'\n").expect("write fake linker");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("make fake linker executable");
        let error = check_fake_linker(&path);
        assert_eq!(error.code, Some(crate::diagnostics::STRICT_LINKER_IDENTITY_MISMATCH));
        let _ = std::fs::remove_file(path);
    }

    /// BUG-0178
    ///
    /// A linker that fails and prints nothing still names how the version run
    /// ended.
    #[cfg(unix)]
    #[test]
    fn a_crashing_bundled_linker_names_its_exit_status() {
        use std::os::unix::fs::PermissionsExt;

        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let suffix = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("actus-crash-ld-{}-{suffix}", std::process::id()));
        std::fs::write(&path, "#!/bin/sh\nexit 139\n").expect("write fake linker");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("make fake linker executable");
        let error = check_fake_linker(&path);
        let report = error.report();
        let _ = std::fs::remove_file(path);
        assert!(
            report.contains("is not LLVM LLD 23.1.2: `--version` ended with exit code 139"),
            "{report}"
        );
        assert!(report.contains("printed no version"), "{report}");
    }

    #[cfg(unix)]
    #[test]
    fn a_bundled_linker_failure_prints_without_a_file() {
        let path = std::env::temp_dir().join(format!("actus-missing-ld-{}", std::process::id()));
        let error = validate_bundled_linker_version(&path).expect_err("a missing linker must fail");
        assert!(
            error.report().starts_with("error[E1881]: cannot verify bundled linker `"),
            "{}",
            error.report()
        );
    }
}
