#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSection, ObjectSymbol};

const CASES: &[(&str, &str)] =
    &[("64", "aggregate_64.act"), ("1024", "aggregate_1024.act"), ("65536", "aggregate_65536.act")];

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("scalable_aggregate")
        .join(name)
}

fn run_cli(arguments: &[String]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .output()
        .expect("run Actus compiler child process")
}

fn status_label(status: std::process::ExitStatus) -> String {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;

    if let Some(code) = status.code() {
        return format!("exit={code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("signal={signal} shell_status={}", 128 + signal);
    }
    "unknown_status".to_owned()
}

fn run_case(size: &str, file: &str) {
    let input = fixture(file);
    let root = std::env::temp_dir().join(format!("actus-scale-{size}-{}", unique_suffix()));
    let output = root.with_extension("bin");
    let check = run_cli(&["check".to_owned(), input.display().to_string(), "--strict".to_owned()]);
    println!("SCALE_CASE size={size} stage=check {}", status_label(check.status));
    assert!(check.status.success(), "check failed for {size}: {:?}", check.stderr);

    let build = run_cli(&[
        "build".to_owned(),
        input.display().to_string(),
        "--strict".to_owned(),
        "--emit".to_owned(),
        "exe".to_owned(),
        "-o".to_owned(),
        output.display().to_string(),
    ]);
    println!("SCALE_CASE size={size} stage=build {}", status_label(build.status));
    assert!(build.status.success(), "build failed for {size}: {:?}", build.stderr);

    let metadata = fs::metadata(&output).expect("read executable metadata");
    println!("SCALE_CASE size={size} executable_bytes={}", metadata.len());
    let execution = Command::new(&output).output().expect("run scale executable");
    println!("SCALE_CASE size={size} stage=run {}", status_label(execution.status));
    assert_eq!(execution.status.code(), Some(42));
    let _ = fs::remove_file(output);
}

#[test]
fn compiles_and_runs_small_scalable_aggregate_fixtures() {
    for (size, file) in CASES.iter() {
        run_case(size, file);
    }
}

#[test]
fn large_zero_initialized_aggregate_has_bounded_zeroing_storage() {
    let input = fixture("aggregate_65536.act");
    let root = std::env::temp_dir().join(format!("actus-scale-object-{}", unique_suffix()));
    let output = root.with_extension("o");
    let build = run_cli(&[
        "build".to_owned(),
        input.display().to_string(),
        "--strict".to_owned(),
        "--emit".to_owned(),
        "obj".to_owned(),
        "-o".to_owned(),
        output.display().to_string(),
    ]);
    assert!(build.status.success(), "object build failed: {:?}", build.stderr);

    let bytes = fs::read(&output).expect("read generated object");
    let object = object::File::parse(bytes.as_slice()).expect("parse generated object");
    let has_allocator_symbol = object
        .symbols()
        .any(|symbol| symbol.name().is_ok_and(|name| name.contains("actus_aggregate_allocate")));
    assert!(
        has_allocator_symbol,
        "large aggregate initialization must use bounded runtime storage"
    );
    let initialized_bytes = object
        .sections()
        .filter(|section| section.kind() == object::SectionKind::Data)
        .map(|section| section.size())
        .sum::<u64>();
    assert!(
        initialized_bytes <= 4096,
        "large aggregate zeroing must not become a static initializer: {initialized_bytes} bytes"
    );
    let _ = fs::remove_file(output);
}

/// What `backend` makes of a program that ends two arrays of `count` elements on two exits: the
/// bytes of machine code, and the exit status of the program on a stack of 256 KiB.
fn array_release(backend: &str, count: usize) -> (u64, Option<i32>) {
    let root = std::env::temp_dir().join(format!("actus-scale-release-{}", unique_suffix()));
    let (input, output) = (root.with_extension("act"), root.with_extension("bin"));
    let source = format!(
        "struct Pair {{ erg first: Option[Buffer], erg second: Buffer, }}\n\
         verb main() -> Int {{\n    erg pairs = Array[Pair, {count}]();\n    \
         erg rows = Array[Array[Pair, {count}], 2]();\n    \
         pairs[{count} - 1].second = Buffer[7];\n    \
         if buffer_length(buffer: abs rows[1][2].second) == 1 {{ return 1; }}\n    \
         return buffer_length(buffer: abs pairs[{count} - 1].second);\n}}\n"
    );
    fs::write(&input, source).expect("write release fixture");
    let mut code = 0;
    for (emit, file) in [("obj", root.with_extension("o")), ("exe", output.clone())] {
        let mut arguments = vec!["build".to_owned(), input.display().to_string()];
        arguments.extend(["--backend", backend, "--emit", emit, "-o"].map(str::to_owned));
        arguments.push(file.display().to_string());
        let build = run_cli(&arguments);
        assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
        if emit == "obj" {
            let bytes = fs::read(&file).expect("read generated object");
            let object = object::File::parse(bytes.as_slice()).expect("parse generated object");
            let sections = object.sections().filter(|one| one.kind() == object::SectionKind::Text);
            code = sections.map(|section| section.size()).sum();
            let _ = fs::remove_file(file);
        }
    }
    let run = format!("ulimit -s 256 && exec '{}'", output.display());
    let status = Command::new("sh").args(["-c", &run]).status().expect("run the program");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
    (code, status.code())
}

/// The release of an array is a loop: neither the code that ends one nor the frame of the verb
/// that does grows with the number of its elements.
///
/// REQ-CLEAN-0033
#[test]
fn the_release_of_an_array_does_not_grow_with_the_array() {
    let mut ran = 0;
    for (backend, built) in
        [("llvm", cfg!(feature = "llvm")), ("cranelift", cfg!(feature = "cranelift"))]
    {
        if !built {
            continue;
        }
        let [(small, one), (large, other)] =
            [10_000, 200_000].map(|count| array_release(backend, count));
        assert!(
            small.abs_diff(large) < 64,
            "{backend}: {small} bytes for 10000, {large} for 200000"
        );
        assert!(large < 8192, "{backend}: {large} bytes");
        assert_eq!((one, other), (Some(7), Some(7)), "{backend}");
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

#[test]
fn rejects_inline_array_size_overflow_during_native_layout() {
    let root = std::env::temp_dir().join(format!("actus-scale-overflow-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("o");
    fs::write(
        &input,
        "\"\"\"Entry point that creates an array of u64 values with the maximum u32 element count, which exceeds the supported size, and returns its first element as Int.\"\"\"\nverb main() -> Int { erg values: Array[u64, 4294967295] = Array[u64, 4294967295](); return values[0u32] as Int; }",
    )
    .expect("write overflow fixture");
    let build = run_cli(&[
        "build".to_owned(),
        input.display().to_string(),
        "--strict".to_owned(),
        "--emit".to_owned(),
        "obj".to_owned(),
        "-o".to_owned(),
        output.display().to_string(),
    ]);
    let stderr = String::from_utf8_lossy(&build.stderr);
    assert!(!build.status.success());
    assert!(
        stderr.contains("error[E1170]") && stderr.contains("takes 34359738360 bytes"),
        "unexpected diagnostic: {stderr}"
    );
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}
