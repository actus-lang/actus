//! Native execution of the calls `name(self: ROLE x, ...)` that resolve to a
//! role method (ADR-0134). Each program prints the same results on every back
//! end that is built in.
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
role Reader { verb peek(abs self: Self) -> Int; } \
role Eater { verb eat(dat self: Self) -> Int; } \
role Writer { verb write(abs self: Self) -> Int; } \
perform Counter for File { verb bump(ins self: File) -> Int { self.value = self.value + 1; return self.value; } } \
perform Reader for File { verb peek(abs self: File) -> Int { return self.value + 100; } } \
perform Eater for File { verb eat(dat self: File) -> Int { return self.value + 200; } } \
perform Writer for File { verb write(abs self: File) -> Int { return self.value + 300; } } ";

/// Runs `body` (the text of `main` after `erg file = File { value: 1, };`,
/// with `CALL` where the role method is called) with the explicit call, on
/// every back end, and checks that it prints `expected` and exits with 0.
fn assert_explicit_call(label: &str, helpers: &str, body: &str, call: &str, expected: &str) {
    let source = format!(
        "{DECLARATIONS}{helpers}verb main() -> Int {{ erg file = File {{ value: 1, }}; {} return 0; }}\n",
        body.replace("CALL", call)
    );
    let results = run_on_every_backend(label, &source);
    assert_eq!(results.len(), BACKENDS_BUILT);
    for (backend, printed, status) in results {
        assert_eq!(printed, expected, "{label} on {backend}");
        assert_eq!(status, Some(0), "{label} on {backend}");
    }
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_an_ins_method_of_a_perform_runs_on_every_backend() {
    assert_explicit_call(
        "ins",
        "",
        "erg first = CALL; erg second = CALL; println(int: first); println(int: second);",
        "bump(self: ins file)",
        "2\n3\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_an_abs_method_of_a_perform_runs_on_every_backend() {
    assert_explicit_call(
        "abs",
        "",
        "abs view = ref file; println(int: CALL);",
        "peek(self: abs view)",
        "101\n",
    );
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_of_a_dat_method_of_a_perform_runs_on_every_backend() {
    assert_explicit_call("dat", "", "println(int: CALL);", "eat(self: dat file)", "201\n");
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_through_a_generic_bound_runs_on_every_backend() {
    let helpers = |call: &str| {
        format!("verb generic_bump[T: Counter](ins item: T) -> Int {{ return {call}; }} ")
    };
    let source = format!(
        "{DECLARATIONS}{}verb main() -> Int {{ erg file = File {{ value: 1, }}; \
         println(int: generic_bump(item: ins file)); println(int: generic_bump(item: ins file)); return 0; }}\n",
        helpers("bump(self: ins item)")
    );
    for (backend, printed, status) in run_on_every_backend("generic", &source) {
        assert_eq!(printed, "2\n3\n", "generic on {backend}");
        assert_eq!(status, Some(0), "generic on {backend}");
    }
}

/// REQ-TYPE-0012
#[test]
fn explicit_call_through_a_dynamic_role_runs_on_every_backend() {
    let helpers =
        |call: &str| format!("verb send(abs writer: dynamic Writer) -> Int {{ return {call}; }} ");
    let source = format!(
        "{DECLARATIONS}{}verb main() -> Int {{ erg file = File {{ value: 1, }}; \
         println(int: send(writer: ref file)); return 0; }}\n",
        helpers("write(self: abs writer)")
    );
    for (backend, printed, status) in run_on_every_backend("dynamic", &source) {
        assert_eq!(printed, "301\n", "dynamic on {backend}");
        assert_eq!(status, Some(0), "dynamic on {backend}");
    }
}

const ADDER: &str = "struct A { n: Int, } \
role Adder { verb add(abs self: Self, ins total: Int); verb sum(abs self: Self, ins total: Int) -> Int; } \
role DynamicAdder { verb dyn_add(abs self: Self, ins total: Int); verb dyn_sum(abs self: Self, ins total: Int) -> Int; } \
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
         erg first: Int = 1; {add}; println(int: first); \
         erg second: Int = 1; erg result = {sum}; println(int: second); println(int: result); \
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

const TWO: &str = "struct C { n: Int, } \
role Pairer { verb two(ins self: Self, erg a: Int, erg b: Int) -> Int; } \
perform Pairer for C { verb two(ins self: C, erg a: Int, erg b: Int) -> Int { return a * 100 + b + self.n; } } ";

/// BUG-0165, REQ-TYPE-0012
#[test]
fn named_arguments_of_a_performed_method_follow_the_signature_order_on_every_backend() {
    let source = format!(
        "{TWO}verb main() -> Int {{ erg c = C {{ n: 1, }}; println(int: two(self: ins c, b: 2, a: 3)); return 0; }}\n"
    );
    let results = run_on_every_backend("named-order", &source);
    assert_eq!(results.len(), BACKENDS_BUILT);
    for (backend, printed, status) in results {
        assert_eq!(printed, "303\n", "on {backend}");
        assert_eq!(status, Some(0), "on {backend}");
    }
}

/// A performed method calls the verb that has its name.
///
/// REQ-TYPE-0012, REQ-MOD-0026
#[test]
fn a_method_calls_the_verb_of_its_name() {
    let source = "role Counter { verb bump(abs self: Self) -> Int; } struct File { value: Int, }
verb bump(erg by: Int) -> Int { return by * 2; }
perform Counter for File { verb bump(abs self: File) -> Int { return bump(by: self.value) + 1; } }
verb main() -> Int { erg file = File { value: 4, }; println(int: bump(self: abs file)); println(int: bump(by: 5)); return 0; }
";
    for (backend, printed, status) in run_on_every_backend("verb-of-its-name", source) {
        assert_eq!(printed, "9\n10\n", "on {backend}");
        assert_eq!(status, Some(0), "on {backend}");
    }
}

/// A type argument that is written with `abs` says how the participant is held and not what it is:
/// the bound of the parameter gives the method that the type performs, at any depth.
///
/// REQ-TYPE-0012
/// GitHub issue #372
#[test]
fn a_bound_is_found_for_a_type_argument_written_as_a_view() {
    let source = "role See { verb seen(abs self: Self) -> Int; } struct Page { b: Buffer, n: Int, } \
perform See for Page { verb seen(abs self: Page) -> Int { return self.n; } } \
perform See for Buffer { verb seen(abs self: Buffer) -> Int { return buffer_length(buffer: abs self); } } \
struct Hold[T] { abs v: T, } verb show[T: See](abs v: T) -> Int { return seen(self: abs v); } \
verb deep[T: See](abs v: T) -> Int { return show[T](v: abs v) * 10 + show(v: abs v); } \
verb kept[T: See](abs v: T) -> Int { erg h = Hold[T] { v: v, }; return seen(self: abs h.v); } \
verb main() -> Int { erg p = Page { b: Buffer[4], n: 3, }; \
println(int: show[abs Page](v: abs p)); println(int: deep[abs Page](v: abs p)); \
println(int: kept[abs Page](v: abs p)); println(int: show[abs Buffer](v: abs p.b)); return 0; }";
    let results = run_on_every_backend("bound-view", source);
    assert_eq!(results.len(), BACKENDS_BUILT);
    for (backend, printed, status) in results {
        assert_eq!(printed, "3\n33\n3\n4\n", "on {backend}");
        assert_eq!(status, Some(0), "on {backend}");
    }
}
