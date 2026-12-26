//! A performance belongs to its role and its type, whichever module writes it: every module that
//! knows both can use it, in each of the four ways that a program names a performance. Every
//! program runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_project_prints, check_error};

/// `Cell` performs `Tell` in its own module, and nothing says `open`.
const LIB: &str = "\"\"\"A library.\"\"\"
open role Tell { verb tell(abs self: Self) -> Int; }
open struct Cell { n: u64, }
perform Tell for Cell { verb tell(abs self: Cell) -> Int { return 900 + self.n as Int; } }
open verb show[T: Tell](abs t: T) -> Int { return tell(self: abs t) * 10; }
open verb seen(abs t: dynamic Tell) -> Int { return tell(self: abs t) * 100; }
";

/// The four ways, with the types and the verbs named by the path `lib`.
fn four_ways(lib: &str) -> String {
    format!(
        "verb four() -> Int {{
    erg c = {lib}Cell {{ n: 4u64, }};
    println(int: {lib}show(t: abs c));
    println(int: {lib}show[{lib}Cell](t: abs c));
    println(int: tell(self: abs c));
    println(int: {lib}seen(t: abs c));
    return 0;
}}
"
    )
}

/// REQ-MOD-0027
#[test]
fn a_program_knows_what_a_module_performs() {
    for (label, import, lib) in
        [("namespace", "lib", "lib::"), ("alias", "lib as l", "l::"), ("opened", "open lib", "")]
    {
        let main = format!(
            "import {{ {import}, }};\n{}verb main() -> Int {{ return four(); }}\n",
            four_ways(lib)
        );
        let files = [("src/main.act", main.as_str()), ("src/lib/lib.act", LIB)];
        assert_project_prints(label, &files, "9040 9040 904 90400");
    }
}

/// A module that imports the library, and one that a facade opens.
///
/// REQ-MOD-0027
#[test]
fn a_module_knows_what_another_module_performs() {
    let user = format!("\"\"\"A user.\"\"\"\nimport {{ lib, }};\nopen {}", four_ways("lib::"));
    let main = "import { user, };\nverb main() -> Int { return user::four(); }\n";
    let files = [("src/main.act", main), ("src/user/user.act", &user), ("src/lib/lib.act", LIB)];
    assert_project_prints("module", &files, "9040 9040 904 90400");
    let files = [
        ("src/main.act", main),
        ("src/user/user.act", &user),
        ("src/lib/lib.act", "open inner;\n"),
        ("src/lib/inner/inner.act", LIB),
    ];
    assert_project_prints("child", &files, "9040 9040 904 90400");
}

/// The role, the type, the performance and the generic verb are in four modules, and the program
/// gives the type.
///
/// REQ-MOD-0027, REQ-MOD-0028
#[test]
fn the_role_the_type_and_the_performance_are_in_three_modules() {
    let role = "\"\"\"A role.\"\"\"\nopen role Tell { verb tell(abs self: Self) -> Int; }\n";
    let cell = "\"\"\"A type.\"\"\"\nopen struct Cell { n: Int, }\n";
    let perform = "\"\"\"A performance.\"\"\"\nimport { part, cell, };\n\
        perform part::Tell for cell::Cell { verb tell(abs self: cell::Cell) -> Int { return self.n + 40; } }\n\
        open verb go() -> Int { return 1; }\n";
    let generic = "\"\"\"A verb.\"\"\"\nimport { part, };\n\
        open verb show[T: part::Tell](abs t: T) -> Int { return tell(self: abs t) * 10; }\n\
        open verb seen(abs t: dynamic part::Tell) -> Int { return tell(self: abs t) * 100; }\n";
    let main = "import { cell, generic, deed, };\nverb main() -> Int {\n\
        erg c = cell::Cell { n: 2, };\n\
        println(int: deed::go()); println(int: generic::show(t: abs c)); println(int: generic::seen(t: abs c));\n\
        return 0; }\n";
    let files = [
        ("src/main.act", main),
        ("src/part/part.act", role),
        ("src/cell/cell.act", cell),
        ("src/deed/deed.act", perform),
        ("src/generic/generic.act", generic),
    ];
    assert_project_prints("three-modules", &files, "1 420 4200");
}

/// A performance of a role that the program cannot name is not one that it knows.
///
/// REQ-MOD-0027
#[test]
fn a_private_role_is_performed_in_its_module_only() {
    let lib = "\"\"\"A library.\"\"\"\nrole Tell { verb tell(abs self: Self) -> Int; }\n\
        open struct Cell { n: Int, }\n\
        perform Tell for Cell { verb tell(abs self: Cell) -> Int { return self.n; } }\n\
        open verb own(abs c: Cell) -> Int { return tell(self: abs c); }\n";
    let main = |value: &str| {
        format!(
            "import {{ lib, }};\nverb main() -> Int {{ erg c = lib::Cell {{ n: 4, }}; println(int: {value}); return 0; }}\n"
        )
    };
    let inside = main("lib::own(c: abs c)");
    let files = [("src/main.act", inside.as_str()), ("src/lib/lib.act", lib)];
    assert_project_prints("private-role", &files, "4");
    let outside = main("tell(self: abs c)");
    let error = check_error(&[("src/main.act", outside.as_str()), ("src/lib/lib.act", lib)]);
    assert!(error.contains("src/main.act: error[E1069]"), "{error}");
}

/// Two modules that perform one role for one type say so, in whichever of them it is missed.
///
/// REQ-MOD-0027, REQ-TYPE-0028
#[test]
fn a_second_performance_of_another_module_is_found() {
    let again = "\"\"\"Again.\"\"\"\nimport { lib, };\n\
        perform lib::Tell for lib::Cell { verb tell(abs self: lib::Cell) -> Int { return 1; } }\n\
        open verb go() -> Int { return 1; }\n";
    let main = "import { again, };\nverb main() -> Int { return again::go(); }\n";
    let error = check_error(&[
        ("src/main.act", main),
        ("src/again/again.act", again),
        ("src/lib/lib.act", LIB),
    ]);
    assert!(error.contains("error[E1156]"), "{error}");
}

/// Two modules perform one role for one generic type, each with a type argument of its own.
///
/// REQ-MOD-0013, REQ-MOD-0027
#[test]
fn a_type_argument_of_a_module_makes_a_performance_its_own() {
    let parts = "\"\"\"Parts.\"\"\"
open struct Held[T] { erg v: T, }
open role Tell { verb tell(abs self: Self) -> Int; }
";
    let user = |number: &str, field: &str| {
        format!(
            "\"\"\"A user.\"\"\"
import {{ parts, }};
struct Own {{ {field}, erg b: Buffer, }}
perform parts::Tell for parts::Held[Own] {{ verb tell(abs self: parts::Held[Own]) -> Int {{ return {number}; }} }}
perform parts::Tell for Option[parts::Held[Own]] {{ verb tell(abs self: Option[parts::Held[Own]]) -> Int {{ return {number} + 1; }} }}
perform Drop for parts::Held[Own] {{ verb drop(ins self: parts::Held[Own]) {{ println(int: {number} + 2); }} }}
open verb go() -> Int {{
    erg o = parts::Held[Own] {{ v: Own {{ n: 4, b: Buffer[2], }}, }};
    erg n = tell(self: abs o);
    erg p = Option[parts::Held[Own]].Some(o);
    return n * 100 + tell(self: abs p);
}}
"
        )
    };
    let (one, two) =
        (user("10", "n: Int"), user("20", "n: Int, m: u64").replace("n: 4,", "n: 4, m: 1u64,"));
    let main = "import { one, two, };\nverb main() -> Int { println(int: one::go()); println(int: two::go()); return 0; }\n";
    assert_project_prints(
        "own-argument",
        &[
            ("src/main.act", main),
            ("src/one/one.act", one.as_str()),
            ("src/two/two.act", two.as_str()),
            ("src/parts/parts.act", parts),
        ],
        "12 1011 22 2021",
    );
}

/// A module and the program perform the roles of a module for a type that owns its page and for
/// one that observes it. Each way to call a performance takes the one of the type, and the end of
/// a holder runs the contract of its own type.
///
/// REQ-TYPE-0089, REQ-CLEAN-0102, REQ-MOD-0027
/// GitHub issue #383
#[test]
fn a_holder_that_observes_has_the_performances_of_its_own_type() {
    let lib = "\"\"\"Holders.\"\"\"
open role See { verb see(abs self: Self) -> Int; }
open role Take { verb take(dat self: Self) -> Int; }
open struct Page { b: Buffer, n: Int, }
open struct Hold[T] { v: T, }
perform See for Hold[Page] { verb see(abs self: Hold[Page]) -> Int { return self.v.n; } }
perform See for Hold[abs Page] { verb see(abs self: Hold[abs Page]) -> Int { return self.v.n * 100; } }
perform Take for Hold[abs Page] { verb take(dat self: Hold[abs Page]) -> Int { return self.v.n + 1; } }
perform Drop for Hold[abs Page] { verb drop(ins self: Hold[abs Page]) { println(int: 0 - self.v.n); } }
open verb mk(erg n: Int) -> Page { return Page { b: Buffer[n], n: n, }; }
open verb show[T: See](abs t: T) -> Int { return see(self: abs t) * 10; }
open verb seen(abs t: dynamic See) -> Int { return see(self: abs t) + 1; }
";
    let main = "import { lib, };
perform lib::Take for lib::Hold[lib::Page] { verb take(dat self: lib::Hold[lib::Page]) -> Int { return self.v.n + 2; } }
verb main() -> Int {
    erg p = lib::mk(n: 5);
    erg owns = lib::Hold[lib::Page] { v: lib::mk(n: 6), };
    erg sees = lib::Hold[abs lib::Page] { v: p, };
    println(int: see(self: abs owns)); println(int: see(self: abs sees));
    println(int: lib::show(t: abs owns)); println(int: lib::show(t: abs sees));
    println(int: lib::seen(t: abs owns)); println(int: lib::seen(t: abs sees));
    println(int: take(self: dat owns)); println(int: take(self: dat sees));
    println(int: p.n);
    return 0;
}
";
    let files = [("src/main.act", main), ("src/lib/lib.act", lib)];
    assert_project_prints("observing-holder", &files, "6 500 60 5000 7 501 8 -5 6 5");
}
