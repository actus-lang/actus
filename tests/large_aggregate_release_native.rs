//! The heap block of a large aggregate (64 KiB or more) is released exactly once (ADR-0125,
//! REQ-CLEAN-0084): by the scope that ends its owner, by an assignment that replaces the value of
//! an owner that holds it, or by the return that hands it to the caller. Every owner holds a block
//! of its own (REQ-CG-0026). The old block leaked on every reassignment, a verb leaked the block it
//! returned from, and a block parameter of a loop, an `if` or a `case` lost track of the block it
//! carried, so its owner was never released (bug #236). Each program prints what it reads, on
//! every back end that is built in, natively and under valgrind when it is installed, so a leak, a
//! double release and a read of freed memory all fail.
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
            .join(format!("actus-large-release-{label}-{backend}-{}", unique_suffix()));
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

/// A large struct, a generic one, and a verb that returns a large struct.
const TYPES: &str = "struct L { a: Int, pad: Array[u8, 70000], }\n\
     struct G[T] { a: T, pad: Array[u8, 70000], }\n\
     verb make(erg n: Int) -> L { return L { a: n, pad: Array[u8, 70000](), }; }\n\
     verb make_array(erg n: u8) -> Array[u8, 70000] { erg a: Array[u8, 70000] = \
     Array[u8, 70000](); a[0] = n; return a; }\n";

/// A program whose `main` runs `body`.
fn program(body: &str) -> String {
    format!("{TYPES}verb main() -> Int {{ {body} return 0; }}\n")
}

/// The block an owner held is released when a literal, a call result or another binding's value
/// replaces it, for a struct, an array and a generic struct.
///
/// REQ-CLEAN-0084, REQ-CLEAN-0021, REQ-CG-0026, BUG-0236
#[test]
fn an_assignment_releases_the_block_it_replaces() {
    for (label, body, expected) in [
        (
            "struct-literal",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; \
             x = L { a: 2, pad: Array[u8, 70000](), }; println(int: x.a);",
            "2\n",
        ),
        (
            "struct-call",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; x = make(n: 2); println(int: x.a);",
            "2\n",
        ),
        (
            "struct-binding",
            "erg x = make(n: 1); erg z = L { a: 2, pad: Array[u8, 70000](), }; x = z; \
             println(int: x.a);",
            "2\n",
        ),
        (
            "array-constructor",
            "erg x: Array[u8, 70000] = Array[u8, 70000](); x[0] = 1; x = Array[u8, 70000](); \
             println(int: x[0] as Int);",
            "0\n",
        ),
        (
            "array-call",
            "erg x: Array[u8, 70000] = Array[u8, 70000](); x = make_array(n: 3); \
             println(int: x[0] as Int);",
            "3\n",
        ),
        (
            "array-binding",
            "erg x: Array[u8, 70000] = Array[u8, 70000](); \
             erg z: Array[u8, 70000] = Array[u8, 70000](); z[0] = 2; x = z; \
             println(int: x[0] as Int);",
            "2\n",
        ),
        (
            "generic-literal",
            "erg x = G[Int] { a: 1, pad: Array[u8, 70000](), }; \
             x = G[Int] { a: 2, pad: Array[u8, 70000](), }; println(int: x.a);",
            "2\n",
        ),
        (
            "generic-binding",
            "erg x = G[Int] { a: 1, pad: Array[u8, 70000](), }; \
             erg z = G[Int] { a: 2, pad: Array[u8, 70000](), }; x = z; println(int: x.a);",
            "2\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// A verb releases the block of the large value it returns once the value is in the caller's
/// return slot, and the caller's owner releases its own block.
///
/// REQ-CLEAN-0084, REQ-CG-0026, BUG-0236
#[test]
fn a_returned_large_value_is_released_once() {
    for (label, body, expected) in [
        ("declared", "erg x = make(n: 1); println(int: x.a);", "1\n"),
        ("read", "println(int: make(n: 4).a);", "4\n"),
        ("array", "erg x = make_array(n: 5); println(int: x[0] as Int);", "5\n"),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// An owner assigned in a loop keeps a block of its own on every iteration: each block is
/// released once, by the next assignment, by an owner it moved to, or after the loop.
///
/// REQ-CLEAN-0084, REQ-CG-0026, REQ-CG-0023, BUG-0236
#[test]
fn an_owner_assigned_in_a_loop_releases_each_block_once() {
    for (label, body, expected) in [
        (
            "literal",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; \
             for erg i in 0 .. 3 { x = L { a: i, pad: Array[u8, 70000](), }; } println(int: x.a);",
            "2\n",
        ),
        (
            "call",
            "erg x = make(n: 1); for erg i in 0 .. 3 { x = make(n: i); } println(int: x.a);",
            "2\n",
        ),
        (
            "binding",
            "erg x = make(n: 1); for erg i in 0 .. 3 { \
             erg z = L { a: i, pad: Array[u8, 70000](), }; x = z; } println(int: x.a);",
            "2\n",
        ),
        (
            "array",
            "erg x: Array[u8, 70000] = Array[u8, 70000](); \
             for erg i in 0 .. 3 { x = Array[u8, 70000](); x[0] = i as u8; } \
             println(int: x[0] as Int);",
            "2\n",
        ),
        (
            "generic",
            "erg x = G[Int] { a: 1, pad: Array[u8, 70000](), }; \
             for erg i in 0 .. 3 { x = G[Int] { a: i, pad: Array[u8, 70000](), }; } \
             println(int: x.a);",
            "2\n",
        ),
        (
            "moved-in-body",
            "erg x = L { a: 1, pad: Array[u8, 70000](), }; erg t: Int = 0; \
             for erg i in 0 .. 3 { erg y = x; x = L { a: i + 10, pad: Array[u8, 70000](), }; \
             t += y.a; } println(int: t); println(int: x.a);",
            "22\n12\n",
        ),
        (
            "loop-break",
            "erg x = make(n: 1); erg n: Int = 0; \
             loop { x = make(n: n + 5); n += 1; if n > 2 { break; } } println(int: x.a);",
            "7\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// An owner assigned in a branch of an `if` or a `case` keeps a block of its own after the
/// branches meet, and an `if` or a `case` value whose arms are literals hands its block over.
///
/// REQ-CLEAN-0084, REQ-CG-0026, BUG-0236
#[test]
fn an_owner_assigned_in_a_branch_releases_each_block_once() {
    for (label, body, expected) in [
        (
            "if",
            "erg c: Int = 1; erg x = L { a: 1, pad: Array[u8, 70000](), }; \
             if c > 0 { x = L { a: 2, pad: Array[u8, 70000](), }; } println(int: x.a);",
            "2\n",
        ),
        (
            "if-else",
            "erg c: Int = 0; erg x = L { a: 1, pad: Array[u8, 70000](), }; \
             if c > 0 { x = L { a: 2, pad: Array[u8, 70000](), }; } \
             else { x = make(n: 3); } println(int: x.a);",
            "3\n",
        ),
        (
            "case",
            "erg c: Int = 2; erg x = L { a: 1, pad: Array[u8, 70000](), }; \
             case c { 1 => { x = L { a: 2, pad: Array[u8, 70000](), }; }, \
             _ => { x = make(n: 5); }, }; println(int: x.a);",
            "5\n",
        ),
        (
            "if-value",
            "erg c: Int = 1; erg x = make(n: 0); \
             x = if c > 0 { L { a: 1, pad: Array[u8, 70000](), } } \
             else { L { a: 2, pad: Array[u8, 70000](), } }; println(int: x.a);",
            "1\n",
        ),
        (
            "case-value",
            "erg c: Int = 2; erg x = case c { 1 => L { a: 2, pad: Array[u8, 70000](), }, \
             _ => L { a: 5, pad: Array[u8, 70000](), }, }; println(int: x.a);",
            "5\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// Verbs that take a large struct, a large array or a generic value as a `dat` participant.
const DAT_VERBS: &str = "verb eat(dat l: L) { println(int: l.a); }\n\
     verb forward(dat l: L) { eat(l: dat l); }\n\
     verb keep(dat l: L) { erg y = l; println(int: y.a); }\n\
     verb hand_back(dat l: L) -> L { return l; }\n\
     verb early(dat l: L, erg c: Int) { if c > 0 { } else { println(int: l.a); } }\n\
     verb eat_array(dat a: Array[u8, 70000]) { println(int: a[0] as Int); }\n\
     verb eat_any[T](dat t: T) { }\n";

/// A verb releases the block of a large aggregate it takes as a `dat` participant at its exits,
/// or hands it on; the caller hands over the block its owner holds, or a block of its own for a
/// value that has none, such as a call result.
///
/// REQ-CG-0027, REQ-CLEAN-0084, BUG-0248
#[test]
fn a_dat_parameter_releases_the_block_it_is_handed() {
    for (label, body, expected) in [
        ("dat-binding", "erg x = make(n: 1); eat(l: dat x);", "1\n"),
        ("dat-call", "eat(l: dat make(n: 2));", "2\n"),
        ("dat-literal", "eat(l: dat L { a: 3, pad: Array[u8, 70000](), });", "3\n"),
        ("dat-forward", "erg x = make(n: 4); forward(l: dat x);", "4\n"),
        ("dat-moved", "erg x = make(n: 5); keep(l: dat x);", "5\n"),
        (
            "dat-returned",
            "erg x = make(n: 6); erg r = hand_back(l: dat x); println(int: r.a);",
            "6\n",
        ),
        (
            "dat-early-return",
            "erg x = make(n: 7); early(l: dat x, c: 1); erg y = make(n: 8); \
             early(l: dat y, c: 0);",
            "8\n",
        ),
        ("dat-loop", "for erg i in 0 .. 3 { eat(l: dat make(n: i)); }", "0\n1\n2\n"),
        (
            "dat-array",
            "erg a: Array[u8, 70000] = Array[u8, 70000](); a[0] = 9; eat_array(a: dat a);",
            "9\n",
        ),
        ("dat-generic", "erg x = make(n: 10); eat_any[L](t: dat x); println(int: 10);", "10\n"),
    ] {
        let source = program(body).replacen("verb main()", &format!("{DAT_VERBS}verb main()"), 1);
        assert_clean_run(label, &source, expected);
    }
}

/// An `if` or a `case` value whose arms are a literal and a call result hands its owner a block on
/// every path: the arm whose value has no block copies it into one, so the block the literal arm
/// handed over is released, whichever arm runs.
///
/// REQ-CG-0028, REQ-CG-0026, REQ-CLEAN-0084, BUG-0249
#[test]
fn an_if_or_case_value_with_mixed_arms_releases_each_block_once() {
    for (label, body, expected) in [
        (
            "mixed-if-literal",
            "erg c: Int = 1; erg x = if c > 0 { L { a: 3, pad: Array[u8, 70000](), } } \
             else { make(n: 4) }; println(int: x.a);",
            "3\n",
        ),
        (
            "mixed-if-call",
            "erg c: Int = 0; erg x = if c > 0 { L { a: 3, pad: Array[u8, 70000](), } } \
             else { make(n: 4) }; println(int: x.a);",
            "4\n",
        ),
        (
            "mixed-else-if",
            "erg c: Int = 2; erg x = if c == 1 { make(n: 1) } \
             else if c == 2 { L { a: 7, pad: Array[u8, 70000](), } } else { make(n: 3) }; \
             println(int: x.a);",
            "7\n",
        ),
        (
            "mixed-assigned",
            "erg c: Int = 0; erg x = make(n: 1); \
             x = if c > 0 { make(n: 5) } else { L { a: 6, pad: Array[u8, 70000](), } }; \
             println(int: x.a);",
            "6\n",
        ),
        (
            "mixed-case-literal",
            "erg c: Int = 1; erg x = case c { 1 => L { a: 8, pad: Array[u8, 70000](), }, \
             _ => make(n: 2), }; println(int: x.a);",
            "8\n",
        ),
        (
            "mixed-case-call",
            "erg c: Int = 2; erg x = case c { 1 => L { a: 8, pad: Array[u8, 70000](), }, \
             _ => make(n: 2), }; println(int: x.a);",
            "2\n",
        ),
        (
            "mixed-in-loop",
            "erg t: Int = 0; for erg i in 0 .. 3 { erg x = if i > 0 { make(n: i) } \
             else { L { a: 20, pad: Array[u8, 70000](), } }; t += x.a; } println(int: t);",
            "23\n",
        ),
    ] {
        assert_clean_run(label, &program(body), expected);
    }
}

/// Enums whose variants carry a large struct: alone, beside a field, and in a generic enum, and
/// verbs that return one in a `Result` and in an `Option`. The variant `C` is larger than `A`.
const ENUMS: &str = "enum E { A(L), B(Int), C { l: L, n: Int, }, }\n\
     enum H[T] { Held(T), Empty, }\n\
     verb ok(erg n: Int) -> Result[L, Int] { return Ok(L { a: n, pad: Array[u8, 70000](), }); }\n\
     verb some(erg n: Int) -> Option[L] { erg x = make(n: n); return Option[L].Some(x); }\n";

/// An enum constructor copies a large payload into the enum's own storage and releases the heap
/// block the payload was in; it copies the payload's own size, not the size of the largest
/// variant, so the block is never read past its end.
///
/// REQ-CG-0029, REQ-CG-0030, REQ-CLEAN-0084, BUG-0250
#[test]
fn an_enum_constructor_releases_the_block_of_its_payload() {
    let read_a = "case e { E.A(l) => { println(int: l.a); }, _ => { println(int: 0); }, };";
    for (label, body, expected) in [
        ("enum-literal", format!("erg e = E.A(L {{ a: 1, pad: Array[u8, 70000](), }}); {read_a}"), "1\n"),
        ("enum-binding", format!("erg x = make(n: 2); erg e = E.A(x); {read_a}"), "2\n"),
        ("enum-call", format!("erg e = E.A(make(n: 3)); {read_a}"), "3\n"),
        (
            "enum-named-fields",
            "erg e = E.C(l: L { a: 4, pad: Array[u8, 70000](), }, n: 1); \
             case e { E.C { l: l, n: n } => { println(int: l.a + n); }, _ => { println(int: 0); }, };"
                .to_owned(),
            "5\n",
        ),
        (
            "enum-result",
            "erg r = ok(n: 6); case r { Result.Ok(l) => { println(int: l.a); }, \
             Result.Err(n) => { println(int: n); }, };"
                .to_owned(),
            "6\n",
        ),
        (
            "enum-option",
            "erg o = some(n: 7); case o { Option.Some(l) => { println(int: l.a); }, \
             Option.None => { println(int: 0); }, };"
                .to_owned(),
            "7\n",
        ),
        (
            "enum-generic",
            "erg g = H[L].Held(L { a: 8, pad: Array[u8, 70000](), }); \
             case g { H.Held(l) => { println(int: l.a); }, H.Empty => { println(int: 0); }, };"
                .to_owned(),
            "8\n",
        ),
        (
            "enum-loop",
            format!(
                "for erg i in 0 .. 3 {{ erg e = E.A(L {{ a: i, pad: Array[u8, 70000](), }}); {read_a} }}"
            ),
            "0\n1\n2\n",
        ),
    ] {
        let source = program(&body).replacen("verb main()", &format!("{ENUMS}verb main()"), 1);
        assert_clean_run(label, &source, expected);
    }
}

/// A value that moves into a field, a payload or an element on one path is released at the end
/// of every other path.
///
/// REQ-CLEAN-0084, REQ-CLEAN-0011
#[test]
fn a_block_that_moves_on_one_path_is_released_on_the_others() {
    let parts = "
struct Page { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
struct Holder { erg p: Page, k: Int, }
struct Plain { pad: Array[u8, 70000], n: Int, }
verb page(erg n: Int) -> Page { return Page { pad: Array[u8, 70000](), b: Buffer[n + 1], n: n, }; }
verb field(erg c: Int) -> Int {
    erg g = page(n: 4);
    if c == 1 { erg h = Holder { p: g, k: 1, }; return h.k; }
    return g.n;
}
verb payload(erg c: Int) -> Result[Page, Int] {
    erg g = page(n: 5);
    if c == 1 { return Ok(g); }
    return Err(g.n + 100);
}
verb array(erg c: Int) -> Result[Array[u8, 70000], Int] {
    erg g = Array[u8, 70000]();
    for erg i in 0..3 { if i == c { return Ok(g); } g[i] = 7; }
    return Err(g[0] as Int);
}
verb element(erg c: Int) -> Int {
    erg all = Array[Array[u8, 70000], 2]();
    erg g = Array[u8, 70000]();
    g[1] = 8;
    if c == 1 { all[0] = g; } else if c == 2 { erg p = Plain { pad: g, n: 1, }; return p.pad[1] as Int + p.n; } else { return g[1] as Int + 20; }
    return all[0][1] as Int;
}
verb assigned(erg c: Int) -> Int {
    erg h = Holder { p: page(n: 1), k: 0, };
    erg g = page(n: 2);
    for erg i in 0..3 { if i == c { h.p = g; return h.p.n; } }
    return g.n + h.p.n;
}
verb either(erg c: Int) -> Int {
    erg g = Array[u8, 70000]();
    erg p = if c == 1 { Plain { pad: g, n: 3, } } else { Plain { pad: g, n: 4, } };
    return p.n;
}
";
    let main = "
verb main() -> Int {
    for erg c in 0..4 {
        println(int: field(c: c)); println(int: element(c: c)); println(int: assigned(c: c)); println(int: either(c: c));
        erg p = payload(c: c); println(int: case abs p { Result.Ok(x) => x.n, Result.Err(e) => e, });
        erg a = array(c: c); println(int: case abs a { Result.Ok(x) => x[0] as Int, Result.Err(e) => e, });
    }
    return 0;
}
";
    let expected =
        "4\n28\n2\n4\n105\n0\n1\n8\n2\n3\n5\n7\n4\n9\n2\n4\n105\n7\n4\n28\n3\n4\n105\n7\n";
    assert_clean_run("one-path", &format!("{parts}{main}"), expected);
}

/// What a verb takes with `erg` is its own, like what it takes with `dat`.
///
/// REQ-CG-0027, REQ-CLEAN-0084
#[test]
fn a_block_that_goes_over_with_erg_is_released_by_the_verb_that_takes_it() {
    let parts = "
struct Page { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
struct Holder { erg p: Page, k: Int, }
role Ends { verb ends(erg self: Self, erg k: Int) -> Int; }
perform Ends for Page { verb ends(erg self: Page, erg k: Int) -> Int { if k == 1 { return 0 - 1; } return self.n + k; } }
verb page(erg n: Int) -> Page { return Page { pad: Array[u8, 70000](), b: Buffer[n + 1], n: n, }; }
verb read(erg p: Page) -> Int { return p.n; }
verb bytes(erg a: Array[u8, 70000]) -> Int { a[7] = 9; return a[7] as Int; }
verb any[T](erg v: T, erg k: Int) -> Int { return k; }
verb on(erg p: Page, erg c: Int) -> Int { if c == 0 { return read(p: erg p); } if c == 1 { erg q = p; return q.n + 10; } return 5; }
verb back(erg p: Page, erg c: Int) -> Page { if c == 2 { return page(n: 50); } return p; }
verb kept(erg p: Page, erg c: Int) -> Result[Holder, Int] { if c == 1 { return Ok(Holder { p: p, k: 2, }); } return Err(p.n); }
verb other(erg p: Page, erg c: Int) -> Int { if c > 0 { p = page(n: p.n + 1); } return p.n; }
";
    let main = "
verb main() -> Int {
    for erg c in 0..3 {
        erg w = page(n: 3); println(int: read(p: erg w));
        println(int: read(p: page(n: 4)));
        println(int: read(p: Page { pad: Array[u8, 70000](), b: Buffer[1], n: 5, }));
        println(int: bytes(a: Array[u8, 70000]()));
        erg t = page(n: 6); println(int: ends(self: erg t, k: c));
        erg g = page(n: 7); println(int: any(v: erg g, k: c));
        println(int: on(p: page(n: 8), c: c));
        erg b = back(p: page(n: 9), c: c); println(int: b.n);
        erg k = kept(p: page(n: 10), c: c); println(int: case abs k { Result.Ok(h) => h.p.n + h.k, Result.Err(e) => e, });
        println(int: other(p: page(n: 11), c: c));
    }
    return 0;
}
";
    let expected = "3\n4\n5\n9\n6\n0\n8\n9\n10\n11\n\
                    3\n4\n5\n9\n-1\n1\n18\n9\n12\n12\n\
                    3\n4\n5\n9\n8\n2\n5\n50\n10\n12\n";
    assert_clean_run("erg", &format!("{parts}{main}"), expected);
}
