#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(unix)]
use actus::cli::run_with_args;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(unix)]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(unix)]
fn build_and_run(source: &str, artifact: &str) -> i32 {
    build_and_run_with_backend(source, artifact, None)
}

#[cfg(unix)]
fn build_and_run_with_backend(source: &str, artifact: &str, backend: Option<&str>) -> i32 {
    let root = std::env::temp_dir().join(format!("actus-cli-{artifact}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, source).expect("write source");
    let mut arguments = vec!["build".to_owned(), input.display().to_string()];
    if let Some(backend) = backend {
        arguments.extend(["--backend".to_owned(), backend.to_owned()]);
    }
    arguments.extend([
        "--emit".to_owned(),
        "exe".to_owned(),
        "-o".to_owned(),
        output.display().to_string(),
    ]);
    let result = run_with_args(arguments.into_iter());
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run executable");
    let code = status.code().expect("process exit code");
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
    code
}

#[cfg(unix)]
#[test]
fn links_buffer_runtime_operations() {
    let source = "verb main() -> Int { erg buffer: Buffer = Buffer[4]; append(ins buffer, 42); drop(buffer); return 42; }\n";
    assert_eq!(build_and_run(source, "buffer"), 42);
}

#[cfg(unix)]
#[test]
fn drops_buffer_on_return_unwind() {
    let source = "verb main() -> Int { erg buffer: Buffer = Buffer[4]; return 42; }\n";
    assert_eq!(build_and_run(source, "buffer-return"), 42);
}

#[cfg(unix)]
#[test]
fn transfers_buffer_return_ownership() {
    let source = "verb create() -> Buffer { erg buffer: Buffer = Buffer[4]; return buffer; } verb main() -> Int { erg buffer: Buffer = create(); append(ins buffer, 42); return 42; }\n";
    assert_eq!(build_and_run(source, "buffer-return-owner"), 42);
}

#[cfg(unix)]
#[test]
fn transfers_and_appends_a_large_buffer_without_native_fault() {
    let source = "verb fill(ins buffer: Buffer) { erg index: u32 = 0u32; loop { if index >= 4096u32 { break; } append(ins buffer, 65u8); index += 1u32; } } verb create() -> Buffer { erg buffer: Buffer = Buffer[4116]; fill(buffer: ins buffer); return buffer; } verb main() -> Int { erg buffer: Buffer = create(); return buffer[4116u32] as Int; }\n";
    assert_eq!(build_and_run(source, "buffer-large-return-owner"), 65);
}

#[cfg(unix)]
#[test]
fn transfers_dat_buffer_without_duplicate_cleanup() {
    let source = "verb consume(dat buffer: Buffer) -> Int { return 42; } verb main() -> Int { erg buffer: Buffer = Buffer[4]; return consume(buffer: dat buffer); }\n";
    assert_eq!(build_and_run(source, "buffer-dat"), 42);
}

#[cfg(unix)]
#[test]
fn executes_exclusive_buffer_mutation_and_reuses_the_caller_owner() {
    let source = "verb append_one(ins buffer: Buffer) -> Int { append(ins buffer, 1); return 0; } verb main() -> Int { erg buffer: Buffer = Buffer[4]; append_one(buffer: ins buffer); append(ins buffer, 41); return 42; }\n";
    assert_eq!(build_and_run(source, "buffer-ins"), 42);
}

#[cfg(unix)]
#[test]
fn restores_an_ins_buffer_after_a_typed_failure_return() {
    let source = "enum IoError { Failed, } verb fail_after_mutation(ins buffer: Buffer) -> Result[Int, IoError] { append(ins buffer, 7); return Result[Int, IoError].Err(IoError.Failed); } verb main() -> Int { erg buffer: Buffer = Buffer[4]; erg result = fail_after_mutation(buffer: ins buffer); append(ins buffer, 35); return case dat result { Result.Err(_) => 42, Result.Ok(_) => 1, }; }\n";
    assert_eq!(build_and_run(source, "buffer-ins-failure"), 42);
}

#[cfg(unix)]
#[test]
fn returns_and_reuses_a_zero_copy_abs_buffer_view() {
    let source = "verb identity(abs input: Buffer) -> abs Buffer { return input; } verb main() -> Int { erg buffer: Buffer = Buffer[4]; { abs view = ref identity(input: abs buffer); } append(ins buffer, 41); return 42; }\n";
    assert_eq!(build_and_run(source, "buffer-abs-view"), 42);
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn llvm_returns_and_reuses_a_zero_copy_abs_buffer_view() {
    let source = "verb identity(abs input: Buffer) -> abs Buffer { return input; } verb main() -> Int { erg buffer: Buffer = Buffer[4]; { abs view = ref identity(input: abs buffer); } append(ins buffer, 41); return 42; }\n";
    assert_eq!(build_and_run_with_backend(source, "buffer-abs-view-llvm", Some("llvm")), 42);
}
