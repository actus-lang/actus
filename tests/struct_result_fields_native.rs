//! A field of type `Result[T, E]` is stored by value in its holder, like a field of type
//! `Option[T]` or of a declared enum (REQ-CG-0022). The neutral layout registry had no layout for
//! `Result`, so a holder with such a field passed check and then stopped code generation with
//! "aggregate `H` has no neutral layout", on both back ends (bug #228). The same gap stopped a
//! `Result` held in an enum payload, in an `Option` or in another `Result`. Each program prints
//! the values it reads back, on every back end that is built in, under valgrind when it is
//! installed, so a wrong offset, a read of uninitialised memory, a leak and a double release of
//! an owned payload all fail.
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

/// Builds `source` on every back end that is built in and runs it under valgrind, which exits
/// with 99 on a definite leak or an invalid or uninitialised access, and checks that it prints
/// `expected` and exits with 0. Without valgrind the test reports that it did not run.
fn assert_clean_run(label: &str, source: &str, expected: &str) {
    if !valgrind_installed() {
        eprintln!("NOT RUN: valgrind is not installed");
        return;
    }
    let mut ran = 0;
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let root = std::env::temp_dir()
            .join(format!("actus-struct-result-field-{label}-{backend}-{}", unique_suffix()));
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
        let output = Command::new("valgrind")
            .args([
                "--error-exitcode=99",
                "--leak-check=full",
                "--errors-for-leak-kinds=definite",
                "--track-origins=yes",
            ])
            .arg(&binary)
            .output()
            .expect("start valgrind");
        let _ = fs::remove_file(&binary);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(stdout, expected, "{label} on {backend}");
        assert_eq!(
            output.status.code(),
            Some(0),
            "{label} on {backend}: valgrind reports an error: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        ran += 1;
    }
    assert!(ran > 0, "no back end ran");
}

/// A holder `H` with a `Result[OK, ERR]` field between two `u8` fields, so the field's offset
/// and alignment matter, and a verb that prints the field as 100 plus the value or as the error.
const HOLDER: &str = "struct H { erg head: u8, erg r: Result[OK, ERR], erg tail: u8, } \
     verb show(abs h: H) { println(int: (h.head as Int) + (h.tail as Int) + \
     case h.r { Result.Ok(n) => 100 + (n as Int), Result.Err(e) => e as Int, }); } \
     verb main() -> Int { BODY return 0; }\n";

fn holder(ok: &str, error: &str, body: &str) -> String {
    HOLDER.replace("OK", ok).replace("ERR", error).replace("BODY", body)
}

/// A holder built with a qualified `Ok` or `Err` stores it in its `Result` field, and a `case`
/// reads it back through an `abs` view, for payloads of every width.
///
/// REQ-CG-0022, BUG-0228
#[test]
fn a_result_field_built_with_a_qualified_constructor_is_read_back() {
    for (ok, error) in [("Int", "Int"), ("u8", "i64"), ("i64", "u8"), ("i16", "i32")] {
        let body = format!(
            "erg a = H {{ head: 1u8, r: Result[{ok}, {error}].Ok(5), tail: 2u8, }}; \
             show(h: abs a); \
             erg b = H {{ head: 0u8, r: Result[{ok}, {error}].Err(7), tail: 0u8, }}; \
             show(h: abs b);"
        );
        let label = format!("construct-{ok}-{error}");
        assert_clean_run(&label, &holder(ok, error, &body), "108\n7\n");
    }
}

/// An assignment to the `Result` field replaces the value the holder keeps, from `Ok` to `Err`
/// and back.
///
/// REQ-CG-0022, REQ-TYPE-0002, BUG-0228
#[test]
fn an_assignment_to_a_result_field_replaces_its_value() {
    let body = "erg h = H { head: 0u8, r: Result[i64, u8].Ok(5), tail: 0u8, }; show(h: abs h); \
         h.r = Result[i64, u8].Err(3); show(h: abs h); \
         h.r = Result[i64, u8].Ok(9); show(h: abs h);";
    assert_clean_run("assign", &holder("i64", "u8", body), "105\n3\n109\n");
}

/// The holder of a `Result` field is handed on with `dat` and the receiver reads the field.
///
/// REQ-CG-0022, REQ-OWN-0025, BUG-0228
#[test]
fn a_holder_of_a_result_field_is_handed_on_with_dat() {
    let source = "struct H { erg r: Result[Int, Int], } \
         verb take(dat h: H) -> Int { return case h.r { Result.Ok(n) => n, Result.Err(e) => 0 - e, }; } \
         verb main() -> Int { erg h = H { r: Result[Int, Int].Err(4), }; \
         println(int: take(h: dat h)); return 0; }\n";
    assert_clean_run("dat", source, "-4\n");
}

/// A `Buffer` in the `Result` field is released once: when an assignment replaces it, with an
/// `Ok` or with an `Err`, when the holder is handed on with `dat`, and at the end of the scope.
///
/// REQ-CG-0022, REQ-CLEAN-0017, REQ-CLEAN-0018, BUG-0228
#[test]
fn a_buffer_in_a_result_field_is_released_once() {
    let source = "struct H { erg r: Result[Buffer, Int], } \
         verb size(abs h: H) -> Int { return case h.r { \
         Result.Ok(b) => buffer_length(buffer: abs b), Result.Err(e) => 0 - e, }; } \
         verb take(dat h: H) -> Int { return size(h: abs h); } \
         verb main() -> Int { \
         erg h = H { r: Result[Buffer, Int].Ok(Buffer[3]), }; println(int: size(h: abs h)); \
         h.r = Result[Buffer, Int].Ok(Buffer[5]); println(int: size(h: abs h)); \
         h.r = Result[Buffer, Int].Err(2); println(int: size(h: abs h)); \
         h.r = Result[Buffer, Int].Ok(Buffer[7]); println(int: take(h: dat h)); \
         erg kept = H { r: Result[Buffer, Int].Ok(Buffer[4]), }; println(int: size(h: abs kept)); \
         return 0; }\n";
    assert_clean_run("buffer", source, "3\n5\n-2\n7\n4\n");
}

/// A `Result` field of a struct nested in another struct, and of a generic struct whose type
/// argument is the `Ok` payload, is stored and read back.
///
/// REQ-CG-0022, BUG-0228
#[test]
fn a_result_field_of_a_nested_or_generic_struct_is_read_back() {
    let source = "struct In { erg r: Result[Int, Int], } \
         struct Out { erg a: Int, erg inner: In, } \
         struct G[T] { erg r: Result[T, Int], } \
         verb main() -> Int { \
         erg o = Out { a: 1, inner: In { r: Result[Int, Int].Ok(41), }, }; \
         println(int: case o.inner.r { Result.Ok(n) => n + o.a, Result.Err(e) => e, }); \
         o.inner.r = Result[Int, Int].Err(3); \
         println(int: case o.inner.r { Result.Ok(n) => n, Result.Err(e) => 100 + e, }); \
         erg g = G[i64] { r: Result[i64, Int].Ok(8), }; \
         println(int: case g.r { Result.Ok(n) => n as Int, Result.Err(e) => e, }); \
         return 0; }\n";
    assert_clean_run("nested", source, "42\n103\n8\n");
}

/// A `Result` held in an enum payload, in an `Option` and in another `Result` is stored and
/// read back.
///
/// REQ-CG-0022, BUG-0228
#[test]
fn a_result_inside_an_enum_payload_an_option_or_a_result_is_read_back() {
    let source = "enum Slot { Held(Result[Int, Int]), Empty, } \
         verb main() -> Int { \
         erg s = Slot.Held(Result[Int, Int].Err(9)); \
         println(int: case s { Slot.Held(r) => case r { Result.Ok(n) => n, \
         Result.Err(e) => 100 + e, }, Slot.Empty => 0, }); \
         erg o = Option[Result[Int, Int]].Some(Result[Int, Int].Ok(6)); \
         println(int: case o { Option.Some(r) => case r { Result.Ok(n) => n, \
         Result.Err(e) => 100 + e, }, Option.None => 0, }); \
         erg n = Result[Result[Int, Int], Int].Ok(Result[Int, Int].Err(4)); \
         println(int: case n { Result.Ok(r) => case r { Result.Ok(v) => v, \
         Result.Err(e) => 100 + e, }, Result.Err(e) => e, }); \
         return 0; }\n";
    assert_clean_run("enclosed", source, "109\n6\n104\n");
}

/// A field of type `Option[T]` and a field of a generic enum keep working beside the `Result`
/// field: an owned payload is replaced, handed on with `dat` and released once.
///
/// REQ-CG-0022
#[test]
fn option_and_generic_enum_fields_release_their_buffers_once() {
    let source = "struct O { erg o: Option[Buffer], } \
         enum Pair[T] { Both(T, T), Neither, } \
         struct P { erg p: Pair[Buffer], } \
         verb size(abs o: O) -> Int { return case o.o { \
         Option.Some(b) => buffer_length(buffer: abs b), Option.None => 0, }; } \
         verb psize(abs p: P) -> Int { return case p.p { Pair.Both(a, b) => \
         buffer_length(buffer: abs a) + buffer_length(buffer: abs b), Pair.Neither => 0, }; } \
         verb take(dat p: P) -> Int { return psize(p: abs p); } \
         verb main() -> Int { \
         erg o = O { o: Option[Buffer].Some(Buffer[3]), }; println(int: size(o: abs o)); \
         o.o = Option[Buffer].None; println(int: size(o: abs o)); \
         o.o = Option[Buffer].Some(Buffer[2]); \
         erg p = P { p: Pair[Buffer].Both(Buffer[1], Buffer[2]), }; println(int: psize(p: abs p)); \
         p.p = Pair[Buffer].Both(Buffer[4], Buffer[4]); println(int: take(p: dat p)); \
         return 0; }\n";
    assert_clean_run("option-pair", source, "3\n0\n3\n8\n");
}

/// A struct that holds itself by value through an `Option` or a `Result` field has no finite
/// layout. The build stops with an error instead of overflowing the compiler's stack: since
/// bug #231 the recursive-type check rejects it with `E1044` before any layout is computed.
///
/// REQ-CG-0022, REQ-TYPE-0003, BUG-0228, BUG-0231
#[test]
fn a_struct_that_holds_itself_through_an_option_or_a_result_stops_the_build() {
    for (label, field, value) in [
        ("option", "Option[S]", "Option[S].None"),
        ("result", "Result[S, Int]", "Result[S, Int].Err(1)"),
    ] {
        let source = format!(
            "struct S {{ erg f: {field}, }} \
             verb main() -> Int {{ erg s = S {{ f: {value}, }}; return 0; }}\n"
        );
        let root = std::env::temp_dir()
            .join(format!("actus-struct-result-field-recursive-{label}-{}", unique_suffix()));
        let input = root.with_extension("act");
        let binary = root.with_extension("bin");
        fs::write(&input, source).expect("write fixture");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["build", input.to_str().unwrap(), "--emit", "exe", "-o"])
            .arg(&binary)
            .output()
            .expect("start the build");
        let _ = fs::remove_file(&input);
        let _ = fs::remove_file(&binary);
        let stderr = String::from_utf8_lossy(&build.stderr);
        assert_eq!(build.status.code(), Some(1), "{label}: {stderr}");
        assert!(
            stderr.contains("error[E1044]") && stderr.contains("recursive type `S`"),
            "{label}: {stderr}"
        );
    }
}
