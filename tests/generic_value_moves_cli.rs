//! Inside a generic verb a value whose type is a type parameter moves like an aggregate
//! (ADR-0126, REQ-OWN-0037): the body is checked once, for the worst case, a `T` that holds a
//! resource. A plain struct field that received such a value did not move it, and a field of
//! type `T` could be moved out of a generic struct, so `check` accepted both and `build` stopped
//! with the internal error "semantic validation invariant violated" once `T` was a struct (bug
//! #238). These tests drive the CLI so that the diagnostic code and the exit status are part of
//! the contract.
#![cfg(unix)]

use std::fs;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests running in parallel
/// never share a temporary file.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Runs `actus <command>` on `source` and returns its output.
fn run(command: &str, label: &str, source: &str) -> Output {
    let root =
        std::env::temp_dir().join(format!("actus-generic-moves-{label}-{}", unique_suffix()));
    let input = root.with_extension("act");
    fs::write(&input, source).expect("write fixture");
    let mut arguments = vec![command.to_owned(), input.to_str().unwrap().to_owned()];
    if command == "build" {
        let binary = root.with_extension("bin");
        arguments.extend(["--emit".to_owned(), "exe".to_owned(), "-o".to_owned()]);
        arguments.push(binary.to_str().unwrap().to_owned());
    }
    let output =
        Command::new(env!("CARGO_BIN_EXE_actus")).args(&arguments).output().expect("start actus");
    let _ = fs::remove_file(&input);
    let _ = fs::remove_file(root.with_extension("bin"));
    output
}

/// A struct, a generic struct with a plain field and an `erg` field of type `T`, and generic
/// verbs that take and observe a `T`.
const PRELUDE: &str = "struct S { a: Int, }\n\
     struct G[T] { v: T, n: Int, }\n\
     struct H[T] { erg v: T, n: Int, }\n\
     verb take[T](dat t: T) { }\n\
     verb look[T](abs t: T) { }\n";

/// The program with `PRELUDE`, the generic verb `generic` and a `main` that calls it with `S`.
fn program(generic: &str, call: &str) -> String {
    format!("{PRELUDE}{generic}\nverb main() -> Int {{ {call} return 0; }}\n")
}

/// The part of the `E1010` of a plain field taken out of its owner that every wording of it
/// shares: the field `v` it names, as an invalid `dat` argument or as a value field of `x`.
const FIELD_MOVE: &str = "v`";

/// Asserts that `check` and `build` both reject `source` with `code` and `message`, as an
/// ordinary diagnostic and never as an internal error.
fn assert_rejected(label: &str, source: &str, code: &str, message: &str) {
    for command in ["check", "build"] {
        let output = run(command, label, source);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{label} ({command}): must be rejected");
        assert!(stderr.contains(&format!("error[{code}]")), "{label} ({command}): {stderr}");
        assert!(stderr.contains(message), "{label} ({command}): {stderr}");
        assert!(!stderr.contains("internal compiler error"), "{label} ({command}): {stderr}");
    }
}

/// A value of type `T` that a plain struct field or an assignment received has moved: a second
/// use of it is `E1005`, at `check` and at `build`, whatever `T` is instantiated with.
///
/// REQ-OWN-0037, REQ-OWN-0029, BUG-0238
#[test]
fn a_type_parameter_value_moves_into_a_plain_struct_field() {
    for (label, generic, call) in [
        (
            "two-literals",
            "verb g[T](dat t: T) { erg x = G[T] { v: t, n: 1, }; erg y = G[T] { v: t, n: 2, }; }",
            "g[S](t: dat S { a: 1, });",
        ),
        (
            "literal-then-argument",
            "verb g[T](dat t: T) { erg x = G[T] { v: t, n: 1, }; take[T](t: dat t); }",
            "g[S](t: dat S { a: 1, });",
        ),
        (
            "assigned",
            "verb g[T](dat t: T, dat u: T) { erg y = u; y = t; take[T](t: dat t); }",
            "g[S](t: dat S { a: 1, }, u: dat S { a: 2, });",
        ),
        (
            "scalar-instance",
            "verb g[T](dat t: T) { erg x = G[T] { v: t, n: 1, }; erg y = G[T] { v: t, n: 2, }; }",
            "g[Int](t: dat 1);",
        ),
    ] {
        assert_rejected(label, &program(generic, call), "E1005", "use of moved binding `t`");
    }
}

/// A plain field of type `T` is not an owner of its own, so it is not moved out of a generic
/// struct: an owning binding, an assignment, a `return`, an enum payload and a struct field that
/// take it are `E1010`, as for a plain field of a struct type. Through an `abs` view the read is
/// the `E1010` of a value read through a view.
///
/// REQ-OWN-0083, REQ-OWN-0037, REQ-OWN-0020, REQ-VIEW-0037, BUG-0238
#[test]
fn a_plain_field_of_type_parameter_type_is_not_moved_out() {
    let owned = "g[S](x: dat G[S] { v: S { a: 1, }, n: 2, });";
    for (label, generic, message) in [
        ("binding", "verb g[T](dat x: G[T]) { erg a = x.v; }", FIELD_MOVE),
        ("return", "verb g[T](dat x: G[T]) -> T { return x.v; }", FIELD_MOVE),
        ("payload", "verb g[T](dat x: G[T]) { erg o = Option[T].Some(x.v); }", FIELD_MOVE),
        ("struct-field", "verb g[T](dat x: G[T]) { erg y = G[T] { v: x.v, n: 1, }; }", FIELD_MOVE),
    ] {
        assert_rejected(label, &program(generic, owned), "E1010", message);
    }
    let viewed = "erg x = G[S] { v: S { a: 1, }, n: 2, }; g[S](x: abs x);";
    assert_rejected(
        "abs-view",
        &program("verb g[T](abs x: G[T]) { erg a = x.v; }", viewed),
        "E1010",
        "cannot read `x.v` by value through an `abs` view",
    );
    let assigned = "g[S](x: dat G[S] { v: S { a: 1, }, n: 2, }, u: dat S { a: 3, });";
    assert_rejected(
        "assignment",
        &program("verb g[T](dat x: G[T], dat u: T) { erg a = u; a = x.v; }", assigned),
        "E1010",
        FIELD_MOVE,
    );
}

/// What the rule leaves alone: an `erg` field of type `T` moves out, a plain field of type `T`
/// is observed with `abs`, a scalar field is read twice, and one `T` value goes into one field.
///
/// REQ-OWN-0083, REQ-OWN-0037, REQ-OWN-0022, REQ-OWN-0030, BUG-0238
#[test]
fn a_type_parameter_value_is_still_moved_once_and_observed() {
    for (label, generic, call) in [
        (
            "erg-field",
            "verb g[T](dat x: H[T]) { erg a = x.v; take[T](t: dat a); }",
            "g[S](x: dat H[S] { v: S { a: 1, }, n: 2, });",
        ),
        (
            "abs-read",
            "verb g[T](dat x: G[T]) { look[T](t: abs x.v); erg n = x.n; erg m = x.n; \
             take[G[T]](t: dat x); }",
            "g[S](x: dat G[S] { v: S { a: 1, }, n: 2, });",
        ),
        (
            "one-field",
            "verb g[T](dat t: T) -> G[T] { return G[T] { v: t, n: 1, }; }",
            "erg x = g[S](t: dat S { a: 1, }); println(int: x.n);",
        ),
    ] {
        let output = run("check", label, &program(generic, call));
        assert!(output.status.success(), "{label}: {}", String::from_utf8_lossy(&output.stderr));
    }
}

/// An element of type `T`, or a plain field of type `T` of an element, is not read by value
/// through an `abs` view (`E1010`) or an `ins` loan (`E1082`), as for an element of a struct
/// type, whatever `T` is instantiated with. `T` is not known to be a copy type, so the message
/// offers no `copy(value: abs ..)`. Observing the element with `abs` stays accepted.
///
/// REQ-OWN-0086, REQ-OWN-0037, REQ-VIEW-0037, BUG-0255
#[test]
fn an_element_of_type_parameter_type_is_not_read_by_value_through_a_view() {
    let viewed = "erg xs: Array[S, 2] = Array[S, 2](); erg s = first[S](xs: abs xs); \
                  println(int: s.a);";
    for (label, generic, call, code, message) in [
        (
            "abs-return",
            "verb first[T](abs xs: Array[T, 2]) -> T { return xs[0]; }",
            viewed,
            "E1010",
            "cannot read `xs[0]` by value through an `abs` view",
        ),
        (
            "abs-scalar-instance",
            "verb first[T](abs xs: Array[T, 2]) -> T { return xs[0]; }",
            "erg xs: Array[Int, 2] = Array[Int, 2](); println(int: first[Int](xs: abs xs));",
            "E1010",
            "cannot read `xs[0]` by value through an `abs` view",
        ),
        (
            "abs-binding",
            "verb first[T](abs xs: Array[T, 2]) { erg a = xs[1]; }",
            "erg xs: Array[S, 2] = Array[S, 2](); first[S](xs: abs xs);",
            "E1010",
            "cannot read `xs[1]` by value through an `abs` view",
        ),
        (
            "abs-element-field",
            "verb first[T](abs xs: Array[G[T], 2]) { erg a = xs[0].v; }",
            "erg xs: Array[G[S], 2] = Array[G[S], 2](); first[S](xs: abs xs);",
            "E1010",
            "cannot read `xs[0].v` by value through an `abs` view",
        ),
        (
            "ins-return",
            "verb first[T](ins xs: Array[T, 2]) -> T { return xs[0]; }",
            "erg xs: Array[S, 2] = Array[S, 2](); erg s = first[S](xs: ins xs); \
             println(int: s.a);",
            "E1082",
            "cannot read `xs[0]` by value through an `ins` loan",
        ),
    ] {
        let source = program(generic, call);
        assert_rejected(label, &source, code, message);
        let stderr = String::from_utf8_lossy(&run("check", label, &source).stderr).into_owned();
        assert!(!stderr.contains("copy(value:"), "{label}: {stderr}");
    }
    let observed = program(
        "verb first[T](abs xs: Array[T, 2]) { look[T](t: abs xs[0]); }",
        "erg xs: Array[S, 2] = Array[S, 2](); first[S](xs: abs xs);",
    );
    let output = run("check", "abs-observed", &observed);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

/// An element of type `T`, or a plain field of type `T` of an element, is not moved out of an
/// array the verb owns: the array keeps releasing its elements, so the move is the `E1010` of a
/// move out of an array element, as for an element of a struct type, whatever `T` is
/// instantiated with. Observing the element, replacing it in place and moving the whole array
/// stay accepted.
///
/// REQ-OWN-0087, REQ-OWN-0037, REQ-OWN-0031, BUG-0257
#[test]
fn an_element_of_type_parameter_type_is_not_moved_out_of_an_owned_array() {
    let owned = "erg xs: Array[S, 2] = Array[S, 2](); first[S](xs: dat xs);";
    for (label, generic, call, path) in [
        ("owned-return", "verb first[T](dat xs: Array[T, 2]) -> T { return xs[0]; }", "", "xs[0]"),
        (
            "owned-scalar-instance",
            "verb first[T](dat xs: Array[T, 2]) -> T { return xs[0]; }",
            "erg xs: Array[Int, 2] = Array[Int, 2](); println(int: first[Int](xs: dat xs));",
            "xs[0]",
        ),
        ("owned-binding", "verb first[T](dat xs: Array[T, 2]) { erg a = xs[1]; }", "", "xs[1]"),
        (
            "owned-payload",
            "verb first[T](dat xs: Array[T, 2]) { erg o = Option[T].Some(xs[0]); }",
            "",
            "xs[0]",
        ),
        (
            "owned-argument",
            "verb first[T](dat xs: Array[T, 2]) { take[T](t: dat xs[0]); }",
            "",
            "xs[0]",
        ),
        (
            "owned-element-field",
            "verb first[T](dat xs: Array[G[T], 2]) { erg a = xs[0].v; }",
            "erg xs: Array[G[S], 2] = Array[G[S], 2](); first[S](xs: dat xs);",
            "xs[0].v",
        ),
    ] {
        let call = if call.is_empty() { owned } else { call };
        let message = format!("cannot move `{path}` out of an array element");
        assert_rejected(label, &program(generic, call), "E1010", &message);
    }
    let kept = program(
        "verb first[T](dat xs: Array[T, 2], dat t: T) { look[T](t: abs xs[0]); xs[1] = t; \
         take[Array[T, 2]](t: dat xs); }",
        "erg xs: Array[S, 2] = Array[S, 2](); first[S](xs: dat xs, t: dat S { a: 1, });",
    );
    let output = run("check", "owned-kept", &kept);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
