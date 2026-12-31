//! A body is judged once as it is written, and again in the unit of its module, when its unit is
//! lowered and in each instance of a generic verb: every judgement takes the callees that the first
//! one found (ADR-0148).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints};

/// The role `Weigh`, which a box performs through the `A` that it holds.
const BOXED: &str = r#"import { open std::boxed, };
struct A { n: Int, }
role Weigh { verb weigh(abs self: Self) -> Int; }
perform Weigh for A { verb weigh(abs self: A) -> Int { return self.n; } }
meta effect("allocation")
verb main() -> Int {
    erg r = run();
    return case dat r { Result.Ok(code) => code, Result.Err(_) => 98, };
}
"#;

/// Runs `verbs` and a verb `run` with the body `body`, which can make boxes.
fn assert_boxed(label: &str, verbs: &str, body: &str, expected: &str) {
    let main = format!(
        "{BOXED}{verbs}\nmeta effect(\"allocation\")\n\
         verb run() -> Result[Int, BoxedError] {{\n{body}\nreturn Ok(0);\n}}\n"
    );
    assert_project_prints(label, &[("src/main.act", &main)], expected);
}

/// The instance of a generic verb takes the method of the bound that its own type performs, and
/// each unit that calls the verb has an instance of its own type.
/// REQ-CG-0096, REQ-CG-0035
#[test]
fn an_instance_takes_the_method_that_its_type_performs() {
    let weighing = "open role Weigh { verb weigh(abs self: Self) -> Int; }\n\
        open verb twice[T: Weigh](abs x: T) -> Int { return weigh(self: abs x) * 2; }\n";
    let unit = |by: u16| {
        format!(
            "import {{ gen, }};\nstruct Held {{ n: Int, }}\n\
             perform gen::Weigh for Held {{\n\
             verb weigh(abs self: Held) -> Int {{ return self.n + {by}; }}\n}}\n\
             open verb run() -> Int {{\n\
             erg held = Held {{ n: 1, }}; return gen::twice(x: abs held);\n}}\n"
        )
    };
    let main = "import { one, two, };\nverb main() -> Int {\n\
        println(int: one::run()); println(int: two::run()); return 0;\n}\n";
    let (one, two) = (unit(100), unit(200));
    let files = [
        ("src/main.act", main),
        ("src/gen/gen.act", weighing),
        ("src/one/one.act", &one),
        ("src/two/two.act", &two),
    ];
    assert_project_prints("units", &files, "202 402");
}

/// The method of a bound is the one that the contents of a box perform.
/// REQ-CG-0096, REQ-STD-0020
#[test]
fn an_instance_for_a_box_takes_the_method_of_its_contents() {
    assert_boxed(
        "contents",
        "verb heavier[T: Weigh](abs left: T, abs right: T) -> Int {\n\
         return weigh(self: abs left) * 100 + weigh(self: abs right);\n}",
        "erg a = box(value: dat A { n: 11, })?;\nerg b = box(value: dat A { n: 22, })?;\n\
         println(int: heavier[Boxed[A]](left: abs a, right: abs b));\n\
         println(int: heavier(left: abs b, right: abs a));",
        "1122 2211",
    );
    assert_boxed(
        "parameter",
        "verb inside[T: Weigh](abs b: Boxed[T]) -> Int { return weigh(self: abs b) + 1; }",
        "erg a = box(value: dat A { n: 11, })?;\nprintln(int: inside[A](b: abs a));",
        "12",
    );
}

/// The program that imports a module performs its own role, with a method of the same name, for a
/// type of the module. A call in the module names what it named before: the verb, or the method of
/// the module's role.
/// REQ-CG-0096, REQ-MOD-0028
#[test]
fn a_call_in_a_module_does_not_change_with_the_program_that_imports_it() {
    let main = |role: &str| {
        format!(
            "import {{ lib, }};\nrole {role} {{ verb tell(abs self: Self) -> Int; }}\n\
             perform {role} for lib::A {{\n\
             verb tell(abs self: lib::A) -> Int {{ return self.n + 100; }}\n}}\n\
             verb main() -> Int {{\nerg a = lib::A {{ n: 1, }};\n\
             println(int: lib::plain(a: abs a));\nreturn 0;\n}}\n"
        )
    };
    let library = |tells: &str| {
        format!(
            "open struct A {{ n: Int, }}\n{tells}\n\
             open verb plain(abs a: A) -> Int {{ return tell(self: abs a); }}\n"
        )
    };
    let verb = library("open verb tell(abs self: A) -> Int { return self.n + 1; }");
    let files = [("src/main.act", &*main("Tell")), ("src/lib/lib.act", &*verb)];
    assert_project_prints("verb", &files, "2");
    let method = library(
        "open role First { verb tell(abs self: Self) -> Int; }\n\
         perform First for A { verb tell(abs self: A) -> Int { return self.n + 10; } }",
    );
    let files = [("src/main.act", &*main("Second")), ("src/lib/lib.act", &*method)];
    assert_project_prints("method", &files, "11");
}

/// Each instance calls the instances for its own types, at every depth, whatever the name of the
/// generic verb looks like.
/// REQ-CG-0096, REQ-CG-0035
#[test]
fn an_instance_calls_the_instances_for_its_own_types() {
    let source = r#"
struct P { n: Int, }
struct Pair[A, B] { a: A, b: B, }
verb pair[A, B](dat a: A, dat b: B) -> Pair[A, B] { return Pair[A, B] { a: a, b: b, }; }
verb Deep[T](dat t: T) -> Option[Pair[T, Int]] { return Option[Pair[T, Int]].Some(pair(a: dat t, b: 7)); }
verb turned[A, B](dat a: A, dat b: B) -> Pair[Pair[B, A], Int] {
    return pair(a: pair(a: dat b, b: dat a), b: 1);
}
verb main() -> Int {
    erg s = turned(a: P { n: 3, }, b: 4);
    println(int: s.a.a);
    println(int: s.a.b.n);
    erg five = Deep(t: 5);
    case dat five { Option.Some(p) => { println(int: p.a + p.b); }, Option.None => { }, };
    erg truth = Deep[Bool](t: true);
    case dat truth { Option.Some(p) => { println(int: p.b); }, Option.None => { }, };
    return 0;
}
"#;
    assert_prints("nested", source, "4 3 12 7");
}

/// A type that a program declares is not the type parameter of its name: an instance gives another
/// verb the declared type.
/// REQ-CG-0035, REQ-CG-0096
#[test]
fn a_declared_type_with_the_name_of_a_type_parameter_stays_itself() {
    let source = r#"
struct T { n: Int, }
struct Keep[X] { x: X, n: Int, }
verb made(erg n: Int) -> T { return T { n: n, }; }
verb hold[X](dat x: X) -> Keep[X] { return Keep[X] { x: x, n: 1, }; }
verb outer[T](dat t: T) -> T {
    erg k = hold(x: dat made(n: 5));
    println(int: k.x.n);
    return t;
}
verb main() -> Int {
    println(int: outer(t: 8));
    return 0;
}
"#;
    assert_prints("declared", source, "5 8");
}
