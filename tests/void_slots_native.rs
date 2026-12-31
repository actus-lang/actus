//! A constructor whose payload slot has the type `Void` is written without an
//! argument for that slot (ADR-0154). The programs are built and run on every
//! back end that is built in: the value has the variant that was constructed,
//! and the slots that take an argument hold what was written for them.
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

/// `Ok` is observed as 10 and `Err` as 2: the program ends with 12.
const RESULT: &str = "verb finish(erg done: Bool) -> Result[Void, String] {
    if done { return Result[Void, String].Ok(); }
    return Result[Void, String].Err(\"failed\");
}
verb main() -> Int {
    erg first = finish(done: true);
    erg second = finish(done: false);
    erg seen: Int = case dat first { Result.Ok() => 10, Result.Err(_) => 1, };
    erg missed: Int = case dat second { Result.Ok() => 20, Result.Err(_) => 2, };
    return seen + missed;
}";

/// A contextual `Ok()` and `Err()`, and `?` over a `Result[Void, E]`: 7 + 30.
const CONTEXTUAL: &str = "verb finish(erg done: Bool) -> Result[Void, String] {
    if done { return Ok(); }
    return Err(\"failed\");
}
verb step(erg done: Bool) -> Result[Int, String] {
    finish(done: erg done)?;
    return Ok(7);
}
verb refuse() -> Result[Int, Void] { return Err(); }
verb main() -> Int {
    erg first = step(done: true);
    erg second = step(done: false);
    erg third = refuse();
    erg seen: Int = case dat first { Result.Ok(n) => n, Result.Err(_) => 100, };
    erg missed: Int = case dat second { Result.Ok(n) => n, Result.Err(_) => 20, };
    erg refused: Int = case dat third { Result.Ok(n) => n, Result.Err() => 10, };
    return seen + missed + refused;
}";

/// `Option[Void]`, a declared enum and a generic enum that is given `Void`: 8 + 1 + 16 + 2 + 32.
const ENUMS: &str = "enum Done { Yes(Void), No, }
enum Held[T] { Full(T), Empty, }
verb main() -> Int {
    erg some: Option[Void] = Option[Void].Some();
    erg none: Option[Void] = Option[Void].None;
    erg yes: Done = Done.Yes();
    erg no: Done = Done.No;
    erg full: Held[Void] = Held[Void].Full();
    erg a: Int = case abs some { Option.Some() => 8, Option.None => 100, };
    erg b: Int = case abs none { Option.Some() => 100, Option.None => 1, };
    erg c: Int = case dat yes { Done.Yes() => 16, Done.No => 100, };
    erg d: Int = case dat no { Done.Yes() => 100, Done.No => 2, };
    erg e: Int = case dat full { Held.Full() => 32, Held.Empty => 100, };
    return a + b + c + d + e;
}";

/// Slots that take an argument beside a `Void` slot keep what was written for them: 3 + 4 + 6.
const MIXED: &str = "enum Pair { Both(Void, Int), One(Int), }
enum Mid[T] { Three(Int, T, String), Nil, }
enum Named { Rec { a: Void, b: Int }, Nil, }
verb main() -> Int {
    erg pair: Pair = Pair.Both(3);
    erg mid: Mid[Void] = Mid[Void].Three(4, \"abc\");
    erg named: Named = Named.Rec(b: 6);
    erg a: Int = case dat pair { Pair.Both(n) => n, Pair.One(n) => n + 100, };
    erg b: Int = case dat mid { Mid.Three(n, text) => n, Mid.Nil => 100, };
    erg c: Int = case dat named { Named.Rec(b: n) => n, Named.Nil => 100, };
    return a + b + c;
}";

const VOID_CALL: &str = "verb complete() -> Void { }
verb main() -> Result[Void, String] { return Result[Void, String].Ok(complete()); }";

/// A `Result[Void, Void]` is returned and held by a local: `Ok` is 5 and `Err` is 90.
const RETURNED: &str = "verb finish(erg done: Bool) -> Result[Void, Void] {
    if done { return Ok(); }
    return Err();
}
verb main() -> Int {
    erg x = finish(done: true);
    erg y = finish(done: false);
    erg a: Int = case dat x { Result.Ok() => 5, Result.Err() => 9, };
    erg b: Int = case dat y { Result.Ok() => 50, Result.Err() => 90, };
    return a + b;
}";

/// A `Result[Void, Void]` is an argument in every role: observed, lent and assigned, handed
/// over, and made in place for an `erg` parameter.
const ROLES: &str = "verb seen(abs r: Result[Void, Void]) -> Int {
    return case abs r { Result.Ok() => 1, Result.Err() => 2, };
}
verb lent(ins r: Result[Void, Void]) -> Int {
    r = Result[Void, Void].Err();
    return 10;
}
verb given(dat r: Result[Void, Void]) -> Int {
    return case dat r { Result.Ok() => 100, Result.Err() => 200, };
}
verb owned(erg r: Result[Void, Void]) -> Int {
    return case dat r { Result.Ok() => 1000, Result.Err() => 2000, };
}
verb main() -> Int {
    erg r: Result[Void, Void] = Result[Void, Void].Ok();
    erg total: Int = seen(r: abs r);
    total = total + lent(r: ins r);
    total = total + seen(r: abs r);
    total = total + given(r: dat r);
    total = total + owned(r: Result[Void, Void].Ok());
    return (total - 1213) + 7;
}";

/// A field holds a `Result[Void, Void]` and is assigned: 9 + 20 + 3.
const FIELD: &str = "struct Box2 { r: Result[Void, Void], n: Int, }
verb main() -> Int {
    erg b = Box2 { r: Result[Void, Void].Err(), n: 3, };
    erg y: Int = case abs b.r { Result.Ok() => 20, Result.Err() => 9, };
    b.r = Result[Void, Void].Ok();
    erg z: Int = case abs b.r { Result.Ok() => 20, Result.Err() => 9, };
    return y + z + b.n;
}";

/// An `Option` holds a `Result[Void, Void]`: `None`, `Some(Ok)` and `Some(Err)` are 4, 1, 2.
const IN_OPTION: &str = "verb wrap(erg k: Int) -> Option[Result[Void, Void]] {
    if k == 0 { return Option[Result[Void, Void]].None; }
    if k == 1 { return Option[Result[Void, Void]].Some(Result[Void, Void].Ok()); }
    return Option[Result[Void, Void]].Some(Result[Void, Void].Err());
}
verb read(erg k: Int) -> Int {
    erg w = wrap(k: k);
    return case dat w {
        Option.Some(r) => case dat r { Result.Ok() => 1, Result.Err() => 2, },
        Option.None => 4,
    };
}
verb main() -> Int {
    return read(k: 0) * 100 + read(k: 1) * 10 + read(k: 2);
}";

/// A `Result` holds a `Result[Void, Void]` as its `Ok` payload beside a `Void` `Err`.
const NESTED: &str = "verb make(erg k: Int) -> Result[Result[Void, Void], Void] {
    if k == 0 { return Err(); }
    if k == 1 { return Ok(Result[Void, Void].Ok()); }
    return Ok(Result[Void, Void].Err());
}
verb read(erg k: Int) -> Int {
    erg m = make(k: k);
    return case dat m {
        Result.Ok(r) => case dat r { Result.Ok() => 1, Result.Err() => 2, },
        Result.Err() => 4,
    };
}
verb main() -> Int {
    return read(k: 0) * 100 + read(k: 1) * 10 + read(k: 2);
}";

/// The elements of an array are `Result[Void, Void]`: `Ok`, `Err`, `Ok` is 121.
const ELEMENTS: &str = "verb main() -> Int {
    erg a = Array[Result[Void, Void], 3]();
    a[1] = Result[Void, Void].Err();
    erg total: Int = 0;
    for erg i: Int in 0..3 {
        total = total * 10 + case abs a[i] { Result.Ok() => 1, Result.Err() => 2, };
    }
    return total;
}";

/// A `Result[Void, Void]` is the payload of a variant: alone, beside an `Int`, and by name.
const PAYLOADS: &str = "enum Wrap { One(Result[Void, Void]), Two(Int, Result[Void, Void]), Rec { r: Result[Void, Void], n: Int }, }
verb read(dat w: Wrap) -> Int {
    return case dat w {
        Wrap.One(r) => case dat r { Result.Ok() => 1, Result.Err() => 2, },
        Wrap.Two(n, r) => n + case dat r { Result.Ok() => 1, Result.Err() => 2, },
        Wrap.Rec(r: r, n: n) => n + case dat r { Result.Ok() => 1, Result.Err() => 2, },
    };
}
verb main() -> Int {
    erg a: Int = read(w: dat Wrap.One(Result[Void, Void].Err()));
    erg b: Int = read(w: dat Wrap.Two(10, Result[Void, Void].Ok()));
    erg c: Int = read(w: dat Wrap.Rec(r: Result[Void, Void].Err(), n: 30));
    return a + b + c;
}";

/// Enums of a program, plain and generic, whose slots all have the type `Void`.
const DECLARED: &str = "enum D2 { L(Void), R(Void), }
enum G[A, B] { L(A), R(B), }
struct S { d: D2, g: G[Void, Void], }
verb mk(erg k: Int) -> D2 { if k == 0 { return D2.L(); } return D2.R(); }
verb mg(erg k: Int) -> G[Void, Void] { if k == 0 { return G[Void, Void].L(); } return G[Void, Void].R(); }
verb rd(dat d: D2) -> Int { return case dat d { D2.L() => 1, D2.R() => 2, }; }
verb rg(abs g: G[Void, Void]) -> Int { return case abs g { G.L() => 1, G.R() => 2, }; }
verb main() -> Int {
    erg s = S { d: mk(k: 1), g: mg(k: 0), };
    return rd(d: dat mk(k: 0)) * 1000 + rg(g: abs mg(k: 1)) * 100 + rg(g: abs s.g) * 10 + (case abs s.d { D2.L() => 1, D2.R() => 2, });
}";

/// A `Result[Void, Void]` is the value of an `if` and of a `case`, of a direct and a block arm.
const ARM_VALUES: &str = "verb pick(erg k: Int) -> Result[Void, Void] {
    erg r: Result[Void, Void] = if k == 0 { Result[Void, Void].Ok() } else { Result[Void, Void].Err() };
    erg s: Result[Void, Void] = case k { 0 => Result[Void, Void].Err(), _ => { Result[Void, Void].Ok(); }, };
    return case dat s { Result.Ok() => r, Result.Err() => Result[Void, Void].Err(), };
}
verb main() -> Int {
    erg x = pick(k: 1);
    return case dat x { Result.Ok() => 1, Result.Err() => 2, };
}";

/// `?` over a `Result[Void, Void]` in a verb that returns one.
const PROPAGATED: &str =
    "verb step(erg k: Int) -> Result[Void, Void] { if k == 0 { return Ok(); } return Err(); }
verb both(erg k: Int) -> Result[Void, Void] {
    step(k: 0)?;
    step(k: k)?;
    return Ok();
}
verb main() -> Int {
    erg x = both(k: 0);
    erg y = both(k: 1);
    erg a: Int = case dat x { Result.Ok() => 1, Result.Err() => 2, };
    erg b: Int = case dat y { Result.Ok() => 1, Result.Err() => 2, };
    return a * 10 + b;
}";

/// An `Option[Void]` as a field, a result, an argument handed over and observed, and a local.
const OPTION_OF_VOID: &str = "struct H { o: Option[Void], n: Int, }
verb make(erg k: Int) -> Option[Void] {
    if k == 0 { return Option[Void].None; }
    return Option[Void].Some();
}
verb given(dat o: Option[Void]) -> Int { return case dat o { Option.Some() => 1, Option.None => 2, }; }
verb seen(abs o: Option[Void]) -> Int { return case abs o { Option.Some() => 1, Option.None => 2, }; }
verb main() -> Int {
    erg h = H { o: make(k: 1), n: 0, };
    erg a: Int = seen(o: abs h.o);
    erg m = make(k: 0);
    erg b: Int = given(o: dat m);
    erg l: Option[Void] = Option[Void].Some();
    erg c: Int = case dat l { Option.Some() => 1, Option.None => 2, };
    return a * 100 + b * 10 + c;
}";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn build(label: &str, backend: &str, source: &str) -> (std::process::Output, std::path::PathBuf) {
    let root = std::env::temp_dir()
        .join(format!("actus-void-slots-{label}-{backend}-{}", unique_suffix()));
    let input = root.with_extension("act");
    let binary = root.with_extension("bin");
    fs::write(&input, source).expect("write fixture");
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--backend", backend, "--emit", "exe", "-o"])
        .arg(&binary)
        .output()
        .expect("start the build");
    let _ = fs::remove_file(input);
    (output, binary)
}

/// Builds `source` on every back end and asserts that the program ends with `expected`.
fn assert_runs(label: &str, source: &str, expected: i32) {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let (output, binary) = build(label, backend, source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{label} on {backend}: {stderr}");
        let status = Command::new(&binary).status().expect("run the program");
        let _ = fs::remove_file(binary);
        assert_eq!(status.code(), Some(expected), "{label} on {backend}");
    }
}

/// REQ-CG-0056, REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn a_result_with_a_void_payload_is_built_without_an_argument_and_matched() {
    assert_runs("result", RESULT, 12);
}

/// REQ-CG-0056, REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn a_contextual_constructor_of_a_void_payload_is_built_and_propagated() {
    assert_runs("contextual", CONTEXTUAL, 37);
}

/// REQ-CG-0056, REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn an_option_and_declared_enums_with_a_void_slot_are_built_and_matched() {
    assert_runs("enums", ENUMS, 59);
}

/// REQ-CG-0056, REQ-TYPE-0057, REQ-TYPE-0058
#[test]
fn the_slots_beside_a_void_slot_hold_their_arguments() {
    assert_runs("mixed", MIXED, 13);
}

/// REQ-TYPE-0057, REQ-OWN-0106
#[test]
fn a_call_without_a_result_in_a_void_slot_is_an_analyzer_error_on_every_back_end() {
    for backend in [LLVM, CRANELIFT].into_iter().flatten() {
        let (output, binary) = build("void-call", backend, VOID_CALL);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{backend}: the build must fail");
        assert!(stderr.contains("error[E1141]"), "{backend}: {stderr}");
        assert!(stderr.contains("`complete` returns nothing"), "{backend}: {stderr}");
        assert!(!stderr.to_lowercase().contains("internal"), "{backend}: {stderr}");
        assert!(!binary.exists(), "{backend}: nothing may be built");
    }
}

/// The exit status keeps the low eight bits of what `main` returns.
fn low_byte(value: i32) -> i32 {
    value & 0xff
}

/// `Result[Void, Void]` stores no payload, so it is its tag in
/// every place that holds it; the constructor built an aggregate, and the program failed to
/// build or stopped when it ran.
/// REQ-CG-0056
#[test]
fn an_enum_that_stores_no_payload_is_its_tag_in_every_place() {
    let programs = [
        ("tag-ret", RETURNED, 95),
        ("tag-roles", ROLES, 7),
        ("tag-field", FIELD, 32),
        ("tag-opt", IN_OPTION, 412),
        ("tag-nested", NESTED, 412),
        ("tag-arr", ELEMENTS, 121),
        ("tag-enumpay", PAYLOADS, 45),
        ("tag-user", DECLARED, 1212),
        ("tag-if", ARM_VALUES, 2),
        ("tag-try", PROPAGATED, 12),
        ("tag-optvoid", OPTION_OF_VOID, 121),
    ];
    for (label, source, expected) in programs {
        assert_runs(label, source, low_byte(expected));
    }
}
