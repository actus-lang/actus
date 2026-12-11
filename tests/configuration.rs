use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use actus::codegen::LinkerPlan;
use actus::configuration::{
    BackendKind, BuildProfile, CompilerConfiguration, LibraryKind, OptimizationLevel,
    RuntimeProfile,
};
use actus::diagnostics::{
    STRICT_MANUAL_FREESTANDING_LINKER, STRICT_PACKAGE_IDENTITY_INVALID,
    STRICT_RUNTIME_TARGET_INCOMPATIBLE, STRICT_RUNTIME_UNSUPPORTED,
};
use actus::target::TargetSpec;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// REQ-CLI-0012
#[test]
fn linker_plan_is_deterministic_across_supported_host_profiles() {
    let _lock = configuration_test_lock();
    for (label, target, expected_output) in [
        ("linux", "x86_64-unknown-linux-gnu", "/tmp/actus-plan-linux"),
        ("macos", "x86_64-apple-darwin", "/tmp/actus-plan-macos"),
        ("windows", "x86_64-pc-windows-msvc", "/tmp/actus-plan-windows"),
    ] {
        let manifest = std::env::temp_dir()
            .join(format!("actus-linker-plan-{label}-{}.toml", unique_suffix()));
        fs::write(
            &manifest,
            format!(
                "[package]\nname = \"plan_{label}\"\nversion = \"1.0.0\"\n\n[build]\ntarget = \"{target}\"\n"
            ),
        )
        .expect("write linker-plan manifest");
        let configuration =
            CompilerConfiguration::from_manifest(&manifest).expect("target profile should load");
        let object = Path::new("/tmp/actus-root.o");
        let output_path = format!("/tmp/actus-plan-{label}");
        let output = Path::new(&output_path);
        let plan = LinkerPlan::from_configuration(&[object], output, &configuration)
            .expect("linker plan should build");
        let arguments = plan
            .arguments()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let bundled_coff_link = cfg!(windows)
            && label == "windows"
            && Path::new(plan.linker()).file_name() == Some(OsStr::new("ld.lld.exe"));
        if bundled_coff_link {
            // ADR-0138: a hosted MSVC link on a Windows host with a bundled
            // toolchain runs the bundled LLD in the COFF flavor.
            assert_eq!(arguments[..3], ["-flavor", "link", "/tmp/actus-root.o"]);
        } else {
            assert_eq!(plan.linker(), configuration.linker());
            assert_eq!(arguments.first().map(String::as_str), Some("/tmp/actus-root.o"));
        }
        let output_argument =
            if TargetSpec::parse(target).expect("host target should parse").linker_flavor()
                == actus::target::LinkerFlavor::Msvc
            {
                format!("/OUT:{expected_output}")
            } else {
                expected_output.to_owned()
            };
        assert!(
            arguments.iter().any(|argument| argument == &output_argument),
            "unexpected linker arguments for {label}: {arguments:?}"
        );
        let _ = fs::remove_file(manifest);
    }
}

#[test]
fn arm_manifest_resolves_a_linker_script_into_the_gnu_link_plan() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-arm-linker-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create ARM linker project directory");
    let manifest = root.join("Actus.toml");
    fs::write(
        &manifest,
        "[package]\nname = \"arm_linker\"\nversion = \"1.0.0\"\nentry = \"boot\"\n\n[build]\ntarget = \"thumbv7em-none-eabihf\"\nlinker_script = \"memory.x\"\n",
    )
    .expect("write ARM linker manifest");

    let configuration =
        CompilerConfiguration::from_manifest(&manifest).expect("ARM manifest should load");
    assert!(!configuration.linker_is_explicit());
    let expected_linker_name = if cfg!(feature = "llvm") {
        if cfg!(windows) { "ld.lld.exe" } else { "ld.lld" }
    } else {
        TargetSpec::parse("thumbv7em-none-eabihf")
            .expect("ARM target should parse")
            .default_linker()
    };
    assert_eq!(
        Path::new(configuration.linker()).file_name(),
        Some(OsStr::new(expected_linker_name))
    );
    assert_eq!(configuration.linker_script(), Some(root.join("memory.x").as_path()));
    let plan = LinkerPlan::from_configuration(
        &[Path::new("/tmp/actus-arm-root.o")],
        Path::new("/tmp/actus-arm-image"),
        &configuration,
    )
    .expect("ARM GNU linker plan should accept a linker script");
    let arguments = plan
        .arguments()
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    if cfg!(feature = "llvm") {
        assert!(
            arguments.iter().any(|argument| argument.ends_with("libclang_rt.builtins.a")),
            "bundled compiler-rt builtins missing from ARM link plan: {arguments:?}"
        );
    }
    assert!(arguments.windows(2).any(|window| {
        window[0] == "-T" && window[1] == root.join("memory.x").display().to_string()
    }));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn strict_rejects_an_explicit_freestanding_linker() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-strict-linker-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"strict_linker\"\nversion = \"0.1.0\"\n\n[build]\ntarget = \"thumbv7em-none-eabi\"\nlinker = \"custom-ld\"\n",
    )
    .expect("write strict linker manifest");

    let error = CompilerConfiguration::from_manifest_strict(&path)
        .expect_err("strict mode must reject an explicit freestanding linker");
    assert_eq!(error.diagnostic().code(), STRICT_MANUAL_FREESTANDING_LINKER);
    assert!(error.diagnostic().message().contains("custom-ld"));
    let _ = fs::remove_file(path);
}

#[test]
fn environment_linker_precedes_manifest_and_strict_rejects_it() {
    let _lock = configuration_test_lock();
    let _environment = LinkerEnvironmentGuard;
    let path = std::env::temp_dir().join(format!("actus-env-linker-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"env_linker\"\nversion = \"0.1.0\"\n\n[build]\ntarget = \"thumbv7em-none-eabi\"\nlinker = \"manifest-ld\"\n",
    )
    .expect("write environment linker manifest");
    unsafe { std::env::set_var("ACTUS_LINKER", "environment-ld") };
    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    assert_eq!(configuration.linker().to_string_lossy(), "environment-ld");
    assert!(configuration.linker_is_explicit());
    let plan = LinkerPlan::from_configuration(
        &[Path::new("/tmp/actus-env-root.o")],
        Path::new("/tmp/actus-env-image"),
        &configuration,
    )
    .expect("explicit linker plan should still receive bundled builtins");
    if cfg!(feature = "llvm") {
        assert!(
            plan.arguments()
                .iter()
                .any(|argument| { argument.to_string_lossy().ends_with("libclang_rt.builtins.a") })
        );
    }
    let error = CompilerConfiguration::from_manifest_strict(&path)
        .expect_err("strict mode must reject an explicit environment linker");
    assert_eq!(error.diagnostic().code(), STRICT_MANUAL_FREESTANDING_LINKER);
    let _ = fs::remove_file(path);
}

fn configuration_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    match LOCK.get_or_init(|| Mutex::new(())).lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[test]
fn normalizes_hyphenated_package_identity_name() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-identity-hyphen-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create identity fixture");
    let path = root.join("Actus.toml");
    fs::write(&path, "[package]\nname = \"repro-r1\"\nversion = \"1.0.0\"\n")
        .expect("write identity manifest");

    let identity = actus::configuration::package_identity(&path).expect("identity should load");
    assert_eq!(identity.name, "repro_r1");
    fs::remove_dir_all(root).expect("remove identity fixture");
}

#[test]
fn rejects_invalid_package_identity_name() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-identity-invalid-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create identity fixture");
    let path = root.join("Actus.toml");
    fs::write(&path, "[package]\nname = \"1app\"\nversion = \"1.0.0\"\n")
        .expect("write identity manifest");

    let error = CompilerConfiguration::from_manifest_strict(&path)
        .expect_err("invalid identity should be rejected");
    assert_eq!(error.diagnostic().code(), STRICT_PACKAGE_IDENTITY_INVALID);
    fs::remove_dir_all(root).expect("remove identity fixture");
}

#[test]
fn rejects_reserved_package_identity_names() {
    let _lock = configuration_test_lock();
    for name in ["std", "builtin"] {
        let root = std::env::temp_dir().join(format!("actus-identity-{name}-{}", unique_suffix()));
        fs::create_dir_all(&root).expect("create identity fixture");
        let path = root.join("Actus.toml");
        fs::write(&path, format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\n"))
            .expect("write identity manifest");

        let error = CompilerConfiguration::from_manifest_strict(&path)
            .expect_err("reserved identity should be rejected");
        assert_eq!(error.diagnostic().code(), STRICT_PACKAGE_IDENTITY_INVALID);
        fs::remove_dir_all(root).expect("remove identity fixture");
    }
}

#[test]
fn rejects_colliding_normalized_dependency_identity_names() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-identity-collision-{}", unique_suffix()));
    let first = root.join("one-a");
    let second = root.join("one_a");
    fs::create_dir_all(first.join("src")).expect("create first dependency");
    fs::create_dir_all(second.join("src")).expect("create second dependency");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"root\"\nversion = \"1.0.0\"\n\n[dependencies]\nfirst = { path = \"one-a\" }\nsecond = { path = \"one_a\" }\n",
    )
    .expect("write root manifest");
    for (path, name) in [(first.join("Actus.toml"), "one-a"), (second.join("Actus.toml"), "one_a")]
    {
        fs::write(
            path,
            format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\nkind = \"library\"\n"),
        )
        .expect("write dependency manifest");
        fs::write(root.join(name).join("src/lib.act"), "").expect("write dependency root file");
    }

    let error = CompilerConfiguration::from_manifest_strict(&root.join("Actus.toml"))
        .expect_err("colliding identities should be rejected");
    assert_eq!(error.diagnostic().code(), STRICT_PACKAGE_IDENTITY_INVALID);
    fs::remove_dir_all(root).expect("remove identity fixture");
}

#[test]
fn accepts_compiler_owned_standard_library_identity() {
    let _lock = configuration_test_lock();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std/Actus.toml");
    let identity = actus::configuration::package_identity(&path)
        .expect("compiler-owned standard library identity should load");
    assert_eq!(identity.name, "std");
}

/// REQ-PKG-0072
#[test]
fn rejects_aliases_for_the_compiler_owned_standard_library() {
    let _lock = configuration_test_lock();
    let root =
        std::env::temp_dir().join(format!("actus-identity-standard-aliases-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create alias fixture");
    // A TOML string, so a Windows path keeps its backslashes.
    let standard_library = toml::Value::String(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std").display().to_string(),
    );
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"application\"\nversion = \"1.0.0\"\n\n[dependencies.io]\npath = {standard_library}\n\n[dependencies.fs]\npath = {standard_library}\n"
        ),
    )
    .expect("write alias manifest");
    let error = CompilerConfiguration::from_manifest_strict(&root.join("Actus.toml"))
        .expect_err("an alias for the compiler-owned standard library should be rejected");
    assert_eq!(error.diagnostic().code(), "E1800");
    let message = error.to_string();
    assert!(message.contains("is the standard library of the compiler"), "{message}");
    assert!(message.contains("`runtime = \"std\"` supplies `std::<module>`"), "{message}");
    fs::remove_dir_all(root).expect("remove alias fixture");
}

#[test]
fn rejects_dependency_named_std() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-identity-dependency-{}", unique_suffix()));
    let dependency = root.join("dependency");
    fs::create_dir_all(dependency.join("src")).expect("create dependency fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"application\"\nversion = \"1.0.0\"\n\n[dependencies.std]\npath = \"dependency\"\n",
    )
    .expect("write root manifest");
    fs::write(dependency.join("Actus.toml"), "[package]\nname = \"std\"\nversion = \"1.0.0\"\n")
        .expect("write dependency manifest");

    let error = CompilerConfiguration::from_manifest_strict(&root.join("Actus.toml"))
        .expect_err("dependency std should be rejected");
    assert_eq!(error.diagnostic().code(), STRICT_PACKAGE_IDENTITY_INVALID);
    fs::remove_dir_all(root).expect("remove dependency fixture");
}

#[test]
fn accepts_compiler_owned_standard_library_copy_as_runtime() {
    let _lock = configuration_test_lock();
    let root =
        std::env::temp_dir().join(format!("actus-identity-runtime-copy-{}", unique_suffix()));
    let sysroot = root.join("sysroot");
    copy_directory(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("library/std"),
        &sysroot.join("std"),
    );
    let project = root.join("project");
    fs::create_dir_all(project.join("src")).expect("create runtime project");
    fs::write(
        project.join("Actus.toml"),
        "[package]\nname = \"runtime_copy\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"std\"\n",
    )
    .expect("write runtime project manifest");
    let _environment = SysrootEnvironmentGuard;
    unsafe { std::env::set_var("ACTUS_SYSROOT", &sysroot) };
    let configuration = CompilerConfiguration::from_manifest_read_only(&project.join("Actus.toml"))
        .expect("runtime standard-library copy should load");
    assert_eq!(configuration.runtime_source_root(), Some(sysroot.join("std/src").as_path()));
    fs::remove_dir_all(root).expect("remove runtime fixture");
}

fn copy_directory(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("create copied directory");
    for entry in fs::read_dir(source).expect("read copied directory") {
        let entry = entry.expect("read copied entry");
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        if source_path.is_dir() {
            copy_directory(&source_path, &destination_path);
        } else {
            fs::copy(source_path, destination_path).expect("copy standard-library file");
        }
    }
}

struct LinkerEnvironmentGuard;

impl Drop for LinkerEnvironmentGuard {
    fn drop(&mut self) {
        unsafe { std::env::remove_var("ACTUS_LINKER") };
    }
}

/// Removes `ACTUS_SYSROOT` even when the test fails, so a failure cannot
/// redirect the compiler-owned standard library of later tests.
struct SysrootEnvironmentGuard;

impl Drop for SysrootEnvironmentGuard {
    fn drop(&mut self) {
        unsafe { std::env::remove_var("ACTUS_SYSROOT") };
    }
}

#[test]
fn loads_build_settings_from_an_actus_manifest() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.2.3\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nlinker = \"clang\"\nnative_module = \"sample_native\"\nposition_independent = false\n\n[[build.libraries]]\nname = \"m\"\nkind = \"shared\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    assert_eq!(configuration.linker().to_string_lossy(), "clang");
    assert_eq!(configuration.entry_symbol(), Some("main"));
    assert_eq!(configuration.runtime_profile(), RuntimeProfile::Core);
    assert_eq!(configuration.native_backend().module_name(), "sample_native");
    assert!(!configuration.native_backend().position_independent());
    assert_eq!(
        configuration.native_backend().relocation_model(),
        actus::configuration::RelocationModel::Static
    );
    assert_eq!(configuration.libraries()[0].name(), "m");
    assert_eq!(configuration.libraries()[0].kind(), LibraryKind::Shared);
    assert!(configuration.library_paths().is_empty());
    let expected_linker = TargetSpec::host().expect("host target should parse").linker_flavor();
    assert_eq!(configuration.linker_flavor(), expected_linker);
    let _ = fs::remove_file(path);
}

#[cfg(feature = "llvm")]
#[test]
fn loads_the_explicit_llvm_backend_from_an_actus_manifest() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-backend-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"backend\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"llvm\"\n",
    )
    .expect("write backend manifest");

    let configuration =
        CompilerConfiguration::from_manifest(&path).expect("LLVM backend manifest should load");
    assert_eq!(configuration.native_backend().backend(), BackendKind::Llvm);
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_unknown_backend_names() {
    let _lock = configuration_test_lock();
    let path =
        std::env::temp_dir().join(format!("actus-config-unknown-backend-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"backend\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"unknown\"\n",
    )
    .expect("write backend manifest");

    let error = CompilerConfiguration::from_manifest(&path)
        .expect_err("unknown backend names must be rejected");
    assert!(error.to_string().contains("unknown variant"));
    let _ = fs::remove_file(path);
}

#[cfg(not(feature = "llvm"))]
#[test]
fn rejects_llvm_backend_when_the_feature_is_disabled() {
    let _lock = configuration_test_lock();
    let path =
        std::env::temp_dir().join(format!("actus-config-llvm-disabled-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"backend\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"llvm\"\n",
    )
    .expect("write backend manifest");

    let error = CompilerConfiguration::from_manifest(&path)
        .expect_err("LLVM must be rejected when its feature is disabled");
    assert!(error.to_string().contains("backend `llvm` is not available"));
    let _ = fs::remove_file(path);
}

#[cfg(feature = "llvm")]
#[test]
fn defaults_to_llvm_as_the_native_backend() {
    let _lock = configuration_test_lock();
    let configuration = CompilerConfiguration::from_environment();
    assert_eq!(configuration.native_backend().backend(), BackendKind::Llvm);
}

#[cfg(all(not(feature = "llvm"), feature = "cranelift"))]
#[test]
fn defaults_to_cranelift_when_llvm_is_not_compiled() {
    let _lock = configuration_test_lock();
    let configuration = CompilerConfiguration::from_environment();
    assert_eq!(configuration.native_backend().backend(), BackendKind::Cranelift);
}

#[test]
fn loads_package_zero_float_native_policy() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-no-float-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"systems\"\nversion = \"1.0.0\"\n\n[build]\nverify_no_float_ir = true\n",
    )
    .expect("write manifest");

    let configuration =
        CompilerConfiguration::from_manifest(&path).expect("zero-float package policy should load");
    assert!(configuration.native_backend().verifies_no_float_ir());
    let _ = fs::remove_file(path);
}

#[test]
fn loads_and_hashes_an_explicit_manifest_time_provider() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-time-provider-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build.time_provider]\nname = \"fake-counter\"\nread_symbol = \"fake_read\"\nclock_unit = \"ticks\"\ncounter_width = 32\nwrap_behavior = \"extendmodulo\"\nfrequency_hz = 1000000\nread_atomicity = \"singleword\"\ninterrupt_safety = \"safe\"\ninitialization = \"readyatentry\"\ncalibration = \"fixed\"\nsleep = \"continues\"\nreset = \"resets\"\ndiscontinuity = \"reject\"\n",
    )
    .expect("write provider manifest");

    let configuration = CompilerConfiguration::from_manifest(&path)
        .expect("explicit provider manifest should load");
    let provider = configuration.time_provider().expect("provider should be configured");
    assert_eq!(provider.name(), "fake-counter");
    assert_eq!(provider.counter_width(), 32);
    assert_ne!(configuration.target_spec_hash(), TargetSpec::host().unwrap().spec_hash());
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_ambiguous_time_provider_contracts() {
    let _lock = configuration_test_lock();
    let path =
        std::env::temp_dir().join(format!("actus-time-provider-invalid-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build.time_provider]\nname = \"fake-counter\"\nread_symbol = \"fake_read\"\nclock_unit = \"ticks\"\ncounter_width = 32\nwrap_behavior = \"extendmodulo\"\nfrequency_hz = 0\nread_atomicity = \"singleword\"\ninterrupt_safety = \"safe\"\ninitialization = \"readyatentry\"\ncalibration = \"fixed\"\nsleep = \"continues\"\nreset = \"resets\"\ndiscontinuity = \"reject\"\n",
    )
    .expect("write invalid provider manifest");

    let error = CompilerConfiguration::from_manifest(&path)
        .expect_err("zero provider frequency must be rejected");
    assert!(error.to_string().contains("frequency_hz must be positive"));
    let _ = fs::remove_file(path);
}

#[test]
fn loads_explicit_standard_runtime_profile() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-runtime-std-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"std\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest_read_only(&path)
        .expect("standard runtime manifest should load");
    assert_eq!(configuration.runtime_profile(), RuntimeProfile::Std);
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn allows_standard_runtime_profile_for_freestanding_target() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-runtime-mismatch-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"bare\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"std\"\ntarget = \"x86_64-unknown-none\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest_read_only(&path)
        .expect("target-aware std must load for freestanding targets");
    assert_eq!(configuration.runtime_profile(), RuntimeProfile::Std);
    assert_eq!(configuration.runtime_module_roots().len(), 4);
    assert!(configuration.runtime_module_roots().contains_key("boxed"));
    assert!(configuration.runtime_module_roots().contains_key("region"));
    assert!(configuration.runtime_module_roots().contains_key("volatile"));
    assert!(configuration.runtime_module_roots().contains_key("wire"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn allows_standard_runtime_profile_for_embedded_target_fixture() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-runtime-embedded-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"embedded\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"std\"\ntarget = \"thumbv7em-none-eabihf\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest_read_only(&path)
        .expect("embedded std manifest should load");
    assert_eq!(configuration.runtime_profile(), RuntimeProfile::Std);
    assert!(!configuration.host_runtime_enabled());
    assert_eq!(configuration.runtime_module_roots().len(), 4);
    assert!(configuration.runtime_module_roots().contains_key("boxed"));
    assert!(configuration.runtime_module_roots().contains_key("region"));
    assert!(configuration.runtime_module_roots().contains_key("volatile"));
    assert!(configuration.runtime_module_roots().contains_key("wire"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn rejects_freestanding_runtime_profile_for_hosted_target() {
    let _lock = configuration_test_lock();
    let root =
        std::env::temp_dir().join(format!("actus-runtime-hosted-mismatch-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"hosted\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"freestanding\"\n",
    )
    .expect("write manifest");

    let error = CompilerConfiguration::from_manifest_strict(&path)
        .expect_err("freestanding runtime must be rejected for hosted targets");
    assert_eq!(error.diagnostic().code(), STRICT_RUNTIME_TARGET_INCOMPATIBLE);
    assert!(error.to_string().contains("incompatible with hosted target"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn rejects_unknown_runtime_profile_with_a_stable_diagnostic() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-runtime-unknown-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"unknown\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"portable\"\n",
    )
    .expect("write manifest");

    let error = CompilerConfiguration::from_manifest_strict(&path)
        .expect_err("unknown runtime profile must be rejected");
    assert_eq!(error.diagnostic().code(), STRICT_RUNTIME_UNSUPPORTED);
    assert!(error.to_string().contains("unsupported runtime profile"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn rejects_dependency_alias_that_shadows_builtin_standard_library() {
    let _lock = configuration_test_lock();
    let root =
        std::env::temp_dir().join(format!("actus-runtime-alias-conflict-{}", unique_suffix()));
    let dependency = root.join("local_std");
    fs::create_dir_all(dependency.join("src")).expect("create dependency source root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build]\nruntime = \"std\"\n\n[dependencies.std]\npath = \"local_std\"\n",
    )
    .expect("write root manifest");
    fs::write(
        dependency.join("Actus.toml"),
        "[package]\nname = \"local_std\"\nversion = \"1.0.0\"\nkind = \"library\"\n",
    )
    .expect("write dependency manifest");
    fs::write(dependency.join("src/lib.act"), "").expect("write dependency root file");

    let error = CompilerConfiguration::from_manifest_read_only(&root.join("Actus.toml"))
        .expect_err("builtin std alias must not be shadowed");
    assert!(error.to_string().contains("conflicts with the builtin standard library"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn source_limits_are_enabled_when_package_policy_is_absent() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-config-source-limits-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(&path, "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n")
        .expect("write manifest");

    let configuration =
        CompilerConfiguration::from_manifest_read_only(&path).expect("manifest should load");
    assert_eq!(configuration.source_limit_mode(), actus::configuration::SourceLimitMode::Enabled);
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn accepts_package_wide_limitless_source_policy() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-config-limitless-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\nsource_limits = \"limitless\"\n",
    )
    .expect("write manifest");

    let configuration =
        CompilerConfiguration::from_manifest_read_only(&path).expect("manifest should load");
    assert_eq!(configuration.source_limit_mode(), actus::configuration::SourceLimitMode::Limitless);
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn rejects_unknown_source_limit_policy() {
    let _lock = configuration_test_lock();
    let root =
        std::env::temp_dir().join(format!("actus-config-invalid-limits-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\nsource_limits = \"off\"\n",
    )
    .expect("write manifest");

    let error = CompilerConfiguration::from_manifest_read_only(&path)
        .expect_err("unknown source-limit policy must fail");
    assert!(error.to_string().contains("source_limits"));
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn loads_target_profile_and_hash_for_capsula_artifacts() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-target-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create project directory");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build]\ntarget = \"x86_64-unknown-linux-gnu\"\nprofile = \"release\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    let target = TargetSpec::parse("x86_64-unknown-linux-gnu").expect("target should parse");
    assert_eq!(configuration.target().triple(), target.triple());
    assert_eq!(configuration.target_spec_hash(), target.spec_hash());
    assert_eq!(configuration.profile(), BuildProfile::Release);
    assert_eq!(configuration.entry_contract(), actus::configuration::EntryContract::Hosted);
    assert_eq!(
        configuration.capsula_target_directory(),
        root.join("capsula/release/x86_64-unknown-linux-gnu")
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn excludes_host_runtime_for_freestanding_targets() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-freestanding-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create project directory");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"bare\"\nversion = \"0.1.0\"\n\n[build]\ntarget = \"x86_64-unknown-none\"\n",
    )
    .expect("write manifest");

    let configuration =
        CompilerConfiguration::from_manifest(&path).expect("freestanding manifest should load");
    assert_eq!(configuration.entry_contract(), actus::configuration::EntryContract::Freestanding);
    assert!(!configuration.host_runtime_enabled());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn loads_profile_tables_and_maps_release_to_speed_optimization() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-profiles-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[profile.debug]\nopt_level = \"none\"\n\n[profile.release]\nopt_level = \"speed\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    assert_eq!(configuration.profile(), BuildProfile::Debug);
    assert_eq!(configuration.native_backend().optimization_level(), OptimizationLevel::None);
    let release = configuration.with_profile(BuildProfile::Release);
    assert_eq!(release.profile(), BuildProfile::Release);
    assert_eq!(release.native_backend().optimization_level(), OptimizationLevel::Speed);
    let _ = fs::remove_file(path);
}

/// The `size` profile optimizes for size by default and a `[profile.size]`
/// table may override its level (ADR-0114).
#[test]
fn loads_the_size_profile_and_its_optimization_level() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-size-profile-{}.toml", unique_suffix()));
    fs::write(&path, "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n")
        .expect("write manifest");
    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    let size = configuration.with_profile(BuildProfile::Size);
    assert_eq!(size.profile().directory_name(), "size");
    assert_eq!(size.native_backend().optimization_level(), OptimizationLevel::Size);

    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[profile.size]\nopt_level = \"speed\"\n",
    )
    .expect("write overriding manifest");
    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    let size = configuration.with_profile(BuildProfile::Size);
    assert_eq!(size.native_backend().optimization_level(), OptimizationLevel::Speed);
    assert_eq!(BuildProfile::from_name("size"), Ok(BuildProfile::Size));
    assert!(BuildProfile::from_name("fast").is_err());
    let _ = fs::remove_file(path);
}

#[test]
fn derives_target_linker_unless_actus_overrides_it() {
    let _lock = configuration_test_lock();
    let root = std::env::temp_dir().join(format!("actus-linker-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create project directory");
    let path = root.join("Actus.toml");
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n\n[build]\ntarget = \"x86_64-pc-windows-msvc\"\nlinker = \"custom-linker\"\n",
    )
    .expect("write manifest");

    let configuration = CompilerConfiguration::from_manifest(&path).expect("manifest should load");
    assert_eq!(configuration.linker().to_string_lossy(), "custom-linker");
    assert_eq!(configuration.entry_contract(), actus::configuration::EntryContract::Hosted);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn rejects_unknown_manifest_fields() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-invalid-{}.toml", unique_suffix()));
    fs::write(&path, "[package]\nname = \"sample\"\nversion = \"1.2.3\"\nunknown = true\n")
        .expect("write manifest");

    let error = CompilerConfiguration::from_manifest(&path).expect_err("unknown field must fail");
    assert!(error.to_string().contains("unknown field"));
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_empty_native_module_names() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-empty-{}.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.2.3\"\n\n[build]\nnative_module = \"  \"\n",
    )
    .expect("write manifest");

    let error = CompilerConfiguration::from_manifest(&path).expect_err("empty module must fail");
    assert!(error.to_string().contains("native_module must not be empty"));
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_unsafe_library_names() {
    let _lock = configuration_test_lock();
    let path =
        std::env::temp_dir().join(format!("actus-config-library-{}-invalid.toml", unique_suffix()));
    fs::write(
        &path,
        "[package]\nname = \"sample\"\nversion = \"1.2.3\"\n\n[[build.libraries]]\nname = \"-lmalicious\"\nkind = \"static\"\n",
    )
    .expect("write manifest");

    let error = CompilerConfiguration::from_manifest(&path).expect_err("unsafe name must fail");
    assert!(error.to_string().contains("must not start with `-`"));
    let _ = fs::remove_file(path);
}

#[test]
fn rejects_unknown_language_editions() {
    let _lock = configuration_test_lock();
    let path = std::env::temp_dir().join(format!("actus-config-edition-{}.toml", unique_suffix()));
    fs::write(&path, "[package]\nname = \"sample\"\nversion = \"1.2.3\"\nedition = \"future\"\n")
        .expect("write manifest");

    let error = CompilerConfiguration::from_manifest(&path).expect_err("unknown edition must fail");
    assert!(error.to_string().contains("unsupported Actus edition"));
    let _ = fs::remove_file(path);
}
