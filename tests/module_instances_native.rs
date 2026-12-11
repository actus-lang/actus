//! A generic verb is one action for any type that it is given, also for a private one of another
//! module and for one whose name another module gives to a type of its own; the calls of its body
//! mean what they mean where they are written. Every program runs on every back end, under
//! valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, check_error};

/// Generic verbs that take an owner over, hold it, and look at it.
const LIB: &str = "\"\"\"A library.\"\"\"
open struct Held[T] { tag: Int, erg v: T, }
open verb end[T](dat v: T) -> Int { return 10; }
open verb hold[T](dat v: T) -> Held[T] { return Held[T] { tag: 3, v: v, }; }
open verb tag[T](abs h: Held[T]) -> Int { return h.tag; }
open verb some[T](dat v: T) -> Option[T] { return Option[T].Some(v); }
";

/// A module with a private `Cell` of three numbers and a drop contract, and one that uses it.
const USER: &str = "\"\"\"A user.\"\"\"
import { lib, };
struct Cell { more: u64, again: u64, n: Int, }
perform Drop for Cell { verb drop(ins self: Cell) { println(int: 0 - self.n); } }
verb make(erg n: Int) -> Cell { return Cell { more: 77777u64, again: 4u64, n: n, }; }
open verb own() -> Int {
    println(int: lib::end(v: dat make(n: 1)));
    erg h = lib::hold(v: dat make(n: 2));
    println(int: lib::tag(h: abs h) + h.v.n);
    erg o = lib::some(v: dat make(n: 3));
    return case abs o { Option.Some(c) => c.n, Option.None => 0, };
}
";

const PRINTED_BY_USER: &str = "-1 10 5 -3 -2 3";

/// REQ-MOD-0028
#[test]
fn an_instance_is_made_for_a_private_type_of_another_module() {
    let main = "import { user, };\nverb main() -> Int { println(int: user::own()); return 0; }\n";
    let files = [("src/main.act", main), ("src/user/user.act", USER), ("src/lib/lib.act", LIB)];
    assert_project_prints("private", &files, PRINTED_BY_USER);
}

/// The program and the module give their own `Cell` to the same generic verbs.
///
/// REQ-MOD-0028, REQ-TYPE-0026, REQ-TYPE-0027
#[test]
fn a_private_type_is_not_taken_for_a_type_of_the_program() {
    let main = "import { lib, user, };
struct Cell { n: Int, erg b: Buffer, }
perform Drop for Cell { verb drop(ins self: Cell) { println(int: 0 - 100 - self.n); } }
verb main() -> Int {
    println(int: user::own());
    erg c = Cell { n: 5, b: Buffer[4], };
    println(int: lib::end(v: dat c));
    erg h = lib::hold(v: dat Cell { n: 6, b: Buffer[4], });
    println(int: lib::tag(h: abs h) + h.v.n);
    return 0;
}
";
    let files = [("src/main.act", main), ("src/user/user.act", USER), ("src/lib/lib.act", LIB)];
    assert_project_prints("shared-name", &files, &format!("{PRINTED_BY_USER} -105 10 9 -106"));
}

/// Two modules that know nothing of each other give their private `Cell` to one library.
///
/// REQ-MOD-0028, REQ-TYPE-0026
#[test]
fn two_private_types_of_one_name_are_two_instances() {
    let other = "\"\"\"Another user.\"\"\"
import { lib, };
enum Cell { Full(Int), Empty, }
open verb own() -> Int {
    erg h = lib::hold(v: dat Cell.Full(8));
    return lib::tag(h: abs h) + case abs h.v { Cell.Full(n) => n, Cell.Empty => 0, };
}
";
    let main = "import { other, user, };
verb main() -> Int { println(int: other::own()); println(int: user::own()); return 0; }
";
    let files = [
        ("src/main.act", main),
        ("src/user/user.act", USER),
        ("src/other/other.act", other),
        ("src/lib/lib.act", LIB),
    ];
    assert_project_prints("two-private", &files, &format!("11 {PRINTED_BY_USER}"));
}

/// A type performs two roles that have a method of one name: the role that bounds the parameter
/// of a generic verb, or that a dynamic participant has, says which one is called.
///
/// REQ-MOD-0028, REQ-TYPE-0012
#[test]
fn a_call_names_the_method_of_the_role_that_its_verb_asks_for() {
    let program = "
role First { verb go(abs self: Self) -> Int; }
role Second { verb go(abs self: Self) -> Int; }
struct Cell { n: Int, }
perform First for Cell { verb go(abs self: Cell) -> Int { return self.n + 10; } }
perform Second for Cell { verb go(abs self: Cell) -> Int { return self.n + 20; } }
verb first[T: First](abs t: T) -> Int { return go(self: abs t); }
verb second[T: Second](abs t: T) -> Int { return go(self: abs t) * 2; }
verb both[A: First, B: Second](abs a: A, abs b: B) -> Int { return go(self: abs a) * 100 + go(self: abs b); }
verb seen(abs t: dynamic Second) -> Int { return go(self: abs t) * 3; }
verb main() -> Int {
    erg c = Cell { n: 1, };
    println(int: first(t: abs c)); println(int: second(t: abs c));
    println(int: both(a: abs c, b: abs c)); println(int: seen(t: abs c));
    return 0;
}
";
    assert_prints("two-roles", program, "11 42 1121 63");
}

/// The same with the roles, which share their name too, in two modules that do not know each
/// other. The program, which knows both, names none of them with a direct call.
///
/// REQ-MOD-0028, REQ-MOD-0013
#[test]
fn a_call_keeps_its_meaning_beside_a_role_that_its_module_does_not_know() {
    let role = |add: u32| {
        format!(
            "\"\"\"A role.\"\"\"\nimport {{ cell, }};\n\
             open role Tell {{ verb go(abs self: Self) -> Int; }}\n\
             perform Tell for cell::Cell {{ verb go(abs self: cell::Cell) -> Int {{ return self.n + {add}; }} }}\n\
             open verb show[T: Tell](abs t: T) -> Int {{ return go(self: abs t); }}\n\
             open verb own(abs c: cell::Cell) -> Int {{ return go(self: abs c) * 2; }}\n"
        )
    };
    let (left, right) = (role(10), role(20));
    let cell = "\"\"\"A type.\"\"\"\nopen struct Cell { n: Int, }\n";
    let main = |call: &str| {
        format!(
            "import {{ cell, left, right, }};\nverb main() -> Int {{\n\
             erg c = cell::Cell {{ n: 1, }};\n{call}\n\
             println(int: left::show(t: abs c)); println(int: right::show(t: abs c));\n\
             println(int: left::own(c: abs c)); println(int: right::own(c: abs c));\n\
             return 0; }}\n"
        )
    };
    let files = |main: &str| {
        [
            ("src/main.act", main.to_owned()),
            ("src/cell/cell.act", cell.to_owned()),
            ("src/left/left.act", left.clone()),
            ("src/right/right.act", right.clone()),
        ]
    };
    let accepted = files(&main(""));
    let accepted = accepted.each_ref().map(|(path, text)| (*path, text.as_str()));
    assert_project_prints("unknown-role", &accepted, "11 21 22 42");
    let rejected = files(&main("println(int: go(self: abs c));"));
    let error = check_error(&rejected.each_ref().map(|(path, text)| (*path, text.as_str())));
    assert!(error.contains("src/main.act: error[E1153]"), "{error}");
}
