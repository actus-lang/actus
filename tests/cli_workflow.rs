use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::Duration;

use actus::cli::run_with_args;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[test]
fn new_creates_an_actus_project_without_git_when_requested() {
    let root = std::env::temp_dir().join(format!("actus-new-{}", unique_suffix()));
    let result = run_with_args(
        vec!["new".to_owned(), root.display().to_string(), "--no-git".to_owned()].into_iter(),
    );

    assert_eq!(result, 0);
    assert!(root.join("Actus.toml").is_file());
    assert!(root.join("src/main.act").is_file());
    assert_eq!(
        fs::read_to_string(root.join(".gitignore")).unwrap(),
        "/capsula/\nActus.lock\n*.o\n*.bin\n*.actus\n"
    );
    assert!(!root.join(".git").exists());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn new_creates_a_formatted_hello_world_with_the_standard_library() {
    let root = std::env::temp_dir().join(format!("actus-new-hello-{}", unique_suffix()));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", root.to_str().unwrap(), "--no-git"])
        .output()
        .expect("run new command");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));

    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("read manifest");
    assert!(
        manifest.contains("\n[build]\ntarget = \"host\"\nprofile = \"debug\"\nruntime = \"std\"\n")
    );
    assert_eq!(
        fs::read_to_string(root.join("src/main.act")).unwrap(),
        "\"\"\"Entry point of the new program: print a greeting to standard output.\"\"\"\nverb main() {\n    println(string: \"Hello, world!\");\n}\n"
    );
    let actus = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&root)
            .output()
            .expect("run actus in the new project")
    };
    assert!(actus(&["fmt", "--check", "src/main.act"]).status.success());
    let build = actus(&["build", "--emit", "exe", "-o", "hello.bin"]);
    assert!(build.status.success(), "stderr: {}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(root.join("hello.bin")).output().expect("run hello world");
    assert_eq!(run.stdout, b"Hello, world!\n");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_core_project_importing_the_standard_library_names_the_runtime_setting() {
    let root = std::env::temp_dir().join(format!("actus-new-core-{}", unique_suffix()));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", root.to_str().unwrap(), "--runtime", "core", "--no-git"])
        .output()
        .expect("run new command");
    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("read manifest");
    assert!(!manifest.contains("runtime"), "{manifest}");

    fs::write(root.join("src/main.act"), "import std::io;\n\n\"\"\"Entry point with an empty body and no result type; it does nothing.\"\"\"\nverb main() {}\n")
        .expect("write std import");
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&root)
        .output()
        .expect("check core project");
    assert!(!check.status.success());
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(
        stderr.contains(
            "error[E1100] at 1:1: module `std::io` is part of the standard library, which this \
             build does not use; set `runtime = \"std\"` under `[build]` in Actus.toml"
        ),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn new_initializes_main_and_prints_next_steps() {
    let root = std::env::temp_dir().join(format!("actus-new-main-{}", unique_suffix()));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", root.to_str().unwrap()])
        .output()
        .expect("run new command");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("created `"));
    assert!(stdout.contains("Next steps:"));
    assert!(stdout.contains("actus check"));
    assert!(stdout.contains("actus build --release --emit exe"));
    assert_main_branch_or_parent_repository(&root);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn new_can_select_the_builtin_standard_runtime_profile() {
    let root = std::env::temp_dir().join(format!("actus-new-std-{}", unique_suffix()));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", root.to_str().unwrap(), "--runtime", "std", "--no-git"])
        .output()
        .expect("run new command");

    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    let manifest = fs::read_to_string(root.join("Actus.toml")).expect("read manifest");
    assert!(manifest.contains("runtime = \"std\""));
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&root)
        .output()
        .expect("check generated std project");
    assert!(check.status.success(), "stderr: {}", String::from_utf8_lossy(&check.stderr));
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "obj"])
        .current_dir(&root)
        .output()
        .expect("build generated std project");
    assert!(build.status.success(), "stderr: {}", String::from_utf8_lossy(&build.stderr));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn package_zero_float_policy_accepts_integer_builds() {
    let root = std::env::temp_dir().join(format!("actus-no-float-integer-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"integer_app\"\nversion = \"0.1.0\"\n\n[build]\nverify_no_float_ir = true\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "\"\"\"Entry point that returns 0 without doing any work.\"\"\"\nverb main() -> Int { return 0; }\n")
        .expect("write integer source");
    fs::create_dir_all(root.join("tests")).expect("create test directory");
    fs::write(root.join("tests/smoke.act"), "meta test\nverb smoke() -> Int { return 0; }\n")
        .expect("write integer test");

    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["check", "--strict"])
        .current_dir(&root)
        .output()
        .expect("run strict integer check");
    assert!(check.status.success(), "stderr: {}", String::from_utf8_lossy(&check.stderr));
    let tests = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["test", "--strict"])
        .current_dir(&root)
        .output()
        .expect("run strict integer tests");
    assert!(tests.status.success(), "stderr: {}", String::from_utf8_lossy(&tests.stderr));

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "obj"])
        .current_dir(&root)
        .output()
        .expect("run integer zero-float build");

    assert!(output.status.success(), "stderr: {}", String::from_utf8_lossy(&output.stderr));
    assert!(String::from_utf8_lossy(&output.stdout).contains("no floating-point instructions"));
    let executable = root.join("integer_app");
    let executable_build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o", executable.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("build integer executable");
    assert!(
        executable_build.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&executable_build.stderr)
    );
    let run = Command::new(&executable).output().expect("run integer executable");
    assert!(run.status.success());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn package_zero_float_policy_rejects_float_builds_with_function_context() {
    let root = std::env::temp_dir().join(format!("actus-no-float-float-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source root");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"float_app\"\nversion = \"0.1.0\"\n\n[build]\nverify_no_float_ir = true\n",
    )
    .expect("write manifest");
    fs::write(
        root.join("src/main.act"),
        "\"\"\"Entry point that binds an f32 constant and returns 0.\"\"\"\nverb main() -> Int { erg value: f32 = 1.0f32; return 0; }\n",
    )
    .expect("write float source");

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "obj"])
        .current_dir(&root)
        .output()
        .expect("run float zero-float build");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(stderr.contains("native function `main`"), "stderr: {stderr}");
    assert!(stderr.contains("floating-point IR instructions"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn project_templates_reject_freestanding_without_a_target() {
    let root = std::env::temp_dir().join(format!("actus-new-bare-{}", unique_suffix()));
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["new", root.to_str().unwrap(), "--runtime", "freestanding", "--no-git"])
        .output()
        .expect("run new command");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("requires an explicit target"));
    assert!(!root.exists());
}

#[test]
fn init_prints_next_steps_and_initializes_main() {
    let root = std::env::temp_dir().join(format!("actus-init-main-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create init directory");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["init"])
        .current_dir(&root)
        .output()
        .expect("run init command");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("actus run"));
    assert_main_branch_or_parent_repository(&root);
    let _ = fs::remove_dir_all(root);
}

fn assert_main_branch_or_parent_repository(root: &Path) {
    let parent_repository =
        root.ancestors().skip(1).any(|directory| directory.join(".git").exists());
    if parent_repository {
        assert!(!root.join(".git").exists());
        return;
    }
    let branch = Command::new("git")
        .args(["-C", root.to_str().unwrap(), "symbolic-ref", "--short", "HEAD"])
        .output()
        .expect("read initial branch");
    assert!(branch.status.success());
    assert_eq!(String::from_utf8_lossy(&branch.stdout).trim(), "main");
}

#[test]
fn init_creates_an_existing_directory_project_without_git() {
    let root = std::env::temp_dir().join(format!("actus-init-{}", unique_suffix()));
    fs::create_dir_all(&root).expect("create init directory");
    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["init", "--no-git"])
        .current_dir(&root)
        .status()
        .expect("run init command");

    assert!(status.success());
    assert!(root.join("Actus.toml").is_file());
    assert!(root.join("src/main.act").is_file());
    assert!(!root.join(".git").exists());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn check_validates_source_without_emitting_code() {
    let input = std::env::temp_dir().join(format!("actus-check-{}.act", unique_suffix()));
    fs::write(&input, "\"\"\"Entry point that returns the constant 42.\"\"\"\nverb main() -> Int { return 42; }\n").expect("write source");

    let result = run_with_args(vec!["check".to_owned(), input.display().to_string()].into_iter());

    assert_eq!(result, 0);
    assert!(!input.with_extension("o").exists());
    let _ = fs::remove_file(input);
}

#[test]
fn check_validates_a_module_sibling_through_its_facade() {
    let root = std::env::temp_dir().join(format!("actus-check-module-{}", unique_suffix()));
    let module = root.join("src/path");
    fs::create_dir_all(&module).expect("create module directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"module-check\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(module.join("path.act"), "open types;\nopen use;\n").expect("write module facade");
    fs::write(module.join("types.act"), "open struct Token { erg byte: Int, }\n")
        .expect("write type sibling");
    fs::write(
        module.join("use.act"),
        "open verb inspect(abs token: Token) -> Int { return token.byte; }\n",
    )
    .expect("write dependent sibling");

    let result = run_with_args(
        vec!["check".to_owned(), module.join("use.act").display().to_string()].into_iter(),
    );

    assert_eq!(result, 0);
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn native_build_propagates_nested_generic_instances_through_an_imported_module() {
    let root =
        std::env::temp_dir().join(format!("actus-nested-generic-module-{}", unique_suffix()));
    let module = root.join("src/aie");
    fs::create_dir_all(&module).expect("create module directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"nested-generic-module\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "import { open aie };\n\"\"\"Entry point that builds a Storage of capacity 4 and returns the result of outer on it as Int.\"\"\"\nverb main() -> Int { erg storage: Storage[4] = Storage[4] { values: Array[u32, 4](), }; return outer(storage: ins storage) as Int; }\n")
        .expect("write root source");
    fs::write(module.join("aie.act"), "\"\"\"Re-export the engine module declarations for the fixture project.\"\"\" open engine;\n").expect("write module facade");
    fs::write(
        module.join("engine.act"),
        "\"\"\"Fixed-capacity storage that holds N unsigned values for the fixture.\"\"\" open struct Storage[N: Usize] { \"\"\"The owned value array of the storage.\"\"\" erg values: Array[u32, N], } \"\"\"Borrow the storage through an exclusive ins loan and return its capacity N as an unsigned value.\"\"\" open verb inner[N: Usize](ins storage: Storage[N]) -> u32 { return N as u32; } \"\"\"Loan the storage through ins to inner and return the capacity value that inner reports.\"\"\" open verb outer[N: Usize](ins storage: Storage[N]) -> u32 { return inner(storage: ins storage); }\n",
    )
    .expect("write generic module source");
    let output = root.join("nested-generic-module");
    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o", output.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("build imported nested generic module");
    assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    let status = Command::new(&output).status().expect("run nested generic module");
    assert_eq!(status.code(), Some(4));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn native_build_propagates_nested_generics_through_a_child_facade() {
    let root = std::env::temp_dir().join(format!("actus-nested-generic-child-{}", unique_suffix()));
    let child = root.join("src/aie/runtime");
    fs::create_dir_all(&child).expect("create child module directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"nested-generic-child\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(
        root.join("src/main.act"),
        "import { open aie };\n\"\"\"Entry point that builds a Storage of capacity 4 and returns the result of outer on it as Int.\"\"\"\nverb main() -> Int { erg storage: Storage[4] = Storage[4] { values: Array[u32, 4](), }; return outer(storage: ins storage) as Int; }\n",
    )
    .expect("write root source");
    fs::write(root.join("src/aie/aie.act"), "\"\"\"Re-export the runtime module declarations for the fixture project.\"\"\" open runtime;\n").expect("write parent facade");
    fs::write(child.join("runtime.act"), "\"\"\"Re-export the engine module declarations for the fixture project.\"\"\" open engine;\n").expect("write child facade");
    fs::write(
        child.join("engine.act"),
        "\"\"\"Fixed-capacity storage that holds N unsigned values for the fixture.\"\"\" open struct Storage[N: Usize] { \"\"\"The owned value array of the storage.\"\"\" erg values: Array[u32, N], } \"\"\"Borrow the storage through an exclusive ins loan and return its capacity N as an unsigned value.\"\"\" open verb inner[N: Usize](ins storage: Storage[N]) -> u32 { return N as u32; } \"\"\"Loan the storage through ins to inner and return the capacity value that inner reports.\"\"\" open verb outer[N: Usize](ins storage: Storage[N]) -> u32 { return inner(storage: ins storage); }\n",
    )
    .expect("write nested generic source");

    let output = root.join("nested-generic-child");
    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o", output.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("build nested generic child module");
    assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    let status = Command::new(&output).status().expect("run nested generic child module");
    assert_eq!(status.code(), Some(4));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn native_build_specializes_root_generic_calls_through_nested_facades() {
    let root = std::env::temp_dir().join(format!("actus-cross-module-generic-{}", unique_suffix()));
    let implementation = root.join("src/device/runtime");
    fs::create_dir_all(&implementation).expect("create nested module tree");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"cross-module-generic\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(
        root.join("src/main.act"),
        "import { open device };\n\"\"\"Passes an exclusively borrowed Storage of capacity N on to forward and returns the u32 it produced.\"\"\"\nverb wrapper[N: Usize](ins value: Storage[N]) -> u32 { return forward(value: ins value); }\n\"\"\"Entry point that builds a Storage of capacity 4 with a zeroed array and returns the result of wrapper as Int.\"\"\"\nverb main() -> Int { erg value: Storage[4] = Storage[4] { values: Array[u32, 4]() }; return wrapper(value: ins value) as Int; }\n",
    )
    .expect("write root source");
    fs::write(root.join("src/device/device.act"), "\"\"\"Re-export the runtime module declarations for the fixture project.\"\"\" open runtime;\n").expect("write parent facade");
    fs::write(root.join("src/device/runtime/runtime.act"), "\"\"\"Re-export the implementation module declarations for the fixture project.\"\"\" open implementation;\n")
        .expect("write child facade");
    fs::write(
        implementation.join("implementation.act"),
        "\"\"\"Fixed-capacity storage that holds N unsigned values for the fixture.\"\"\" open struct Storage[N: Usize] { \"\"\"The owned value array of the storage.\"\"\" erg values: Array[u32, N], } \"\"\"Borrow the storage through an exclusive ins loan and return its capacity N as an unsigned value.\"\"\" open verb forward[N: Usize](ins value: Storage[N]) -> u32 { return N as u32; }\n",
    )
    .expect("write generic implementation");

    let output = root.join("cross-module-generic");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&root)
        .output()
        .expect("build cross-module generic fixture");
    assert!(
        build.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&output).status().expect("run cross-module generic fixture");
    assert_eq!(status.code(), Some(4));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn phase29_nested_generic_facade_baseline_passes_all_native_stages() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase-29/nested-generic-facade");
    let compiler = env!("CARGO_BIN_EXE_actus");

    let check = Command::new(compiler)
        .args(["check", "--strict"])
        .current_dir(&fixture)
        .output()
        .expect("run phase 29 baseline check");
    assert!(check.status.success(), "stderr: {}", String::from_utf8_lossy(&check.stderr));

    let first_object =
        std::env::temp_dir().join(format!("actus-phase29-first-{}.obj", unique_suffix()));
    let object = Command::new(compiler)
        .args(["build", "--strict", "--emit", "obj"])
        .args(["-o"])
        .arg(&first_object)
        .current_dir(&fixture)
        .output()
        .expect("build phase 29 baseline object");
    assert!(object.status.success(), "stderr: {}", String::from_utf8_lossy(&object.stderr));
    assert!(String::from_utf8_lossy(&object.stdout).contains("no floating-point instructions"));

    let second_object =
        std::env::temp_dir().join(format!("actus-phase29-second-{}.obj", unique_suffix()));
    let repeated_object = Command::new(compiler)
        .args(["build", "--strict", "--emit", "obj", "-o"])
        .arg(&second_object)
        .current_dir(&fixture)
        .output()
        .expect("repeat phase 29 baseline object build");
    assert!(
        repeated_object.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&repeated_object.stderr)
    );
    assert_eq!(
        fs::read(&first_object).expect("read first phase 29 object"),
        fs::read(&second_object).expect("read second phase 29 object")
    );

    let executable = std::env::temp_dir().join(format!("actus-phase29-{}", unique_suffix()));
    let build = Command::new(compiler)
        .args(["build", "--strict", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(&fixture)
        .output()
        .expect("build phase 29 baseline executable");
    assert!(build.status.success(), "stderr: {}", String::from_utf8_lossy(&build.stderr));

    let run = Command::new(&executable).output().expect("run phase 29 baseline executable");
    assert_eq!(run.status.code(), Some(24));

    let tests = Command::new(compiler)
        .args(["test", "--strict"])
        .current_dir(&fixture)
        .output()
        .expect("run phase 29 package tests");
    assert!(tests.status.success(), "stderr: {}", String::from_utf8_lossy(&tests.stderr));
    assert!(
        String::from_utf8_lossy(&tests.stdout).contains("nested_generic_test ... ok"),
        "stdout: {}",
        String::from_utf8_lossy(&tests.stdout)
    );

    let _ = fs::remove_file(first_object);
    let _ = fs::remove_file(second_object);
    let _ = fs::remove_file(executable);
    let _ = fs::remove_dir_all(fixture.join("capsula"));
}

#[cfg(unix)]
#[test]
fn native_build_links_multiple_child_facades_once() {
    let root = std::env::temp_dir().join(format!("actus-multiple-children-{}", unique_suffix()));
    let runtime = root.join("src/device/runtime");
    let layout = root.join("src/device/layout");
    fs::create_dir_all(&runtime).expect("create runtime directory");
    fs::create_dir_all(&layout).expect("create layout directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"multiple-children\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(
        root.join("src/main.act"),
        "import { open device };\n\"\"\"Entry point that returns the sum of runtime_value and layout_value.\"\"\"\nverb main() -> Int { return runtime_value() + layout_value(); }\n",
    )
    .expect("write root source");
    fs::write(root.join("src/device/device.act"), "open runtime; open layout;\n")
        .expect("write parent facade");
    fs::write(runtime.join("runtime.act"), "open api;\n").expect("write runtime facade");
    fs::write(runtime.join("api.act"), "open verb runtime_value() -> Int { return 40; }\n")
        .expect("write runtime implementation");
    fs::write(layout.join("layout.act"), "open api;\n").expect("write layout facade");
    fs::write(layout.join("api.act"), "open verb layout_value() -> Int { return 2; }\n")
        .expect("write layout implementation");

    let output = root.join("multiple-children");
    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o", output.to_str().unwrap()])
        .current_dir(&root)
        .output()
        .expect("build package with multiple child facades");
    assert!(result.status.success(), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    let status = Command::new(&output).status().expect("run multiple child executable");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn watch_once_checks_the_project_entry() {
    let root = std::env::temp_dir().join(format!("actus-watch-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"watcher\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "\"\"\"Entry point that returns 0 without doing any work.\"\"\"\nverb main() -> Int { return 0; }\n")
        .expect("write entry source");

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["watch", "--once"])
        .current_dir(&root)
        .output()
        .expect("run watch command");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("watching `") && stdout.contains("main.act`"));
    assert!(stdout.contains("checked `") && stdout.contains("main.act` successfully"));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn check_and_run_follow_manifest_source_root_and_entry() {
    let root = std::env::temp_dir().join(format!("actus-custom-entry-{}", unique_suffix()));
    fs::create_dir_all(root.join("app")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"custom\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nsource_root = \"app\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("app/main.act"), "\"\"\"Entry point that returns the constant 44.\"\"\"\nverb main() -> Int { return 44; }\n")
        .expect("write entry source");

    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&root)
        .output()
        .expect("run check command");
    assert!(check.status.success(), "stderr: {}", String::from_utf8_lossy(&check.stderr));
    assert!(String::from_utf8_lossy(&check.stdout).contains("app/main.act"));

    let run = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("run")
        .current_dir(&root)
        .output()
        .expect("run project");
    assert_eq!(
        run.status.code(),
        Some(44),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn watch_rechecks_after_a_source_change_and_surfaces_failure() {
    let root = std::env::temp_dir().join(format!("actus-watch-change-{}", unique_suffix()));
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"watcher\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    let source = root.join("src/main.act");
    fs::write(&source, "\"\"\"Entry point that returns 0 without doing any work.\"\"\"\nverb main() -> Int { return 0; }\n").expect("write entry source");

    let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["watch", "--interval", "20"])
        .current_dir(&root)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start watch command");
    thread::sleep(Duration::from_millis(100));
    fs::write(&source, "\"\"\"Entry point whose return statement has no expression, so the parser must reject it.\"\"\"\nverb main() -> Int { return ; }\n").expect("write invalid source");
    thread::sleep(Duration::from_millis(150));
    let _ = child.kill();
    let output = child.wait_with_output().expect("collect watch output");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("change detected"), "stdout: {stdout}");
    assert!(stderr.contains("error[") || stderr.contains("expected"), "stderr: {stderr}");
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn build_discovers_the_manifest_entry_without_an_input_path() {
    let root = std::env::temp_dir().join(format!("actus-build-entry-{}", unique_suffix()));
    let output = root.join("hello");
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"entry\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "\"\"\"Entry point that returns the constant 42.\"\"\"\nverb main() -> Int { return 42; }\n")
        .expect("write entry source");

    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&root)
        .output()
        .expect("run build command");

    assert!(
        result.status.success(),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(Command::new(&output).status().unwrap().code(), Some(42));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn build_discovers_a_parent_manifest_from_a_nested_directory() {
    let root = std::env::temp_dir().join(format!("actus-build-nested-{}", unique_suffix()));
    let nested = root.join("src").join("nested");
    let output = nested.join("hello");
    fs::create_dir_all(&nested).expect("create nested source directory");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"nested\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("src/main.act"), "\"\"\"Entry point that returns the constant 43.\"\"\"\nverb main() -> Int { return 43; }\n")
        .expect("write entry source");

    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "-o"])
        .arg(&output)
        .current_dir(&nested)
        .output()
        .expect("run nested build command");

    assert!(
        result.status.success(),
        "stdout: {} stderr: {}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(Command::new(&output).status().unwrap().code(), Some(43));
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn run_accepts_release_profile_and_forwards_arguments() {
    let input = std::env::temp_dir().join(format!("actus-run-options-{}.act", unique_suffix()));
    fs::write(&input, "\"\"\"Entry point that returns the constant 42.\"\"\"\nverb main() -> Int { return 42; }\n").expect("write source");

    let result = run_with_args(
        vec![
            "run".to_owned(),
            input.display().to_string(),
            "--release".to_owned(),
            "--".to_owned(),
            "argument".to_owned(),
        ]
        .into_iter(),
    );

    assert_eq!(result, 42);
    let _ = fs::remove_file(input);
}

#[cfg(unix)]
#[test]
fn run_preserves_program_output_and_reports_status_without_temp_path() {
    let input = std::env::temp_dir().join(format!("actus-run-output-{}.act", unique_suffix()));
    fs::write(&input, "\"\"\"\ncontract:\npurpose:\n    Print the number 42 and return 7 as the exit status.\noutputs:\n    7.\nside_effects:\n    Writes the number 42 to standard output.\n\"\"\"\nverb main() -> Int { println(int: 42); return 7; }\n").expect("write source");

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["run", input.to_str().unwrap()])
        .output()
        .expect("run source");

    assert_eq!(output.status.code(), Some(7));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("process exited with status 7"));
    assert!(!stderr.contains("/tmp/actus-run-"));
    assert!(!output.stdout.windows(5).any(|window| window == b"built"));
    let _ = fs::remove_file(input);
}

#[cfg(unix)]
#[test]
fn run_reports_build_failures_without_exposing_temp_paths() {
    let input = std::env::temp_dir().join(format!("actus-invalid-source-{}.act", unique_suffix()));
    fs::write(&input, "\"\"\"Entry point whose return statement has no expression, so the parser must reject it.\"\"\"\nverb main() -> Int { return ; }\n").expect("write invalid source");

    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["run", input.to_str().unwrap()])
        .output()
        .expect("run invalid source");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("process exited with status"));
    assert!(!stderr.contains("/tmp/actus-run-"));
    assert!(!output.stdout.windows(5).any(|window| window == b"built"));
    let _ = fs::remove_file(input);
}
