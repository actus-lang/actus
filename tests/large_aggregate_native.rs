#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
use std::fs;
#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
use actus::cli::run_with_args;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
fn large_fixed_array_uses_runtime_storage(backend: &str) {
    const LARGE_ARRAY_CAPACITY: usize = 64 * 1024;
    let source = format!(
        "struct Cell {{ erg value: u8, }}\n\"\"\"Entry point that creates an array of Cell structs of the largest supported capacity, stores 41 in its last cell and returns that value plus 1.\"\"\"\nverb main() -> Int {{ erg cells: Array[Cell, {LARGE_ARRAY_CAPACITY}] = Array[Cell, {LARGE_ARRAY_CAPACITY}](); cells[{last_index}].value = 41u8; return cells[{last_index}].value as Int + 1; }}\n",
        last_index = LARGE_ARRAY_CAPACITY - 1,
    );
    let root =
        std::env::temp_dir().join(format!("actus-large-aggregate-{backend}-{}", unique_suffix()));
    let input = root.join("main.act");
    let output = root.join("main.bin");
    fs::create_dir_all(&root).expect("create large aggregate fixture directory");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"large-aggregate-{backend}\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"{backend}\"\n"
        ),
    )
    .expect("write large aggregate manifest");
    fs::write(&input, &source).expect("write large aggregate source");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--strict".to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0, "{backend} large aggregate build should pass");
    let status = std::process::Command::new(&output).status().expect("run large aggregate fixture");
    assert_eq!(status.code(), Some(42), "{backend} large aggregate runtime should pass");
    let _ = fs::remove_dir_all(root);
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
#[test]
fn large_fixed_array_uses_runtime_storage_with_cranelift() {
    large_fixed_array_uses_runtime_storage("cranelift");
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
#[test]
fn large_fixed_array_uses_runtime_storage_with_llvm() {
    large_fixed_array_uses_runtime_storage("llvm");
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
#[test]
fn freestanding_target_rejects_implicit_large_aggregate_allocation() {
    let source = "struct Cell { erg value: u8, }\n\"\"\"Entry point that creates an array of 131072 Cell structs and returns the value of the first cell as Int.\"\"\"\nverb main() -> Int { erg cells: Array[Cell, 131072] = Array[Cell, 131072](); return cells[0].value as Int; }\n";
    for backend in ["cranelift", "llvm"] {
        let root = std::env::temp_dir()
            .join(format!("actus-large-aggregate-freestanding-{backend}-{}", unique_suffix()));
        let input = root.join("main.act");
        let output = root.join("main.o");
        fs::create_dir_all(&root).expect("create freestanding fixture directory");
        fs::write(
            root.join("Actus.toml"),
            format!(
                "[package]\nname = \"large-aggregate-freestanding-{backend}\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"{backend}\"\ntarget = \"thumbv7em-none-eabihf\"\n"
            ),
        )
        .expect("write freestanding aggregate manifest");
        fs::write(&input, source).expect("write freestanding aggregate source");
        let result = run_with_args(
            vec![
                "build".to_owned(),
                input.display().to_string(),
                "--strict".to_owned(),
                "--emit".to_owned(),
                "obj".to_owned(),
                "-o".to_owned(),
                output.display().to_string(),
            ]
            .into_iter(),
        );
        assert_ne!(result, 0, "{backend} must reject implicit large aggregate allocation");
        let _ = fs::remove_dir_all(root);
    }
}

/// A value that is too large for a frame and for the memory of the process
/// ends the program with a message; nothing is written to a block that does
/// not exist.
///
/// REQ-CLEAN-0031
#[cfg(all(target_os = "linux", feature = "cranelift", feature = "llvm"))]
#[test]
fn a_value_larger_than_the_memory_of_the_process_ends_the_program() {
    use std::os::unix::process::ExitStatusExt;

    let source = "struct Sheet { pad: Array[u8, 900000000], n: Int, }\nverb main() -> Int {\n    \
        erg sheet = Sheet { pad: Array[u8, 900000000](), n: 4, };\n    return sheet.n;\n}\n";
    for backend in ["cranelift", "llvm"] {
        let root = std::env::temp_dir()
            .join(format!("actus-large-aggregate-memory-{backend}-{}", unique_suffix()));
        let (input, output) = (root.join("main.act"), root.join("main.bin"));
        fs::create_dir_all(&root).expect("create fixture directory");
        fs::write(&input, source).expect("write source");
        let arguments = ["build", "--backend", backend, "--emit", "exe", "-o"];
        let paths = [&output, &input].map(|path| path.display().to_string());
        let result = run_with_args(arguments.map(str::to_owned).into_iter().chain(paths));
        assert_eq!(result, 0, "{backend} build should pass");
        let run = std::process::Command::new("sh")
            .args(["-c", "ulimit -c 0 && ulimit -v 700000 && exec \"$0\""])
            .arg(&output)
            .output()
            .expect("run the program");
        let _ = fs::remove_dir_all(root);
        let errors = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.signal(), Some(6), "{backend}: {:?} {errors}", run.status);
        assert!(errors.contains("memory allocation of 900000"), "{backend}: {errors}");
    }
}
