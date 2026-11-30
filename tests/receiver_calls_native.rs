//! Native execution of the calls `name(self: ROLE x, ...)` that resolve to a
//! role method (ADR-0134). Each program is written in the explicit form and in
//! the method form; both must print the same results on every back end that is
//! built in.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(feature = "llvm")]
const LLVM: Option<&str> = Some("llvm");
#[cfg(not(feature = "llvm"))]
const LLVM: Option<&str> = None;
#[cfg(feature = "cranelift")]
const CRANELIFT: Option<&str> = Some("cranelift");
#[cfg(not(feature = "cranelift"))]
const CRANELIFT: Option<&str> = None;

const BACKENDS_BUILT: usize =
    cfg!(feature = "llvm") as usize + cfg!(feature = "cranelift") as usize;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Builds and runs `source` on every back end that is built in, and returns
/// what the program printed on each, with its exit status.
fn run_on_every_backend(label: &str, source: &str) -> Vec<(String, String, Option<i32>)> {
    let mut results = Vec::new();
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-receiver-calls-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let run = Command::new(&binary).output().expect("run the program");
        results.push((
            backend.to_owned(),
            String::from_utf8_lossy(&run.stdout).into_owned(),
            run.status.code(),
        ));
        let _ = fs::remove_file(input);
        let _ = fs::remove_file(binary);
    }
    results
}

const DECLARATIONS: &str = "struct File { value: Int, } \
role Counter { verb bump(ins self: Self) -> Int; } \
role Reader { verb peek(abs self: File) -> Int; } \
role Eater { verb eat(dat self: File) -> Int; } \
role Writer { verb write(abs self: File) -> Int; } \
perform Counter for File { verb bump(ins self: File) -> Int { self.value = self.value + 1; return self.value; } } \
perform Reader for File { verb peek(abs self: File) -> Int { return self.value + 100; } } \
perform Eater for File { verb eat(dat self: File) -> Int { return self.value + 200; } } \
perform Writer for File { verb write(abs self: File) -> Int { return self.value + 300; } } ";

/// Runs `body` (the text of `main` after `erg file = File { value: 1, };`,
/// with `CALL` where the role method is called) once with the explicit call
/// and once with the method call, on every back end, and checks that both
/// print `expected` and exit with 0.
fn assert_same_as_method_form(
    label: &str,
    helpers: &str,
    body: &str,
    explicit_call: &str,
    method_call: &str,
    expected: &str,
) {
    for (form, call) in [("method", method_call), ("explicit", explicit_call)] {
        let source = format!(
            "{DECLARATIONS}{helpers}verb main() -> Int {{ erg file = File {{ value: 1, }}; {} return 0; }}\n",
            body.replace("CALL", call)
        );
        let results = run_on_every_backend(&format!("{label}-{form}"), &source);
        assert_eq!(results.len(), BACKENDS_BUILT);
        for (backend, printed, status) in results {
            assert_eq!(printed, expected, "{label} ({form} form) on {backend}");
            assert_eq!(status, Some(0), "{label} ({form} form) on {backend}");
        }
    }
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_an_ins_method_of_a_perform_runs_on_every_backend() {
    assert_same_as_method_form(
        "ins",
        "",
        "erg first = CALL; erg second = CALL; print(int: first); print(int: second);",
        "bump(self: ins file)",
        "file.bump()",
        "2\n3\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_an_abs_method_of_a_perform_runs_on_every_backend() {
    assert_same_as_method_form(
        "abs",
        "",
        "abs view = ref file; print(int: CALL);",
        "peek(self: abs view)",
        "view.peek()",
        "101\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_a_dat_method_of_a_perform_runs_on_every_backend() {
    assert_same_as_method_form(
        "dat",
        "",
        "print(int: CALL);",
        "eat(self: dat file)",
        "file.eat()",
        "201\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_through_a_generic_bound_runs_on_every_backend() {
    let helpers = |call: &str| {
        format!("verb generic_bump[T: Counter](ins item: T) -> Int {{ return {call}; }} ")
    };
    for (form, call) in [("method", "item.bump()"), ("explicit", "bump(self: ins item)")] {
        let source = format!(
            "{DECLARATIONS}{}verb main() -> Int {{ erg file = File {{ value: 1, }}; \
             print(int: generic_bump(item: ins file)); print(int: generic_bump(item: ins file)); return 0; }}\n",
            helpers(call)
        );
        for (backend, printed, status) in run_on_every_backend(&format!("generic-{form}"), &source)
        {
            assert_eq!(printed, "2\n3\n", "generic ({form} form) on {backend}");
            assert_eq!(status, Some(0), "generic ({form} form) on {backend}");
        }
    }
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_through_a_dynamic_role_runs_on_every_backend() {
    let helpers =
        |call: &str| format!("verb send(abs writer: dynamic Writer) -> Int {{ return {call}; }} ");
    for (form, call) in [("method", "writer.write()"), ("explicit", "write(self: abs writer)")] {
        let source = format!(
            "{DECLARATIONS}{}verb main() -> Int {{ erg file = File {{ value: 1, }}; \
             print(int: send(writer: ref file)); return 0; }}\n",
            helpers(call)
        );
        for (backend, printed, status) in run_on_every_backend(&format!("dynamic-{form}"), &source)
        {
            assert_eq!(printed, "301\n", "dynamic ({form} form) on {backend}");
            assert_eq!(status, Some(0), "dynamic ({form} form) on {backend}");
        }
    }
}

const ADDER: &str = "struct A { n: Int, } \
role Adder { verb add(abs self: Self, ins total: Int); verb sum(abs self: Self, ins total: Int) -> Int; } \
role DynamicAdder { verb dyn_add(abs self: A, ins total: Int); verb dyn_sum(abs self: A, ins total: Int) -> Int; } \
perform Adder for A { \
verb add(abs self: A, ins total: Int) { total += self.n; } \
verb sum(abs self: A, ins total: Int) -> Int { total += self.n; return self.n + 1; } } \
perform DynamicAdder for A { \
verb dyn_add(abs self: A, ins total: Int) { total += self.n; } \
verb dyn_sum(abs self: A, ins total: Int) -> Int { total += self.n; return self.n + 1; } } ";

/// Runs `ADDER` and `helpers` with a `main` that calls `add_call` as a
/// statement and `sum_call` as a value, each on a counter that starts at 1,
/// and expects the counters (written back) and the sum to print as 6.
fn assert_ins_argument_and_unit_statement(label: &str, helpers: &str, add: &str, sum: &str) {
    let source = format!(
        "{ADDER}{helpers}verb main() -> Int {{ erg a = A {{ n: 5, }}; abs view = ref a; \
         erg first: Int = 1; {add}; print(int: first); \
         erg second: Int = 1; erg result = {sum}; print(int: second); print(int: result); \
         return 0; }}\n"
    );
    let results = run_on_every_backend(label, &source);
    assert_eq!(results.len(), BACKENDS_BUILT);
    for (backend, printed, status) in results {
        assert_eq!(printed, "6\n6\n6\n", "{label} on {backend}");
        assert_eq!(status, Some(0), "{label} on {backend}");
    }
}

/// REQ-TYPE-0012, BUG-0153, BUG-0154
#[test]
fn explicit_call_of_a_performed_method_passes_ins_arguments_by_address() {
    assert_ins_argument_and_unit_statement(
        "static-ins",
        "",
        "add(self: abs view, total: ins first)",
        "sum(self: abs view, total: ins second)",
    );
}

/// REQ-TYPE-0012, BUG-0153, BUG-0154
#[test]
fn explicit_call_through_a_generic_bound_passes_ins_arguments_by_address() {
    assert_ins_argument_and_unit_statement(
        "generic-ins",
        "verb through_add[T: Adder](abs item: T, ins total: Int) { add(self: abs item, total: ins total); } \
         verb through_sum[T: Adder](abs item: T, ins total: Int) -> Int { return sum(self: abs item, total: ins total); } ",
        "through_add(item: abs view, total: ins first)",
        "through_sum(item: abs view, total: ins second)",
    );
}

/// REQ-TYPE-0012, BUG-0153, BUG-0154
#[test]
fn explicit_call_through_a_dynamic_role_passes_ins_arguments_by_address() {
    assert_ins_argument_and_unit_statement(
        "dynamic-ins",
        "verb through_add(abs item: dynamic DynamicAdder, ins total: Int) { dyn_add(self: abs item, total: ins total); } \
         verb through_sum(abs item: dynamic DynamicAdder, ins total: Int) -> Int { return dyn_sum(self: abs item, total: ins total); } ",
        "through_add(item: ref a, total: ins first)",
        "through_sum(item: ref a, total: ins second)",
    );
}
