//! A field read of a value that no binding holds (`wrap(b: dat buf).n`, `W { b: buf, n: 3, }.n`)
//! moves what the call or the literal receives, and the temporary is released once, right after
//! the read (ADR-0125, REQ-CLEAN-0040). Before bug #252 was fixed the object of the read was never
//! analysed: the source stayed usable after the call had handed it into the temporary, which was
//! then released while the source was read and released again, and a literal temporary was never
//! released. Each program prints what it reads, on every back end that is built in, natively and
//! under valgrind when it is installed.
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
            .join(format!("actus-field-read-temporary-{label}-{backend}-{}", unique_suffix()));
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

/// The declarations of the programs: a value with a drop contract that prints its value, a
/// holder of it and of a `Buffer`, and verbs that build a holder from what they receive.
const TYPES: &str = "struct C { value: Int, }\n\
     perform Drop for C { verb drop(ins self: C) { println(int: self.value); } }\n\
     struct W { erg c: C, n: Int, }\n\
     struct B { erg b: Buffer, n: Int, }\n\
     verb wrap(dat c: C) -> W { return W { c: c, n: 3, }; }\n\
     verb hold(dat b: Buffer) -> B { erg n = buffer_length(buffer: abs b); return B { b: b, n: n, }; }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// The temporary of a field read is released once, after the read and before the next statement:
/// the drop contract of the value it holds runs exactly once, before the value read is printed.
///
/// REQ-CLEAN-0040, REQ-CLEAN-0041, REQ-COPY-0002, BUG-0252
#[test]
fn the_temporary_of_a_field_read_is_released_once_after_the_read() {
    for (label, body, expected) in [
        ("literal", "erg n = W { c: C { value: 7, }, n: 3, }.n; println(int: n);", "7\n3\n"),
        ("call", "erg n = wrap(c: dat C { value: 8, }).n; println(int: n);", "8\n3\n"),
        (
            "moved source",
            "erg c = C { value: 9, }; erg n = W { c: c, n: 4, }.n; println(int: n);",
            "9\n4\n",
        ),
        (
            "buffer",
            "erg buf = Buffer[4]; erg n = hold(b: dat buf).n; \
             erg m = B { b: Buffer[2], n: 5, }.n; println(int: n + m);",
            "9\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// A temporary that control never reaches is not released: every arm of the condition in its
/// argument leaves the verb, whatever reads the value or drops it. A read whose value nobody takes
/// still releases the temporary once, for a generic struct too.
///
/// REQ-CLEAN-0040, REQ-CLEAN-0041
#[test]
fn a_temporary_that_control_leaves_is_not_released() {
    let made = "make(n: if c { return 1; } else { return 2; })";
    let source = format!(
        "struct G[T] {{ v: T, erg b: Buffer, }} struct A {{ v: Array[Int, 2], x: Int, erg b: Buffer, }} \
         verb opened() -> G[Int] {{ return G[Int] {{ v: 3, b: Buffer[40], }}; }} \
         verb make(erg n: Int) -> A {{ return A {{ v: Array[Int, 2](), x: n, b: Buffer[40], }}; }} \
         verb element(erg c: Bool) -> Int {{ {made}.v[0]; return 3; }} \
         verb bound(erg c: Bool) -> Int {{ erg z = {made}.x; return z; }} \
         verb dropped(erg c: Bool) -> Int {{ {made}; return 3; }} \
         verb handed(erg c: Bool) -> Int {{ return {made}.x; }} \
         verb main() -> Int {{ opened().v; println(int: element(c: true)); \
             println(int: bound(c: false)); println(int: dropped(c: true)); \
             println(int: handed(c: false)); println(int: make(n: 5).x); return 0; }}"
    );
    assert_clean_run("left-temporary", &source, "1\n2\n1\n2\n5\n");
}

/// The holder of a view that a number is read through ends after the read, before the next
/// statement, so its source is changed and released while the number is kept.
///
/// REQ-VIEW-0099, REQ-CLEAN-0040
/// GitHub issue #369
#[test]
fn a_source_changes_after_a_number_was_read_through_its_view() {
    let source = format!(
        "{TYPES}struct Seen {{ abs b: Buffer, erg c: C, }}\n\
         verb see(abs b: Buffer) -> Seen {{ return Seen {{ b: b, c: C {{ value: 1, }}, }}; }}\n\
         verb main() -> Int {{ erg data = Buffer[2]; data[0] = 4u8; \
             erg n = see(b: abs data).b[0]; data[0] = 9u8; println(int: n); \
             erg m = Seen {{ b: data, c: C {{ value: 2, }}, }}.b[0]; drop(data); println(int: m); \
             return 0; }}\n"
    );
    assert_clean_run("viewed-number", &source, "1\n4\n2\n9\n");
}

/// An owner is taken out of a temporary: the rest of it ends after the read, with a contract that
/// reads what it observes, and before a later argument changes that. The owner stays.
///
/// REQ-VIEW-0123, REQ-CLEAN-0090
/// GitHub issue #380
#[test]
fn a_source_changes_after_an_owner_left_the_temporary() {
    let source = format!(
        "{TYPES}struct Guard {{ abs b: Buffer, }}\n\
         perform Drop for Guard {{ verb drop(ins self: Guard) {{ println(value: self.b[0]); }} }}\n\
         struct Seen {{ abs c: C, erg note: Buffer, }}\n\
         struct Rest {{ erg guard: Guard, erg own: Buffer, erg seen: Seen, }}\n\
         verb rest(abs b: Buffer, abs c: C) -> Rest {{ return Rest {{ guard: Guard {{ b: b, }}, \
             own: Buffer[3], seen: Seen {{ c: c, note: Buffer[5], }}, }}; }}\n\
         verb seen(abs c: C) -> Seen {{ erg local = Buffer[1]; \
             return rest(b: abs local, c: abs c).seen; }}\n\
         verb end(dat b: Buffer) -> Int {{ return buffer_length(buffer: abs b); }}\n\
         verb two(dat b: Buffer, erg n: Int) -> Int {{ return n + buffer_length(buffer: abs b); }}\n\
         verb main() -> Int {{ erg data = Buffer[2]; data[0] = 4u8; erg c = C {{ value: 7, }}; \
             erg own = rest(b: abs data, c: abs c).own; data[0] = 9u8; \
             own = rest(b: abs data, c: abs c).seen.note; data = Buffer[6]; \
             println(int: buffer_length(buffer: abs own)); \
             erg kept = seen(c: abs c); \
             println(int: two(b: dat rest(b: abs data, c: abs c).own, n: end(b: dat data))); \
             println(int: kept.c.value); return 0; }}\n"
    );
    assert_clean_run("owner-out-of-a-temporary", &source, "4\n9\n5\n0\n0\n9\n7\n7\n");
}

/// The owner that a role method gives moves into the callee, which releases it once; the field of
/// one that a guard makes is read before the guard releases it. The receiver is only observed.
///
/// REQ-OWN-0038, REQ-OWN-0039, REQ-OWN-0011
/// GitHub issue #370
#[test]
fn the_result_of_a_role_method_is_released_once() {
    let source = "struct Tracker { id: Int, erg bytes: Buffer, } \
         perform Drop for Tracker { verb drop(ins self: Tracker) { println(int: self.id); } } \
         role Renew { verb renew(abs self: Self) -> Tracker; } perform Renew for Tracker { \
         verb renew(abs self: Tracker) -> Tracker { return Tracker { id: self.id + 1, bytes: Buffer[4], }; } } \
         verb sink(dat t: Tracker) -> Int { println(int: 70); return t.id; } \
         verb keep(erg t: Tracker) { println(int: 80); } \
         verb main() -> Int { erg first = Tracker { id: 1, bytes: Buffer[4], }; \
         erg given = sink(t: dat renew(self: abs first)); \
         keep(t: erg renew(self: abs renew(self: abs first))); \
         erg read = case given { 2 if renew(self: abs first).id == 3 => 90, \
         2 if sink(t: dat renew(self: abs first)) == 2 => 91, _ => 92, }; println(int: read); return 0; }";
    assert_clean_run("role-method", source, "70\n2\n2\n80\n3\n2\n70\n2\n91\n1\n");
}

/// A new buffer whose byte is read ends after the read, as the result of a call does: as a
/// condition, in a grouping, as an operand, as an argument, as a pattern's subject, in an index,
/// as the value of the arm that is chosen, and once in each turn of a loop.
///
/// REQ-CLEAN-0040, REQ-CLEAN-0041
#[test]
fn a_new_buffer_ends_after_the_read_of_its_byte() {
    let source = "verb at(erg n: Int) -> Int { return n; } \
         verb see(abs byte: u8, erg more: Int) -> Int { return byte as Int + more; } \
         verb plain(erg k: Int) -> Int { return Buffer[3][k as Usize] as Int; } \
         verb chosen(erg k: Int) -> Int { \
             return (if k > 0 { Buffer[3] } else { Buffer[4] })[k as Usize] as Int + 2; } \
         verb main() -> Int { println(int: plain(k: 1)); println(int: chosen(k: 1)); \
             if Buffer[3][1] == 0u8 { println(int: 5); } \
             println(int: (Buffer[3])[at(n: 2) as Usize] as Int + 6); \
             println(int: see(byte: abs Buffer[3][0], more: 7)); \
             println(int: case Buffer[3][0] { 0u8 => 8, _ => 0, }); \
             erg bytes = Buffer[4]; bytes[Buffer[3][2] as Usize] = 9u8; \
             println(int: bytes[0] as Int); Buffer[3][1]; \
             for erg i in 0..2 { println(int: Buffer[i + 3][i as Usize] as Int + i); } \
             return 0; }";
    assert_clean_run("byte-of-a-new-buffer", source, "0\n2\n5\n6\n7\n8\n9\n0\n1\n");
}
