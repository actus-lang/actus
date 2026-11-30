//! `println` and `eprintln` on every native back end (ADR-0084, bug #155 step A): the bytes of
//! each label, the bytes of each form the one console API replaces, and the line that reaches a
//! pipe before the process is killed.

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::process::Command;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(unix)]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Backends compiled into this test build.
#[cfg(unix)]
fn enabled_backends() -> Vec<&'static str> {
    let backends: Vec<&'static str> = [
        #[cfg(feature = "llvm")]
        "llvm",
        #[cfg(feature = "cranelift")]
        "cranelift",
    ]
    .to_vec();
    assert!(!backends.is_empty(), "no native backend is enabled");
    backends
}

/// Builds a single-file program with `backend` and returns the path of the executable.
#[cfg(unix)]
fn build(name: &str, backend: &str, source: &str) -> std::path::PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-println-{name}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, source).expect("write console source");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "--emit", "exe", "--backend", backend, "-o"])
        .arg(&output)
        .arg(&input)
        .output()
        .expect("build console source");
    let _ = fs::remove_file(input);
    assert!(
        build.status.success(),
        "{backend} build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    output
}

/// Builds a single-file program with every enabled backend, runs it, and
/// returns each backend's name with its output.
#[cfg(unix)]
fn build_and_run_on_each_backend(
    name: &str,
    source: &str,
) -> Vec<(&'static str, std::process::Output)> {
    enabled_backends()
        .into_iter()
        .map(|backend| {
            let executable = build(name, backend, source);
            let run = Command::new(&executable).output().expect("run console executable");
            let _ = fs::remove_file(executable);
            (backend, run)
        })
        .collect()
}

/// One call of the one console API for every label, in the order the expected bytes list them.
#[cfg(unix)]
fn every_label(verb: &str) -> String {
    format!(
        "verb main() {{ erg bytes = Buffer[0]; append(bytes, 65); append(bytes, 66); erg text: String = \"s\"; \
         {verb}(string: abs text); {verb}(int: 42); {verb}(buffer: abs bytes); {verb}(byte: 200u8); \
         {verb}(bool: true); {verb}(format: \"n={{}}\", int: 5); {verb}(format: \"f={{}}\", bool: false); }}\n"
    )
}

#[cfg(unix)]
const EVERY_LABEL: &[u8] = b"s\n42\nAB\n200\ntrue\nn=5\nf=false\n";

/// REQ-STD-0001, REQ-STD-0009
#[cfg(unix)]
#[test]
fn println_writes_every_label_and_a_newline_to_stdout() {
    for (backend, run) in build_and_run_on_each_backend("println", &every_label("println")) {
        assert_eq!(run.stdout, EVERY_LABEL, "{backend} stdout");
        assert!(run.stderr.is_empty(), "{backend} stderr");
    }
}

/// REQ-STD-0002, REQ-STD-0009
#[cfg(unix)]
#[test]
fn eprintln_writes_every_label_and_a_newline_to_stderr() {
    for (backend, run) in build_and_run_on_each_backend("eprintln", &every_label("eprintln")) {
        assert_eq!(run.stderr, EVERY_LABEL, "{backend} stderr");
        assert!(run.stdout.is_empty(), "{backend} stdout");
    }
}

/// REQ-STD-0001
#[cfg(unix)]
#[test]
fn println_of_a_buffer_writes_the_bytes_of_the_buffer_and_one_newline() {
    let source = "verb main() { erg empty = Buffer[0]; erg line = Buffer[0]; append(line, 10); println(buffer: abs empty); println(buffer: abs line); }\n";
    for (backend, run) in build_and_run_on_each_backend("println-buffer", source) {
        assert_eq!(run.stdout, b"\n\n\n", "{backend} stdout");
    }
}

/// The new form of each call that `E1154` reports, the bytes it writes to standard output and to
/// standard error, and the form it replaces. The old form wrote the same bytes; the base compiler
/// ran each old form and these are the bytes it wrote.
#[cfg(unix)]
const REPLACED_FORMS: [(&str, &str, &[u8], &[u8]); 15] = [
    ("print(string: abs text)", "println(string: abs text)", b"t\n", b""),
    ("print(int: 7)", "println(int: 7)", b"7\n", b""),
    ("print(byte: 200u8)", "println(byte: 200u8)", b"200\n", b""),
    ("print(bool: false)", "println(bool: false)", b"false\n", b""),
    ("print(format: \"n={}\", int: 7)", "println(format: \"n={}\", int: 7)", b"n=7\n", b""),
    ("eprint(string: abs text)", "eprintln(string: abs text)", b"", b"t\n"),
    ("eprint(int: 7)", "eprintln(int: 7)", b"", b"7\n"),
    (
        "eprint(format: \"n={}\", bool: true)",
        "eprintln(format: \"n={}\", bool: true)",
        b"",
        b"n=true\n",
    ),
    ("io::println(text: abs text)", "println(string: abs text)", b"t\n", b""),
    ("io::print_int(value: 7)", "println(int: 7)", b"7\n", b""),
    ("io::printlnb(text: abs bytes)", "println(buffer: abs bytes)", b"AB\n", b""),
    ("io::eprintln(buffer: abs bytes)", "eprintln(buffer: abs bytes)", b"", b"AB\n"),
    ("io::eprint_int(value: 7)", "eprintln(int: 7)", b"", b"7\n"),
    ("io::printb(text: abs bytes)", "print(buffer: abs bytes)", b"AB", b""),
    ("io::eprint(buffer: abs bytes)", "eprint(buffer: abs bytes)", b"", b"AB"),
];

/// REQ-STD-0005, REQ-STD-0006
#[cfg(unix)]
#[test]
fn each_replaced_form_and_its_fix_write_the_same_bytes() {
    for (old, new, stdout, stderr) in REPLACED_FORMS {
        let source = format!(
            "verb main() {{ erg bytes = Buffer[0]; append(bytes, 65); append(bytes, 66); erg text: String = \"t\"; {new}; }}\n"
        );
        for (backend, run) in build_and_run_on_each_backend("fixed-form", &source) {
            assert_eq!(run.stdout, stdout, "{old} -> {new}: {backend} stdout");
            assert_eq!(run.stderr, stderr, "{old} -> {new}: {backend} stderr");
        }
    }
}

/// REQ-STD-0001
#[cfg(unix)]
#[test]
fn a_println_of_a_buffer_reaches_a_pipe_before_the_process_is_killed() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let source = "verb main() { erg bytes = Buffer[0]; append(bytes, 65); append(bytes, 66); println(buffer: abs bytes); loop { } }\n";
    for backend in enabled_backends() {
        let executable = build("pipe-killed", backend, source);
        let mut child = Command::new(&executable)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the program that never ends");
        let mut stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        // A line that never arrives must fail the test, not hang it: the watchdog kills the
        // program after thirty seconds, which ends the read.
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watchdog = {
            let (finished, pid) = (finished.clone(), child.id().to_string());
            std::thread::spawn(move || {
                for _ in 0..300 {
                    if finished.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = Command::new("kill").args(["-9", &pid]).status();
            })
        };
        let mut line = String::new();
        let first = stdout.read_line(&mut line);
        finished.store(true, Ordering::Relaxed);
        let _ = watchdog.join();
        // SIGKILL: no flush at exit can run, so only a line that was flushed has arrived.
        child.kill().expect("kill the program");
        child.wait().expect("wait for the program");
        let _ = fs::remove_file(executable);
        assert_eq!(first.expect("read the line"), 3, "{backend}: the line must arrive");
        assert_eq!(line, "AB\n", "{backend}");
    }
}
