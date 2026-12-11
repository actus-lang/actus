//! Native execution of the calls on `abs dynamic` role objects (ADR-0017,
//! REQ-CG-0012). A role performed by more than one type is called through the
//! vtable of the concrete type; each program prints the same results on every
//! back end that is built in.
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
            .join(format!("actus-dynamic-dispatch-{label}-{backend}-{}", unique_suffix()));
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

/// Runs `declarations`, the helper verbs made by `helpers` for the spelling of
/// each call that `calls` names, and a `main` with `body`, and checks that it
/// prints `expected` and exits with 0 on every back end.
fn assert_explicit_calls(
    label: &str,
    declarations: &str,
    helpers: impl Fn(&[&str]) -> String,
    calls: [&str; 2],
    (body, expected): (&str, &str),
) {
    let source =
        format!("{declarations}{}verb main() -> Int {{ {body} return 0; }}\n", helpers(&calls));
    let results = run_on_every_backend(label, &source);
    assert_eq!(results.len(), BACKENDS_BUILT);
    for (backend, printed, status) in results {
        assert_eq!(printed, expected, "{label} on {backend}");
        assert_eq!(status, Some(0), "{label} on {backend}");
    }
}

const SPEAKERS: &str = "role Speaker { verb speak(abs self: Self) -> Int; } \
struct A { n: Int, } struct B { n: Int, } struct C { n: Int, } \
perform Speaker for A { verb speak(abs self: A) -> Int { return self.n + 10; } } \
perform Speaker for B { verb speak(abs self: B) -> Int { return self.n + 20; } } \
perform Speaker for C { verb speak(abs self: C) -> Int { return self.n + 30; } } ";

fn say(calls: &[&str]) -> String {
    format!("verb say(abs who: dynamic Speaker) -> Int {{ return {}; }} ", calls[0])
}

const SPEAK: &str = "speak(self: abs who)";

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn a_role_performed_by_two_types_is_called_through_each_vtable() {
    assert_explicit_calls(
        "two",
        SPEAKERS,
        say,
        [SPEAK, SPEAK],
        (
            "erg a = A { n: 1, }; erg b = B { n: 2, }; \
             println(int: say(who: abs a)); println(int: say(who: abs b));",
            "11\n22\n",
        ),
    );
}

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn a_role_performed_by_three_types_is_called_through_each_vtable() {
    assert_explicit_calls(
        "three",
        SPEAKERS,
        say,
        [SPEAK, SPEAK],
        (
            "erg a = A { n: 1, }; erg b = B { n: 2, }; erg c = C { n: 3, }; \
             println(int: say(who: abs c)); println(int: say(who: abs a)); println(int: say(who: abs b));",
            "33\n11\n22\n",
        ),
    );
}

const ADDERS: &str = "role Adder { verb add(abs self: Self, ins total: Int); \
verb sum(abs self: Self, ins total: Int) -> Int; } \
struct A { n: Int, } struct B { n: Int, } \
perform Adder for A { verb add(abs self: A, ins total: Int) { total += self.n; } \
verb sum(abs self: A, ins total: Int) -> Int { total += self.n; return self.n + 1; } } \
perform Adder for B { verb add(abs self: B, ins total: Int) { total += self.n * 2; } \
verb sum(abs self: B, ins total: Int) -> Int { total += self.n * 2; return self.n + 2; } } ";

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn an_ins_scalar_argument_of_a_dynamic_method_is_passed_by_address() {
    assert_explicit_calls(
        "ins",
        ADDERS,
        |calls| {
            format!(
                "verb through_add(abs item: dynamic Adder, ins total: Int) {{ {}; }} \
                 verb through_sum(abs item: dynamic Adder, ins total: Int) -> Int {{ return {}; }} ",
                calls[0], calls[1]
            )
        },
        ["add(self: abs item, total: ins total)", "sum(self: abs item, total: ins total)"],
        (
            "erg a = A { n: 5, }; erg b = B { n: 6, }; \
             erg first: Int = 1; through_add(item: abs a, total: ins first); println(int: first); \
             erg second: Int = 1; through_add(item: abs b, total: ins second); println(int: second); \
             erg third: Int = 1; erg from_a = through_sum(item: abs a, total: ins third); \
             println(int: third); println(int: from_a); \
             erg fourth: Int = 1; erg from_b = through_sum(item: abs b, total: ins fourth); \
             println(int: fourth); println(int: from_b);",
            "6\n13\n6\n6\n13\n8\n",
        ),
    );
}

const TICKERS: &str = "role Ticker { verb tick(abs self: Self); } \
struct A { n: Int, } struct B { n: Int, } \
perform Ticker for A { verb tick(abs self: A) { println(int: self.n + 100); } } \
perform Ticker for B { verb tick(abs self: B) { println(int: self.n + 200); } } ";

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn a_dynamic_method_without_a_result_is_called_as_a_statement() {
    assert_explicit_calls(
        "unit",
        TICKERS,
        |calls| format!("verb poke(abs who: dynamic Ticker) {{ {}; }} ", calls[0]),
        ["tick(self: abs who)", "tick(self: abs who)"],
        (
            "erg a = A { n: 1, }; erg b = B { n: 2, }; \
             poke(who: abs a); poke(who: abs b); poke(who: abs a);",
            "101\n202\n101\n",
        ),
    );
}

const MAKERS: &str = "struct Pair { first: Int, second: Int, } enum Failure { Rejected, } \
role Maker { verb pair(abs self: Self) -> Pair; verb check(abs self: Self) -> Result[Int, Failure]; } \
struct A { n: Int, } struct B { n: Int, } \
perform Maker for A { verb pair(abs self: A) -> Pair { return Pair { first: self.n, second: 1, }; } \
verb check(abs self: A) -> Result[Int, Failure] { return Ok(self.n + 30); } } \
perform Maker for B { verb pair(abs self: B) -> Pair { return Pair { first: self.n, second: 2, }; } \
verb check(abs self: B) -> Result[Int, Failure] { return Err(Failure.Rejected); } } ";

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn a_dynamic_method_returns_a_struct_and_a_result() {
    assert_explicit_calls(
        "results",
        MAKERS,
        |calls| {
            format!(
                "verb show(abs who: dynamic Maker) {{ erg made = {}; println(int: made.first); \
                 println(int: made.second); erg checked = {}; \
                 println(int: case dat checked {{ Result.Ok(value) => value, Result.Err(_) => 0 - 1, }}); }} ",
                calls[0], calls[1]
            )
        },
        ["pair(self: abs who)", "check(self: abs who)"],
        (
            "erg a = A { n: 5, }; erg b = B { n: 6, }; show(who: abs a); show(who: abs b);",
            "5\n1\n35\n6\n2\n-1\n",
        ),
    );
}

/// REQ-CG-0012, REQ-CG-0013, REQ-TYPE-0013, BUG-0156, REQ-OWN-0089
#[test]
fn a_dynamic_object_is_passed_on_to_another_verb_that_takes_one() {
    // The view is a participant and writes its role (ADR-0151).
    for (form, pass) in [("abs", "who: abs who")] {
        let helpers = format!(
            "verb inner(abs who: dynamic Speaker) -> Int {{ return speak(self: abs who); }} \
             verb outer(abs who: dynamic Speaker) -> Int {{ return inner({pass}) + 1000; }} "
        );
        let source = format!(
            "{SPEAKERS}{helpers}verb main() -> Int {{ erg a = A {{ n: 1, }}; erg b = B {{ n: 2, }}; \
             println(int: outer(who: abs a)); println(int: outer(who: abs b)); return 0; }}\n"
        );
        let results = run_on_every_backend(&format!("passed-on-{form}"), &source);
        assert_eq!(results.len(), BACKENDS_BUILT);
        for (backend, printed, status) in results {
            assert_eq!(printed, "1011\n1022\n", "passed on ({form}) on {backend}");
            assert_eq!(status, Some(0), "passed on ({form}) on {backend}");
        }
    }
}

/// REQ-CG-0012, REQ-CG-0013, BUG-0156
#[test]
fn a_dynamic_object_is_built_from_a_field_of_a_struct() {
    assert_explicit_calls(
        "field",
        &format!("{SPEAKERS}struct Holder {{ first: A, second: B, }} "),
        say,
        [SPEAK, SPEAK],
        (
            "erg holder = Holder { first: A { n: 3, }, second: B { n: 4, }, }; \
             println(int: say(who: abs holder.second)); println(int: say(who: abs holder.first));",
            "24\n13\n",
        ),
    );
}

/// A method that a dynamic object takes no part in, one that changes its receiver, says nothing
/// about the object.
/// REQ-CG-0012
#[test]
fn a_role_with_a_method_that_changes_its_receiver_is_dynamic() {
    assert_explicit_calls(
        "changes",
        "role Shape { verb area(abs self: Self) -> Int; verb grow(ins self: Self, erg n: Int); } \
         struct Small { n: Int, } struct Wide { n: Int, b: Array[Int, 40], } \
         perform Shape for Small { verb area(abs self: Small) -> Int { return self.n; } \
         verb grow(ins self: Small, erg n: Int) { self.n += n; } } \
         perform Shape for Wide { verb area(abs self: Wide) -> Int { return self.n * 100; } \
         verb grow(ins self: Wide, erg n: Int) { self.n += n; } } ",
        |calls| format!("verb tell(abs shape: dynamic Shape) -> Int {{ return {}; }} ", calls[0]),
        ["area(self: abs shape)", "area(self: abs shape)"],
        (
            "erg a = Small { n: 3, }; erg b = Wide { n: 4, b: Array[Int, 40](), }; \
             grow(self: ins a, n: 1); grow(self: ins b, n: 2); \
             println(int: tell(shape: abs a)); println(int: tell(shape: abs b));",
            "4\n600\n",
        ),
    );
}

/// A verb that takes an object which no program makes is built all the same: of a role that nothing
/// performs, or that scalars alone perform.
/// REQ-CG-0012, REQ-TYPE-0049
#[test]
fn a_verb_takes_an_object_that_no_program_makes() {
    assert_explicit_calls(
        "unperformed",
        "role Quiet { verb hush(abs self: Self) -> Int; } \
         role Count { verb count(abs self: Self, erg k: Int) -> Int; } \
         struct Row { n: Int, } \
         perform Count for u8 { verb count(abs self: u8, erg k: Int) -> Int { return self as Int + k; } } \
         verb still(abs quiet: dynamic Quiet, dat row: Row) -> Int { return hush(self: abs quiet) + row.n; } ",
        |calls| format!("verb tell(abs of: dynamic Count) -> Int {{ return {}; }} ", calls[0]),
        ["count(self: abs of, k: 1)", "count(self: abs of, k: 1)"],
        ("println(int: count(self: 4u8, k: 3));", "7\n"),
    );
}
