//! A binding that the body of a loop assigns keeps, after the loop, the value of the last
//! iteration that ran, whatever its type (ADR-0052, REQ-CG-0023). Only booleans, integers,
//! structs and pointers were carried around a loop: a `Result`, an `Option`, a declared enum and
//! a float kept the value they had before it, on every loop form and on both back ends (bug
//! #234). An aggregate or an enum is the address of its bytes, and the storage an instruction
//! writes is the same on every iteration, so a value the previous iteration built was
//! overwritten by the next one before the assignment released it: the new value was released
//! and the old one leaked. Each program prints what it reads after the loop, on every back end
//! that is built in, natively and under valgrind when it is installed, so a wrong value, a read
//! of freed or uninitialised memory, a leak and a double release all fail.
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

/// A number no other call in this test process has used, so tests that run in parallel never
/// share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn valgrind_installed() -> bool {
    Command::new("valgrind").arg("--version").output().is_ok_and(|output| output.status.success())
}

/// Builds `source` on every back end that is built in, runs it and checks that it prints
/// `expected` and exits with 0. When valgrind is installed the program runs under it as well,
/// which exits with 99 on a definite leak or an invalid or uninitialised access; without it the
/// test says that the valgrind run did not happen.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    let valgrind = valgrind_installed();
    if !valgrind {
        eprintln!("NOT RUN under valgrind: valgrind is not installed");
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-loop-carried-{label}-{backend}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        assert!(
            build.status.success(),
            "{label} on {backend}: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        let native = Command::new(&binary).output().expect("run the program");
        assert_eq!(String::from_utf8_lossy(&native.stdout), expected, "{label} on {backend}");
        assert_eq!(native.status.code(), Some(0), "{label} on {backend}");
        if valgrind {
            assert_valgrind_clean(label, backend, &binary, expected);
        }
        let _ = fs::remove_file(&binary);
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

fn assert_valgrind_clean(label: &str, backend: &str, binary: &std::path::Path, expected: &str) {
    let output = Command::new("valgrind")
        .args([
            "--error-exitcode=99",
            "--leak-check=full",
            "--errors-for-leak-kinds=definite",
            "--track-origins=yes",
        ])
        .arg(binary)
        .output()
        .expect("start valgrind");
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "{label} on {backend}");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{label} on {backend}: valgrind reports an error: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// `show(r)` prints the payload of an `Ok`, or 100 plus the payload of an `Err`.
const SHOW: &str = "verb show(dat r: Result[i64, Int]) { \
     println(int: case r { Result.Ok(n) => n as Int, Result.Err(e) => 100 + e, }); }\n";

/// A program whose `main` declares `x: Result[i64, Int] = Ok(0)`, runs `BODY` and shows `x`.
fn result_program(body: &str) -> String {
    format!(
        "{SHOW}verb main() -> Int {{ erg x: Result[i64, Int] = Ok(0); {body} \
         show(r: dat x); return 0; }}\n"
    )
}

/// A `Result` assigned in a loop reaches the code after it on every loop form and every exit:
/// a `break`, the condition of a range, a `continue` followed by a later exit, and the exit of
/// an inner loop nested in an outer one.
///
/// REQ-CG-0023, BUG-0234
#[test]
fn a_result_assigned_in_a_loop_reaches_its_exit_on_every_loop_form() {
    for (label, body, expected) in [
        ("loop-break", "loop { x = Ok(3); break; }", "3\n"),
        ("repeat", "repeat erg i in 0 .. 3 { x = Ok(i as i64); }", "2\n"),
        ("for-range", "for erg i in 0 .. 3 { x = Ok(i as i64); }", "2\n"),
        (
            "for-array",
            "erg a: Array[Int, 4] = Array[Int, 4](); for erg i: u32 in a { x = Ok(i as i64); }",
            "3\n",
        ),
        (
            "continue-then-break",
            "erg n: Int = 0; loop { n += 1; if n < 3 { x = Ok(n as i64); continue; } break; }",
            "2\n",
        ),
        (
            "range-continue",
            "for erg i in 0 .. 5 { if i > 2 { continue; } x = Ok(i as i64); }",
            "2\n",
        ),
        ("range-break", "for erg i in 0 .. 10 { x = Ok(i as i64); if i == 4 { break; } }", "4\n"),
        ("nested-loop", "loop { loop { x = Ok(3); break; } break; }", "3\n"),
        (
            "nested-range",
            "for erg i in 0 .. 3 { for erg j in 0 .. 2 { if i == 1 { x = Ok((i * 10 + j) as i64); } } }",
            "11\n",
        ),
    ] {
        assert_clean_run(label, &result_program(body), expected);
    }
}

/// Every kind of value assigned in a loop reaches the code after it: an `Option`, a declared
/// enum with and without payloads, a whole struct, an array, a float, a `Result` built by its
/// explicit constructor, by an `if` value or by a `case` value, and a value of a generic type.
///
/// REQ-CG-0023, BUG-0234
#[test]
fn every_kind_of_value_assigned_in_a_loop_reaches_its_exit() {
    for (label, source, expected) in [
        (
            "option",
            "verb main() -> Int { erg o: Option[Int] = Option[Int].None; \
             loop { o = Option[Int].Some(3); break; } \
             println(int: case o { Option.Some(n) => n, Option.None => 0, }); return 0; }\n"
                .to_owned(),
            "3\n",
        ),
        (
            "enum-payload",
            "enum Shape { Circle(Int), Square(Int), Empty, }\n\
             verb main() -> Int { erg s: Shape = Shape.Empty; loop { s = Shape.Square(4); break; } \
             println(int: case s { Shape.Circle(n) => n, Shape.Square(n) => 10 + n, \
             Shape.Empty => 0, }); return 0; }\n"
                .to_owned(),
            "14\n",
        ),
        (
            "enum-plain",
            "enum Level { Low, High, }\n\
             verb main() -> Int { erg s: Level = Level.Low; loop { s = Level.High; break; } \
             println(int: case s { Level.Low => 1, Level.High => 2, }); return 0; }\n"
                .to_owned(),
            "2\n",
        ),
        (
            "struct",
            "struct P { a: Int, b: Int, }\n\
             verb main() -> Int { erg p = P { a: 1, b: 2, }; \
             loop { p = P { a: 3, b: 4, }; break; } println(int: p.a * 10 + p.b); return 0; }\n"
                .to_owned(),
            "34\n",
        ),
        (
            "array",
            "verb main() -> Int { erg a: Array[Int, 3] = Array[Int, 3](); \
             loop { erg b: Array[Int, 3] = Array[Int, 3](); b[1] = 7; a = b; break; } \
             println(int: a[1]); return 0; }\n"
                .to_owned(),
            "7\n",
        ),
        (
            "float",
            "verb main() -> Int { erg f: f64 = 0.0; loop { f = 3.5; break; } \
             println(int: if f > 3.0 { 1 } else { 0 }); return 0; }\n"
                .to_owned(),
            "1\n",
        ),
        ("explicit", result_program("loop { x = Result[i64, Int].Ok(3); break; }"), "3\n"),
        (
            "if-value",
            result_program("erg c = true; loop { x = if c { Ok(3) } else { Err(2) }; break; }"),
            "3\n",
        ),
        (
            "case-value",
            result_program(
                "erg c = true; loop { x = case c { true => Ok(3), false => Err(2), }; break; }",
            ),
            "3\n",
        ),
        (
            "generic",
            format!(
                "{SHOW}verb last[T](dat a: T, dat b: T) -> T {{ erg x: T = a; \
                 loop {{ x = b; break; }} return x; }}\n\
                 verb main() -> Int {{ show(r: dat last(a: dat Result[i64, Int].Ok(1), \
                 b: dat Result[i64, Int].Ok(2))); return 0; }}\n"
            ),
            "2\n",
        ),
    ] {
        assert_clean_run(label, &source, expected);
    }
}

/// A value carried into the next iteration is not overwritten when the instruction that built
/// it runs again: one owner takes another's value before that one is assigned again, two owners
/// swap their values, and an owner is rebuilt from its own value.
///
/// REQ-CG-0023, BUG-0234
#[test]
fn a_carried_value_survives_the_next_iteration() {
    for (label, body, expected) in [
        (
            "shift",
            "erg y: Result[i64, Int] = Ok(0); \
             repeat erg i in 1 .. 4 { y = x; x = Ok(i as i64); } show(r: dat y);",
            "2\n3\n",
        ),
        (
            "swap",
            "erg y: Result[i64, Int] = Err(2); x = Ok(1); \
             repeat erg i in 0 .. 3 { erg t = x; x = y; y = t; } show(r: dat y);",
            "1\n102\n",
        ),
        (
            "rebuild",
            "repeat erg i in 0 .. 5 { \
             x = case x { Result.Ok(n) => Ok(n + (i as i64)), Result.Err(e) => Err(e), }; }",
            "10\n",
        ),
    ] {
        assert_clean_run(label, &result_program(body), expected);
    }
}

/// `T` reports its release by printing its id.
const TRACKER: &str = "struct T { id: Int, } \
     perform Drop for T { verb drop(ins self: T) { println(int: self.id); } }\n\
     verb make(erg id: Int) -> T { return T { id: id, }; }\n";

/// The value that an assignment in a loop replaces is released exactly once, before the next
/// iteration, and the value of the last iteration survives the loop and is released at the end
/// of its scope: a tracked value in an `Option`, a `Result`, a declared enum and a struct
/// returned by a verb.
///
/// REQ-CG-0023, REQ-CLEAN-0004, REQ-CLEAN-0035, BUG-0234
#[test]
fn the_value_an_assignment_in_a_loop_replaces_is_released_once() {
    for (label, body, expected) in [
        (
            "option",
            "erg o: Option[T] = Option[T].Some(make(id: 1)); \
             repeat erg i in 0 .. 3 { o = Option[T].Some(make(id: 10 + i)); }",
            "1\n10\n11\n99\n12\n",
        ),
        (
            "result",
            "erg o: Result[T, Int] = Ok(make(id: 1)); erg n: Int = 0; \
             loop { n += 1; if n > 3 { break; } o = Ok(make(id: 10 + n)); }",
            "1\n11\n12\n99\n13\n",
        ),
        (
            "enum",
            "erg o: Slot = Slot.Full(make(id: 1)); \
             for erg i in 0 .. 2 { o = Slot.Full(make(id: 20 + i)); }",
            "1\n20\n99\n21\n",
        ),
        (
            "struct-call",
            "erg o = make(id: 1); repeat erg i in 0 .. 3 { o = make(id: 10 + i); }",
            "1\n10\n11\n99\n12\n",
        ),
    ] {
        let source = format!(
            "{TRACKER}enum Slot {{ Full(T), Empty, }}\n\
             verb main() -> Int {{ {body} println(int: 99); return 0; }}\n"
        );
        assert_clean_run(label, &source, expected);
    }
}

/// A value that owns a buffer and is assigned on every iteration releases each replaced buffer
/// once and keeps the last one: a `Result`, an `Option` and a struct that hold a `Buffer`, and
/// an `Option[Buffer]` handed from one owner to another.
///
/// REQ-CG-0023, REQ-CLEAN-0004, REQ-CLEAN-0035, BUG-0234
#[test]
fn a_buffer_assigned_in_a_loop_is_released_once_and_the_last_one_survives() {
    for (label, body, expected) in [
        (
            "result",
            "erg x: Result[Buffer, Int] = Ok(Buffer[1]); \
             repeat erg i in 2 .. 5 { x = Ok(Buffer[i]); } \
             println(int: case x { Result.Ok(b) => buffer_length(buffer: abs b), \
             Result.Err(e) => e, });",
            "4\n",
        ),
        (
            "option",
            "erg x: Option[Buffer] = Option[Buffer].Some(Buffer[1]); \
             repeat erg i in 2 .. 5 { x = Option[Buffer].Some(Buffer[i]); } \
             println(int: case x { Option.Some(b) => buffer_length(buffer: abs b), \
             Option.None => 0, });",
            "4\n",
        ),
        (
            "struct",
            "erg h = H { b: Buffer[1], n: 1, }; \
             repeat erg i in 2 .. 5 { h = H { b: Buffer[i], n: i, }; } \
             println(int: buffer_length(buffer: abs h.b) * 10 + h.n);",
            "44\n",
        ),
        (
            "option-shift",
            "erg x: Option[Buffer] = Option[Buffer].Some(Buffer[1]); \
             erg y: Option[Buffer] = Option[Buffer].None; \
             repeat erg i in 2 .. 5 { y = x; x = Option[Buffer].Some(Buffer[i]); } \
             println(int: case x { Option.Some(b) => buffer_length(buffer: abs b), \
             Option.None => 0, }); \
             println(int: case y { Option.Some(b) => buffer_length(buffer: abs b), \
             Option.None => 0, });",
            "4\n3\n",
        ),
    ] {
        let source = format!(
            "struct H {{ b: Buffer, n: Int, }}\nverb main() -> Int {{ {body} return 0; }}\n"
        );
        assert_clean_run(label, &source, expected);
    }
}

/// Prints the field `h.r` the way `show` prints a `Result`, without moving it out of `h`.
const SHOW_FIELD: &str =
    "println(int: case h.r { Result.Ok(n) => n as Int, Result.Err(e) => 100 + e, });";

/// An assignment in a loop through a field of an owner, to an `ins` parameter, through a field
/// of an `ins` parameter, and a verb that receives the owner as `ins` on every iteration all
/// write the storage the caller sees after the loop. An `ins` parameter is not copied into the
/// loop's own storage, so the body reads back what it wrote there in the same iteration.
///
/// REQ-CG-0023, BUG-0234
#[test]
fn an_assignment_through_a_place_in_a_loop_reaches_the_caller() {
    for (label, source, expected) in [
        (
            "field",
            format!(
                "{SHOW}struct H {{ r: Result[i64, Int], n: Int, }}\n\
                 verb main() -> Int {{ erg h = H {{ r: Ok(0), n: 1, }}; \
                 loop {{ h.r = Ok(3); break; }} {SHOW_FIELD} return 0; }}\n"
            ),
            "3\n",
        ),
        (
            "ins-parameter",
            format!(
                "{SHOW}verb set(ins r: Result[i64, Int]) {{ \
                 repeat erg i in 0 .. 3 {{ r = Ok(i as i64); }} }}\n\
                 verb main() -> Int {{ erg x: Result[i64, Int] = Ok(9); set(r: ins x); \
                 show(r: dat x); return 0; }}\n"
            ),
            "2\n",
        ),
        (
            "ins-parameter-read",
            format!(
                "{SHOW}verb set(ins r: Result[i64, Int]) -> Int {{ erg total: Int = 0; \
                 repeat erg i in 1 .. 4 {{ r = Ok(i as i64); \
                 total += case r {{ Result.Ok(n) => n as Int, Result.Err(e) => e, }}; }} \
                 return total; }}\n\
                 verb main() -> Int {{ erg x: Result[i64, Int] = Ok(0); \
                 println(int: set(r: ins x)); show(r: dat x); return 0; }}\n"
            ),
            "6\n3\n",
        ),
        (
            "ins-field",
            format!(
                "{SHOW}struct H {{ r: Result[i64, Int], n: Int, }}\n\
                 verb set(ins h: H) {{ repeat erg i in 0 .. 3 {{ h.r = Ok(i as i64); h.n = i; }} }}\n\
                 verb main() -> Int {{ erg h = H {{ r: Ok(0), n: 0, }}; set(h: ins h); \
                 println(int: h.n); {SHOW_FIELD} return 0; }}\n"
            ),
            "2\n2\n",
        ),
        (
            "ins-argument",
            format!(
                "{SHOW}verb bump(ins r: Result[i64, Int]) {{ \
                 r = case r {{ Result.Ok(n) => Ok(n + 1), Result.Err(e) => Err(e), }}; }}\n\
                 verb main() -> Int {{ erg x: Result[i64, Int] = Ok(0); \
                 repeat erg i in 0 .. 3 {{ bump(r: ins x); }} show(r: dat x); return 0; }}\n"
            ),
            "3\n",
        ),
    ] {
        assert_clean_run(label, &source, expected);
    }
}

/// Inside a loop, an `if` statement in an arm of a conditional value binds only the names that it
/// writes anew, so the conditional value, which carries the names that its own arms write, never
/// loses one. The program did not build.
///
/// GitHub issue #302.
/// REQ-CG-0010
#[test]
fn an_if_in_an_arm_of_a_conditional_value_in_a_loop_binds_what_it_writes() {
    for (label, value, expected) in [
        (
            "if",
            "if k == 2 { 5 } else { if k == 3 { println(int: 8); } 6 }",
            "2\n5\n2\n8\n6\n2\n6\n2\n",
        ),
        (
            "case",
            "case k { 2 => 5, _ => { if k == 3 { println(int: 8); } 6; }, }",
            "2\n5\n2\n8\n6\n2\n6\n2\n",
        ),
        (
            "written",
            "case k { 2 => 5, _ => { if k == 3 { m = m + 10; } m; }, }",
            "2\n5\n2\n11\n2\n11\n2\n",
        ),
    ] {
        let source = format!(
            "verb main() -> Int {{ erg k: Int = 1; erg n: Int = 1; erg m: Int = 1; loop {{ \
             if k == 1 {{ n = 2; }} else {{ erg x: Int = {value}; println(int: x); \
             }} println(int: n); k = k + 1; if k > 4 {{ break; }} }} return 0; }}\n"
        );
        assert_clean_run(&format!("arm-{label}"), &source, expected);
    }
}
