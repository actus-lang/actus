//! The console calls on every native back end (ADR-0084, bug #155): the bytes of each label of
//! `print`, `eprint`, `println` and `eprintln`, the bytes of each form the one console API
//! replaces, `flush()`, and the output that reaches a pipe before the process is killed.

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
        "verb main() {{ erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); erg text: String = \"s\"; \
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
    let source = "verb main() { erg empty = Buffer[0]; erg line = Buffer[0]; append(ins line, 10); println(buffer: abs empty); println(buffer: abs line); }\n";
    for (backend, run) in build_and_run_on_each_backend("println-buffer", source) {
        assert_eq!(run.stdout, b"\n\n\n", "{backend} stdout");
    }
}

/// The new form of each call of a removed `std::io` console verb that `std::io` declared, the bytes it
/// writes to standard output and to standard error. The removed verb wrote the same bytes; the
/// base compiler ran each removed verb and these are the bytes it wrote.
#[cfg(unix)]
const REPLACED_FORMS: [(&str, &str, &[u8], &[u8]); 9] = [
    ("io::println(text: abs text)", "println(string: abs text)", b"t\n", b""),
    ("io::print_int(value: 7)", "println(int: 7)", b"7\n", b""),
    ("io::printlnb(text: abs bytes)", "println(buffer: abs bytes)", b"AB\n", b""),
    ("io::eprintln(buffer: abs bytes)", "eprintln(buffer: abs bytes)", b"", b"AB\n"),
    ("io::eprint_int(value: 7)", "eprintln(int: 7)", b"", b"7\n"),
    ("io::printb(text: abs bytes)", "print(buffer: abs bytes)", b"AB", b""),
    ("io::eprint(buffer: abs bytes)", "eprint(buffer: abs bytes)", b"", b"AB"),
    ("io::print(text: abs text)", "print(string: abs text)", b"t", b""),
    ("io::flush()", "flush()", b"", b""),
];

/// REQ-STD-0014
#[cfg(unix)]
#[test]
fn each_replaced_form_and_its_fix_write_the_same_bytes() {
    for (old, new, stdout, stderr) in REPLACED_FORMS {
        let source = format!(
            "verb main() {{ erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); erg text: String = \"t\"; {new}; }}\n"
        );
        for (backend, run) in build_and_run_on_each_backend("fixed-form", &source) {
            assert_eq!(run.stdout, stdout, "{old} -> {new}: {backend} stdout");
            assert_eq!(run.stderr, stderr, "{old} -> {new}: {backend} stderr");
        }
    }
}

/// The unlabelled calls that the base compiler could build, the fixed call, and the bytes that
/// both write to standard output and to standard error. The base compiler ran each unlabelled
/// call and these are the bytes it wrote (an integer ended its line, a buffer did not).
#[cfg(unix)]
const UNLABELLED_FORMS: [(&str, &str, &[u8], &[u8]); 4] = [
    ("print(7)", "println(int: 7)", b"7\n", b""),
    ("eprint(8)", "eprintln(int: 8)", b"", b"8\n"),
    ("print(abs bytes)", "print(buffer: abs bytes)", b"AB", b""),
    ("eprint(abs bytes)", "eprint(buffer: abs bytes)", b"", b"AB"),
];

/// REQ-STD-0017
#[cfg(unix)]
#[test]
fn each_fixed_unlabelled_print_writes_the_bytes_the_unlabelled_call_wrote() {
    for (old, new, stdout, stderr) in UNLABELLED_FORMS {
        let source = format!(
            "verb main() {{ erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); {new}; }}\n"
        );
        for (backend, run) in build_and_run_on_each_backend("unlabelled", &source) {
            assert_eq!(run.stdout, stdout, "{old} -> {new}: {backend} stdout");
            assert_eq!(run.stderr, stderr, "{old} -> {new}: {backend} stderr");
        }
    }
}

/// The unlabelled `println` and `eprintln` calls that `E1021` rejects, the labelled call that its
/// fix writes, and the bytes that the fixed call writes to standard output and standard error.
#[cfg(unix)]
const UNLABELLED_LINE_FORMS: [(&str, &str, &[u8], &[u8]); 6] = [
    ("println(abs text)", "println(string: abs text)", b"t\n", b""),
    ("println(7)", "println(int: 7)", b"7\n", b""),
    ("println(true)", "println(bool: true)", b"true\n", b""),
    ("println(abs bytes)", "println(buffer: abs bytes)", b"AB\n", b""),
    ("eprintln(abs text)", "eprintln(string: abs text)", b"", b"t\n"),
    ("eprintln(8)", "eprintln(int: 8)", b"", b"8\n"),
];

/// REQ-STD-0017
#[cfg(unix)]
#[test]
fn each_fixed_unlabelled_println_writes_its_value_and_a_newline() {
    for (old, new, stdout, stderr) in UNLABELLED_LINE_FORMS {
        let source = format!(
            "verb main() {{ erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); erg text: String = \"t\"; {new}; }}\n"
        );
        for (backend, run) in build_and_run_on_each_backend("unlabelled-line", &source) {
            assert_eq!(run.stdout, stdout, "{old} -> {new}: {backend} stdout");
            assert_eq!(run.stderr, stderr, "{old} -> {new}: {backend} stderr");
        }
    }
}

/// The smallest and the largest number of an integer type of up to 64 bits.
#[cfg(unix)]
const NUMBERS: [(&str, &str, &str); 9] = [
    ("Int", "-2147483648", "2147483647"),
    ("u7", "0", "127"),
    ("u8", "0", "255"),
    ("i8", "-128", "127"),
    ("u16", "0", "65535"),
    ("u32", "0", "4294967295"),
    ("i64", "-9223372036854775808", "9223372036854775807"),
    ("u64", "0", "18446744073709551615"),
    ("Usize", "0", "18446744073709551615"),
];

/// `value:` writes a number as `int:` does, whether a name or an operator gives it.
/// REQ-TYPE-0086, REQ-STD-0004
#[cfg(unix)]
#[test]
fn the_value_label_writes_the_number_of_every_integer_type() {
    let mut statements = String::new();
    let mut expected = String::new();
    for (index, (number, least, most)) in NUMBERS.iter().enumerate() {
        for (side, written) in [("low", least), ("high", most)] {
            let name = format!("{side}_{index}");
            statements.push_str(&format!(
                "erg {name}: {number} = {written}; println(value: {name}); \
                 println(value: {name} + 0); println(int: {name}); "
            ));
            expected.push_str(&format!("{written}\n{written}\n{written}\n"));
        }
    }
    let source = format!("verb main() {{ {statements} }}\n");
    for (backend, run) in build_and_run_on_each_backend("value-numbers", &source) {
        assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{backend}");
    }
}

/// `value:` names no kind: a truth is written as `bool:` writes it, whether a literal, a name, an
/// operator, a field, an element or a call gives it.
/// REQ-STD-0026
/// GitHub issue #366
#[cfg(unix)]
#[test]
fn the_value_label_writes_a_truth_by_its_name() {
    let calls = |verb: &str| {
        ["true", "known", "!known", "3 > 2", "lamp.lit", "states[1]", "same(flag: false)"]
            .map(|truth| format!("{verb}(value: {truth}); "))
            .concat()
    };
    let source = format!(
        "struct Lamp {{ erg lit: Bool, }} verb same(erg flag: Bool) -> Bool {{ return flag; }} \
         verb main() {{ erg known = true; erg lamp = Lamp {{ lit: true }}; erg states = Array[Bool, 2](); \
         {}{}{}{} }}\n",
        calls("println"),
        calls("print"),
        calls("eprintln"),
        calls("eprint"),
    );
    let written = "true\ntrue\nfalse\ntrue\ntrue\nfalse\nfalse\ntruetruefalsetruetruefalsefalse";
    for (backend, run) in build_and_run_on_each_backend("value-truths", &source) {
        assert_eq!(String::from_utf8_lossy(&run.stdout), written, "{backend} stdout");
        assert_eq!(String::from_utf8_lossy(&run.stderr), written, "{backend} stderr");
    }
}

/// One call of `print` or `eprint` for each label, with the bytes it writes and no newline. The
/// integers cover every width class the runtime has a symbol for.
#[cfg(unix)]
const PRINT_LABELS: [(&str, &[u8]); 15] = [
    ("{verb}(string: abs text)", b"s"),
    ("{verb}(string: \"lit\")", b"lit"),
    ("{verb}(int: 42)", b"42"),
    ("{verb}(int: -42)", b"-42"),
    ("{verb}(int: big)", b"9000000000"),
    ("{verb}(int: wide)", b"18000000000000000000"),
    ("{verb}(buffer: abs bytes)", b"AB"),
    ("{verb}(byte: 200u8)", b"200"),
    ("{verb}(bool: true)", b"true"),
    ("{verb}(bool: false)", b"false"),
    ("{verb}(format: \"n={}\", int: 5)", b"n=5"),
    ("{verb}(format: \"n={}\", int: big)", b"n=9000000000"),
    ("{verb}(format: \"n={}\", int: wide)", b"n=18000000000000000000"),
    ("{verb}(format: \"f={}\", bool: true)", b"f=true"),
    ("{verb}(format: \"{}!\", int: 0)", b"0!"),
];

/// A program that writes `call` once, with the bindings that `PRINT_LABELS` use.
#[cfg(unix)]
fn print_program(call: &str) -> String {
    format!(
        "verb main() {{ erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); erg text: String = \"s\"; erg big: i64 = 9000000000i64; erg wide: u64 = 18000000000000000000u64; {call}; }}\n"
    )
}

/// REQ-STD-0010
#[cfg(unix)]
#[test]
fn print_writes_exactly_the_bytes_of_each_label_to_stdout_without_a_newline() {
    for (template, expected) in PRINT_LABELS {
        let call = template.replace("{verb}", "print");
        for (backend, run) in build_and_run_on_each_backend("print-label", &print_program(&call)) {
            assert_eq!(run.stdout, expected, "{call}: {backend} stdout");
            assert!(run.stderr.is_empty(), "{call}: {backend} stderr");
        }
    }
}

/// REQ-STD-0010
#[cfg(unix)]
#[test]
fn eprint_writes_exactly_the_bytes_of_each_label_to_stderr_without_a_newline() {
    for (template, expected) in PRINT_LABELS {
        let call = template.replace("{verb}", "eprint");
        for (backend, run) in build_and_run_on_each_backend("eprint-label", &print_program(&call)) {
            assert_eq!(run.stderr, expected, "{call}: {backend} stderr");
            assert!(run.stdout.is_empty(), "{call}: {backend} stdout");
        }
    }
}

/// REQ-STD-0010
#[cfg(unix)]
#[test]
fn two_prints_run_together_and_a_println_ends_the_line() {
    let source = "verb main() { print(string: \"a\"); print(int: 1); print(bool: true); println(string: \"!\"); print(string: \"b\"); }\n";
    for (backend, run) in build_and_run_on_each_backend("print-println", source) {
        assert_eq!(run.stdout, b"a1true!\nb", "{backend} stdout");
    }
}

/// REQ-STD-0014
#[cfg(unix)]
#[test]
fn flush_writes_the_pending_output_and_has_no_effect_on_the_bytes() {
    let source = "verb main() { print(string: \"a\"); flush(); print(string: \"b\"); flush(); }\n";
    for (backend, run) in build_and_run_on_each_backend("flush", source) {
        assert_eq!(run.stdout, b"ab", "{backend} stdout");
    }
}

/// Builds `source` with each enabled backend, starts the program (which never ends), and returns
/// each backend's name with the first `count` bytes that reach its piped standard output before
/// the program is killed.
#[cfg(unix)]
fn bytes_that_arrive_before_the_kill(
    name: &str,
    source: &str,
    count: usize,
) -> Vec<(&'static str, Vec<u8>)> {
    use std::io::Read;
    use std::process::Stdio;

    enabled_backends()
        .into_iter()
        .map(|backend| {
            let executable = build(name, backend, source);
            let mut child = Command::new(&executable)
                .stdout(Stdio::piped())
                .spawn()
                .expect("start the program that never ends");
            let mut stdout = child.stdout.take().expect("piped stdout");
            // Bytes that never arrive must fail the test, not hang it: the watchdog kills the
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
            let mut arrived = vec![0u8; count];
            let read = stdout.read_exact(&mut arrived);
            finished.store(true, Ordering::Relaxed);
            let _ = watchdog.join();
            // SIGKILL: no flush at exit can run, so only bytes that were flushed have arrived.
            child.kill().expect("kill the program");
            child.wait().expect("wait for the program");
            let _ = fs::remove_file(executable);
            read.unwrap_or_else(|error| panic!("{backend}: the bytes must arrive: {error}"));
            (backend, arrived)
        })
        .collect()
}

/// REQ-STD-0001
#[cfg(unix)]
#[test]
fn a_println_of_a_buffer_reaches_a_pipe_before_the_process_is_killed() {
    let source = "verb main() { erg bytes = Buffer[0]; append(ins bytes, 65); append(ins bytes, 66); println(buffer: abs bytes); loop { } }\n";
    for (backend, arrived) in bytes_that_arrive_before_the_kill("pipe-killed", source, 3) {
        assert_eq!(arrived, b"AB\n", "{backend}");
    }
}

/// REQ-STD-0014
#[cfg(unix)]
#[test]
fn a_print_followed_by_flush_reaches_a_pipe_before_the_process_is_killed() {
    let source = "verb main() { print(string: \"ab\"); print(int: 7); flush(); loop { } }\n";
    for (backend, arrived) in bytes_that_arrive_before_the_kill("flush-killed", source, 3) {
        assert_eq!(arrived, b"ab7", "{backend}");
    }
}
