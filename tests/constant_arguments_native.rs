//! The argument of a const parameter is any number that a `Usize` holds, 0 included (ADR-0072),
//! and an array has an element or more whoever gives it its capacity (ADR-0042). Every program
//! that runs does so on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_stops, check_error};

/// GitHub issue #359: 0 stands wherever the parameter is read.
/// REQ-TYPE-0082
#[test]
fn a_const_parameter_that_is_0_is_read_as_0() {
    let program = "
struct Box[N: Usize] { erg kept: Buffer, }
struct Named[N: Usize] { n: Int, }
enum Step[N: Usize] { Next(Int), Done, }
role Tell { verb tell(abs self: Self) -> Int; }
perform Tell for Named[0] { verb tell(abs self: Named[0]) -> Int { return self.n; } }
verb number[N: Usize]() -> Int { return N as Int; }
verb handed[M: Usize]() -> Int { return number[M]() * 10 + number[3](); }
verb turns[N: Usize]() -> Int {
    erg turned = 0;
    for erg turn: Usize in 0..N { turned += turn as Int + 1; }
    repeat erg turn: Usize in 0 .. N { turned += turn as Int + 1; }
    for erg turn: Usize in N..4 { turned += turn as Int; }
    return turned;
}
verb shifted[N: Usize]() -> Int { return ((9 as Usize << N) + (9 as Usize >> N)) as Int; }
verb read[N: Usize](abs numbers: Array[Int, 3]) -> Int { return numbers[N] + numbers[N as Int]; }
verb chosen[N: Usize]() -> Int {
    erg listed = case N { 0 => 50, _ => 60, };
    return listed + if N > 0 { 1 } else { 4 };
}
verb room[N: Usize]() -> Box[N] { return Box[N] { kept: Buffer[N as Int], }; }
verb filled[N: Usize]() -> Int {
    erg b = Buffer[N as Int];
    erg byte: u8 = 7u8;
    erg before = buffer_length(buffer: abs b);
    append(ins b, byte);
    return before * 100 + buffer_length(buffer: abs b) * 10 + b[0] as Int;
}
verb first[N: Usize]() -> Step[N] { return Step[N].Next(5); }
verb taken[N: Usize](abs s: Step[N]) -> Int {
    return case s { Step.Next(n) => n + N as Int, Step.Done => 1, };
}
verb main() -> Int {
    erg numbers = Array[Int, 3]();
    numbers[0] = 8;
    erg named = Named[0] { n: 6, };
    erg step = first[0]();
    erg boxed = room[0]();
    println(int: number[0]()); println(int: handed[0]());
    println(int: turns[0]()); println(int: shifted[0]());
    println(int: read[0](numbers: abs numbers)); println(int: chosen[0]());
    println(int: filled[0]()); println(int: buffer_length(buffer: abs boxed.kept));
    println(int: tell(self: abs named)); println(int: taken(s: abs step));
    return 0;
}
";
    assert_prints("const-argument-0", program, "0 3 6 18 16 54 17 0 6 5");
}

/// GitHub issue #359: what cannot be done with 0 is stopped by the check of the run, as for a 0
/// that the program computes.
/// REQ-TYPE-0082, REQ-CG-0066
#[test]
fn a_const_parameter_that_is_0_meets_the_checks_of_the_run() {
    let stopped = [
        ("(10 as Usize / N) as Int", "division by zero"),
        ("(10 as Usize % N) as Int", "division by zero"),
        ("ten / (N as Int)", "division by zero"),
        ("(N - 1) as Int", "integer overflow"),
        ("(1 as Usize << (N - 1)) as Int", "integer overflow"),
        ("Buffer[N as Int][0] as Int", "index out of bounds"),
    ];
    for (index, (value, message)) in stopped.into_iter().enumerate() {
        let body = match value.strip_prefix("Buffer[N as Int]") {
            Some(read) => format!("erg b = Buffer[N as Int]; return b{read};"),
            None => format!("return {value};"),
        };
        let source = format!(
            "verb given[N: Usize](erg ten: Int) -> Int {{ {body} }}\n\
             verb main() -> Int {{\n    println(int: 5);\n    println(int: given[0](ten: 10));\n    \
             return 0;\n}}\n"
        );
        assert_stops(&format!("const-argument-stop-{index}"), &source, ("5", message));
    }
}

/// GitHub issue #359: the message is at the place that gives the parameter 0 and names the
/// parameter that is the capacity.
/// REQ-TYPE-0083
#[test]
fn an_array_whose_capacity_is_a_const_parameter_is_rejected_for_0() {
    const BOX: &str = "struct Box[N: Usize] { erg a: Array[Int, N], }\n";
    const MADE: &str = "verb made[N: Usize]() -> Int { erg a = Array[Int, N](); return a[0]; }\n";
    for (declared, body, place, giver, capacity) in [
        (MADE, "return made[0]();", "2:29", "made", "N"),
        (
            "verb made[N: Usize]() -> Array[Int, N] { return Array[Int, N](); }\n",
            "erg a = made[0](); return 1;",
            "2:30",
            "made",
            "N",
        ),
        (
            "verb made[N: Usize]() -> Int { return size_of[Array[Int, N]]() as Int; }\n",
            "return made[0]();",
            "2:29",
            "made",
            "N",
        ),
        (
            "verb made[N: Usize]() -> Int { if N == 0 { return 9; } erg a = Array[Int, N](); return a[0]; }\n",
            "return made[0]();",
            "2:29",
            "made",
            "N",
        ),
        (
            BOX,
            "erg b: Option[Box[0]] = Option[Box[0]].None; return case b { Option.Some(_) => 1, Option.None => 2, };",
            "2:46",
            "Box",
            "N",
        ),
    ] {
        let main = format!("{declared}verb main() -> Int {{ {body} }}\n");
        let error = check_error(&[("src/main.act", &main)]);
        let expected = format!(
            "src/main.act: error[E1083] at {place}: `{giver}` gives an array the capacity \
             `{capacity}`, which is 0 here; an array holds an element or more"
        );
        assert!(error.contains(&expected), "{main}{error}");
    }
}

/// GitHub issue #359: the parameter is handed on through other declarations, in other modules.
/// REQ-TYPE-0083
#[test]
fn a_capacity_that_is_handed_on_is_rejected_for_0() {
    let library = r#""""Arrays that a const parameter sizes."""
"""An array."""
open struct Box[N: Usize] { """The elements.""" a: Array[Int, N], }
"""An array or nothing."""
open enum Slot[M: Usize] { """An array.""" Full(Box[M]), """Nothing.""" Empty, }
"""Makes an array."""
open verb made[N: Usize]() -> Int { erg a = Array[Int, N](); return a[0]; }
"""Hands `M` on."""
open verb handed[M: Usize]() -> Int { return made[M](); }
"""Reads no array."""
open verb read[M: Usize]() -> Int { return M as Int; }
"#;
    for (body, giver, capacity) in [
        ("verb f(abs s: Slot[0]) -> Int { return 1; }", "Slot", "M"),
        ("struct Kept { erg b: Option[Box[0]], }", "Box", "N"),
        ("verb f() -> Int { return handed[0](); }", "made", "N"),
        (
            "verb g[K: Usize]() -> Int { return handed[K](); } verb f() -> Int { return g[0](); }",
            "made",
            "N",
        ),
    ] {
        let main = format!(
            "import {{ open library }};\n{body}\nverb main() -> Int {{ return read[0](); }}\n"
        );
        let error = check_error(&[("src/main.act", &main), ("src/library.act", library)]);
        let expected = format!("`{giver}` gives an array the capacity `{capacity}`");
        assert!(error.contains("src/main.act: error[E1083] at 2:"), "{main}{error}");
        assert!(error.contains(&expected), "{main}{error}");
    }
}

/// A type whose const argument takes more than 32 bits is a type of its own in every name that the
/// program and its layouts give it: the instance, the method that performs a role for it, the
/// payload and the element. Each owner is released once.
/// REQ-TYPE-0082
#[test]
fn a_type_with_a_wide_const_argument_is_built_and_released() {
    let program = r#"
struct Kept[N: Usize] { erg bytes: Buffer, n: Int, }
struct Out[M: Usize] { erg kept: Kept[M], }
enum Slot[N: Usize] { Full(Kept[N]), Empty, }
role Tell { verb tell(abs self: Self) -> Int; }
perform Tell for Kept[4294967296] { verb tell(abs self: Kept[4294967296]) -> Int { return self.n; } }
perform Tell for Kept[0] { verb tell(abs self: Kept[0]) -> Int { return self.n + 1; } }
verb kept[N: Usize](erg n: Int) -> Kept[N] { return Kept[N] { bytes: Buffer[8], n: n, }; }
verb wide[N: Usize](abs k: Kept[N]) -> Int { return (N / 4294967296) as Int * 10 + k.n; }
verb full[N: Usize](dat k: Kept[N]) -> Slot[N] { return Slot[N].Full(k); }
verb same[T](dat value: T) -> T { return value; }
verb main() -> Int {
    erg first = kept[4294967296](n: 7);
    erg second = kept[0](n: 7);
    println(int: tell(self: abs first));
    println(int: tell(self: abs second));
    println(int: wide(k: abs first));
    println(int: wide[0](k: abs second));
    erg out = Out[8589934592] { kept: kept[8589934592](n: 5), };
    println(int: wide(k: abs out.kept));
    erg slot = full[4294967296](k: dat first);
    println(int: case slot { Slot.Full(k) => k.n, Slot.Empty => 0, });
    erg many = Array[Kept[4294967296], 2]();
    many[1] = same[Kept[4294967296]](value: dat kept[4294967296](n: 9));
    println(int: many[1].n + many[0].n);
    return 0;
}
"#;
    assert_prints("const-argument-wide", program, "7 8 17 7 25 7 9");
}

/// The message names the parameter that is the capacity and the number that it gets.
/// REQ-TYPE-0083
#[test]
fn a_capacity_that_no_array_has_is_named_at_the_place_that_gives_it() {
    let main = "verb made[N: Usize]() -> Int { erg a = Array[Int, N](); return a[0]; }\n\
                verb main() -> Int { return made[4294967296](); }\n";
    let error = check_error(&[("src/main.act", main)]);
    let expected = "src/main.act: error[E1083] at 2:29: `made` gives an array the capacity `N`, \
                    which is 4294967296 here; an array holds 4294967295 elements or fewer";
    assert!(error.contains(expected), "{error}");
}
