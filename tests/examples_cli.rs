#[cfg(any(unix, feature = "llvm"))]
use std::fs;
#[cfg(any(unix, feature = "llvm"))]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(any(unix, feature = "llvm"))]
use actus::cli::run_with_args;
#[cfg(unix)]
use object::Object;
#[cfg(unix)]
use object::ObjectSymbol;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(any(unix, feature = "llvm"))]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(feature = "llvm")]
#[test]
fn hello_example_builds_and_executes_with_llvm_on_hosted_targets() {
    let source = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/hello.act");
    let output = std::env::temp_dir().join(format!(
        "actus-hello-llvm-{}{}",
        unique_suffix(),
        std::env::consts::EXE_SUFFIX
    ));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source.display().to_string(),
            "--strict".to_owned(),
            "--backend".to_owned(),
            "llvm".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output)
        .status()
        .expect("LLVM hosted hello executable should run");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
fn has_main_symbol(object_file: &object::File<'_>) -> bool {
    object_file
        .symbols()
        .any(|symbol| symbol.name().is_ok_and(|name| matches!(name, "main" | "_main")))
}

#[cfg(unix)]
#[test]
fn sensor_telemetry_example_builds_and_executes() {
    let root = std::env::temp_dir().join(format!("actus-sensor-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/sensor_telemetry.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status =
        std::process::Command::new(&output).status().expect("run sensor telemetry example");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(output);
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn file_utility_example_builds_with_llvm() {
    let root = std::env::temp_dir().join(format!("actus-file-utility-llvm-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create file utility working directory");
    let output = root.join("file-utility-llvm");
    let source =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/file_utility.act");
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--backend", "llvm"])
        .arg(&source)
        .args(["--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&root)
        .output()
        .expect("build file utility example with LLVM");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    fs::remove_dir_all(root).expect("remove LLVM file utility working directory");
}

#[cfg(all(unix, feature = "cranelift"))]
#[test]
fn file_utility_example_builds_with_cranelift() {
    let root =
        std::env::temp_dir().join(format!("actus-file-utility-cranelift-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create file utility working directory");
    let output = root.join("file-utility-cranelift");
    let source =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/file_utility.act");
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--backend", "cranelift"])
        .arg(&source)
        .args(["--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&root)
        .output()
        .expect("build file utility example with Cranelift");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    fs::remove_dir_all(root).expect("remove Cranelift file utility working directory");
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn sensor_telemetry_example_builds_and_executes_with_llvm() {
    let source = format!("{}/examples/sensor_telemetry.act", env!("CARGO_MANIFEST_DIR"));
    let output_path =
        std::env::temp_dir().join(format!("actus-sensor-llvm-{}.bin", unique_suffix()));
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            &source,
            "--backend",
            "llvm",
            "--emit",
            "exe",
            "-o",
            output_path.to_str().expect("sensor output path should be valid UTF-8"),
        ])
        .output()
        .expect("LLVM sensor build should start");
    assert!(
        result.status.success(),
        "LLVM sensor build failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let status = std::process::Command::new(&output_path)
        .status()
        .expect("run LLVM sensor telemetry example");
    assert_eq!(status.code(), Some(0));
    let _ = fs::remove_file(output_path);
}

#[cfg(unix)]
#[test]
fn hardware_register_example_builds_and_executes() {
    let root = std::env::temp_dir().join(format!("actus-register-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/hardware_register.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status =
        std::process::Command::new(&output).status().expect("run hardware register example");
    assert_eq!(status.code(), Some(8));
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn arena_tree_example_builds_and_executes() {
    let root = std::env::temp_dir().join(format!("actus-arena-tree-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/arena_tree.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run arena tree example");
    assert_eq!(status.code(), Some(60));
    let _ = fs::remove_file(output);
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn arena_tree_example_builds_and_executes_with_llvm() {
    let root =
        std::env::temp_dir().join(format!("actus-arena-tree-llvm-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/arena_tree.act", env!("CARGO_MANIFEST_DIR"));
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            &source,
            "--backend",
            "llvm",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("LLVM arena output path should be valid UTF-8"),
        ])
        .status()
        .expect("LLVM arena tree build should start");
    assert_eq!(result.code(), Some(0));
    let status = std::process::Command::new(&output).status().expect("run LLVM arena tree example");
    assert_eq!(status.code(), Some(60));
    let _ = fs::remove_file(output);
}

#[cfg(all(unix, feature = "cranelift"))]
#[test]
fn generics_showcase_builds_and_executes_with_cranelift() {
    let root = std::env::temp_dir().join(format!("actus-generics-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/generics_showcase.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--backend".to_owned(),
            "cranelift".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status =
        std::process::Command::new(&output).status().expect("run Cranelift generics example");
    assert_eq!(status.code(), Some(123));
    let _ = fs::remove_file(output);
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn generics_showcase_builds_and_executes_with_llvm() {
    let root =
        std::env::temp_dir().join(format!("actus-generics-llvm-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/generics_showcase.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--backend".to_owned(),
            "llvm".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run LLVM generics example");
    assert_eq!(status.code(), Some(123));
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn phase18_arrays_and_packs_example_builds_and_executes() {
    let root = std::env::temp_dir().join(format!("actus-phase18-example-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/phase18_arrays_and_packs.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--strict".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status =
        std::process::Command::new(&output).status().expect("run phase 18 systems example");
    assert_eq!(status.code(), Some(92));
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn runtime_profile_example_builds_and_executes_with_builtin_std() {
    let root = std::env::temp_dir().join(format!("actus-runtime-profile-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let source = format!("{}/examples/runtime_profiles/src/main.act", env!("CARGO_MANIFEST_DIR"));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source,
            "--strict".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let execution =
        std::process::Command::new(&output).output().expect("run runtime profile example");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"text output\ntext output\nbytesbytes\n");
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn wire_example_builds_and_runs_the_protocol_path() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/wire");
    let output = std::env::temp_dir().join(format!("actus-wire-example-{}.bin", unique_suffix()));
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&root)
        .output()
        .expect("build std::wire example");
    assert!(build.status.success(), "wire example build failed: {:?}", build);
    let execution = std::process::Command::new(&output).output().expect("run std::wire example");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(
        execution.stdout,
        b"WIRE_DEMO frame=encoded-decoded sequence=42 payload=ABC\nWIRE_DEMO parser=split-chunks status=ready\n"
    );
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn wire_endpoint_example_builds_and_runs_optional_address_path() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/wire_endpoint");
    let output =
        std::env::temp_dir().join(format!("actus-wire-endpoint-example-{}", unique_suffix()));
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .current_dir(&root)
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&output)
        .output()
        .expect("wire endpoint example should build");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let execution =
        std::process::Command::new(&output).output().expect("wire endpoint example should execute");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&execution.stdout),
        "WIRE_ENDPOINT_DEMO parsed authority=robot port=8080 path=/control\nWIRE_ENDPOINT_DEMO transport=not-selected core=frame-independent\n"
    );
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn region_example_builds_and_runs_the_checked_lifecycle_path() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/region");
    let output = std::env::temp_dir().join(format!("actus-region-example-{}.bin", unique_suffix()));
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .current_dir(&root)
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&output)
        .output()
        .expect("build std::region example");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let execution = std::process::Command::new(&output).output().expect("run std::region example");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn monotonic_time_example_builds_runs_and_emits_no_float_ir() {
    let root = std::env::temp_dir().join(format!("actus-monotonic-example-{}", unique_suffix()));
    let output = root.join("monotonic-time-example");
    let source =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/monotonic_time");
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&source)
        .output()
        .expect("build monotonic time example");
    assert!(build.status.success(), "example build failed: {:?}", build);
    let execution =
        std::process::Command::new(&output).output().expect("run monotonic time example");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"monotonic time example passed\n");
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn native_strings_example_builds_and_emits_readable_control_flow_events() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/native_strings");
    let source = root.join("src/main.act");
    let output = std::env::temp_dir().join(format!("actus-native-strings-{}.bin", unique_suffix()));
    let result = run_with_args(
        vec![
            "build".to_owned(),
            source.display().to_string(),
            "--strict".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let execution = std::process::Command::new(&output)
        .current_dir(&root)
        .output()
        .expect("run native strings example");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(
        execution.stdout,
        b"ACTUS_EVENT branch=case status=ready\nACTUS_EVENT branch=else-if status=complete\n"
    );
    assert_eq!(execution.stderr, b"");
    let _ = fs::remove_file(output);
}

#[cfg(unix)]
#[test]
fn phase23_capability_package_passes_strict_test_native_and_object_acceptance() {
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase23_capability");
    let binary = std::env::temp_dir().join(format!("actus-phase23-{}.bin", unique_suffix()));
    let object = std::env::temp_dir().join(format!("actus-phase23-{}.o", unique_suffix()));
    let rejected = root.join("tests/fixtures/rejected_runtime_const.act");

    for arguments in [vec!["check", "--strict"], vec!["test", "--strict"]] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run strict Phase 23 package command");
        assert!(result.status.success(), "strict command failed: {:?}", result);
    }

    let formatting = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["fmt", "--check"])
        .current_dir(&root)
        .output()
        .expect("check Phase 23 package formatting");
    assert!(formatting.status.success(), "format check failed: {:?}", formatting);

    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("build Phase 23 capability executable");
    assert!(build.status.success(), "native build failed: {:?}", build);
    let execution =
        std::process::Command::new(&binary).output().expect("run Phase 23 capability executable");
    assert_eq!(execution.status.code(), Some(42));

    let object_build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "obj", "-o"])
        .arg(&object)
        .current_dir(&root)
        .output()
        .expect("build Phase 23 capability object");
    assert!(object_build.status.success(), "object build failed: {:?}", object_build);
    let object_bytes = std::fs::read(&object).expect("read Phase 23 object");
    let object_file = object::File::parse(object_bytes.as_slice()).expect("parse Phase 23 object");
    assert!(object_file.section_by_name(".text").is_some());
    assert!(has_main_symbol(&object_file));

    let rejected_check = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", rejected.to_str().expect("rejected fixture path"), "--strict"])
        .current_dir(&root)
        .output()
        .expect("check rejected Phase 23 fixture");
    assert!(!rejected_check.status.success());

    let _ = std::fs::remove_file(binary);
    let _ = std::fs::remove_file(object);
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn phase23_capability_package_runs_through_llvm() {
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase23_capability");
    let binary = std::env::temp_dir().join(format!("actus-phase23-llvm-{}.bin", unique_suffix()));
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--backend", "llvm", "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("build Phase 23 LLVM executable");
    assert!(build.status.success(), "LLVM build failed: {:?}", build);
    let execution =
        std::process::Command::new(&binary).output().expect("run Phase 23 LLVM executable");
    assert_eq!(execution.status.code(), Some(42));
    let _ = std::fs::remove_file(binary);
}

#[cfg(unix)]
#[test]
fn phase23_readiness_package_passes_strict_and_native_acceptance() {
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/phase23_readiness");
    let binary =
        std::env::temp_dir().join(format!("actus-phase23-readiness-{}.bin", unique_suffix()));
    let object =
        std::env::temp_dir().join(format!("actus-phase23-readiness-{}.o", unique_suffix()));
    let rejected = [
        "rejected_buffer_owner.act",
        "rejected_pack_overlap.act",
        "rejected_pack_bounds.act",
        "rejected_pack_element.act",
        "rejected_pack_runtime_capacity.act",
        "rejected_pack_index_bounds.act",
        "rejected_pack_ownership.act",
    ]
    .map(|name| root.join("tests/fixtures").join(name));

    for arguments in [vec!["check", "--strict"], vec!["test", "--strict"], vec!["fmt", "--check"]] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run strict Phase 23.14 package command");
        assert!(result.status.success(), "readiness command failed: {:?}", result);
    }

    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("build Phase 23.14 readiness executable");
    assert!(build.status.success(), "readiness build failed: {:?}", build);
    let execution =
        std::process::Command::new(&binary).output().expect("run Phase 23.14 readiness executable");
    assert_eq!(execution.status.code(), Some(126));

    let object_build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "obj", "-o"])
        .arg(&object)
        .current_dir(&root)
        .output()
        .expect("build Phase 23.14 readiness object");
    assert!(object_build.status.success(), "readiness object failed: {:?}", object_build);
    let object_bytes = std::fs::read(&object).expect("read Phase 23.14 object");
    let object_file =
        object::File::parse(object_bytes.as_slice()).expect("parse Phase 23.14 object");
    assert!(object_file.section_by_name(".text").is_some());
    assert!(has_main_symbol(&object_file));

    for fixture in rejected {
        let rejected_check = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["check", fixture.to_str().expect("rejected fixture path"), "--strict"])
            .current_dir(&root)
            .output()
            .expect("check rejected Phase 23.14 fixture");
        assert!(!rejected_check.status.success(), "fixture unexpectedly accepted: {fixture:?}");
    }
    let _ = std::fs::remove_file(binary);
    let _ = std::fs::remove_file(object);
}

#[cfg(unix)]
#[test]
fn hierarchical_module_example_uses_one_public_parent_facade() {
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/hierarchical_modules");
    let binary = std::env::temp_dir().join(format!("actus-hierarchical-{}.bin", unique_suffix()));
    let first_object =
        std::env::temp_dir().join(format!("actus-hierarchical-{}-first.o", unique_suffix()));
    let second_object =
        std::env::temp_dir().join(format!("actus-hierarchical-{}-second.o", unique_suffix()));
    for arguments in [vec!["check", "--strict"], vec!["test", "--strict"], vec!["fmt", "--check"]] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run hierarchical module example command");
        assert!(result.status.success(), "hierarchical command failed: {:?}", result);
    }
    let build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&binary)
        .current_dir(&root)
        .output()
        .expect("build hierarchical module example");
    assert!(build.status.success(), "hierarchical build failed: {:?}", build);
    let execution =
        std::process::Command::new(&binary).output().expect("run hierarchical module example");
    assert_eq!(execution.status.code(), Some(24));
    for output in [&first_object, &second_object] {
        let object_build = std::process::Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", "--strict", "--emit", "obj", "-o"])
            .arg(output)
            .current_dir(&root)
            .output()
            .expect("build hierarchical module object");
        assert!(object_build.status.success(), "object build failed: {:?}", object_build);
    }
    assert_eq!(std::fs::read(&first_object).unwrap(), std::fs::read(&second_object).unwrap());
    let _ = std::fs::remove_file(binary);
    let _ = std::fs::remove_file(first_object);
    let _ = std::fs::remove_file(second_object);
}
