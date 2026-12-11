//! Verbs of one name in two modules are two verbs, and a call names one of
//! them by the import and the path that it is written with (REQ-MOD-0008,
//! REQ-MOD-0026, ADR-0141): whatever else the verbs have in common, the one
//! that the call does not name takes no part in it.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

/// A project of `main` and the modules `a` and `m`, removed when the test ends.
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Project {
    fn new(main: &str, a: &str, m: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("actus-verb-coexistence-{}-{next}", std::process::id());
        let root = std::env::temp_dir().join(name);
        for (path, text) in [
            ("Actus.toml", MANIFEST),
            ("src/main.act", main),
            ("src/a/a.act", "open body;\n"),
            ("src/a/body.act", a),
            ("src/m/m.act", "open body;\n"),
            ("src/m/body.act", m),
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text).expect("write file");
        }
        Self(root)
    }

    fn actus(&self, arguments: &[&str]) -> Output {
        let root: &Path = &self.0;
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(root)
            .output()
            .expect("run actus")
    }

    fn check(&self) -> (bool, String) {
        let output = self.actus(&["check"]);
        (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
    }

    /// Checks the project and runs it on every back end that is built in.
    fn run(&self, label: &str) -> String {
        let (accepted, errors) = self.check();
        assert!(accepted, "{label}: {errors}");
        let mut printed = Vec::new();
        for (backend, built) in
            [("llvm", cfg!(feature = "llvm")), ("cranelift", cfg!(feature = "cranelift"))]
        {
            if built {
                let output = self.actus(&["run", "--backend", backend]);
                let errors = String::from_utf8_lossy(&output.stderr).into_owned();
                assert_eq!(output.status.code(), Some(0), "{label} on {backend}: {errors}");
                printed.push(String::from_utf8_lossy(&output.stdout).replace('\n', " "));
            }
        }
        assert!(printed.windows(2).all(|pair| pair[0] == pair[1]), "{label}: {printed:?}");
        printed.pop().expect("a back end is built in")
    }
}

/// An unqualified call is the one of the verb that the module opens, selects or declares, and a
/// qualified one is the one of the module that its path names, whatever the parameters, the roles
/// and the results of the two verbs are.
///
/// REQ-MOD-0026, REQ-MOD-0008
#[test]
fn a_call_names_the_verb_of_its_import_and_its_path() {
    let calls =
        "verb main() -> Int { println(int: go(x: 3)); println(int: m::go(v: 5)); return 0; }";
    let a = "open verb go(erg x: Int) -> Int { return x + 1; }";
    let m = "open verb go(erg v: Int) -> Int { return v * 10; }";
    for (label, main, a, m, expected) in [
        ("parameters", format!("import {{ open a, m, }}; {calls}"), a, m, "4 50 "),
        ("order", format!("import {{ m, open a, }}; {calls}"), a, m, "4 50 "),
        ("selected", format!("import {{ a {{ go }}, m, }}; {calls}"), a, m, "4 50 "),
        (
            "own verb",
            format!("import {{ m, }}; verb go(erg x: Int) -> Int {{ return x + 2; }} {calls}"),
            a,
            m,
            "5 50 ",
        ),
        (
            "a private verb",
            "import { open a, m, }; verb step(erg n: Int) -> Int { return n + 7; } \
             verb main() -> Int { println(int: step(n: 1)); println(int: side(n: 1)); \
             println(int: m::go(n: 1)); return 0; }"
                .to_owned(),
            "verb step(abs a: Int) -> Int { return a; } open verb side(erg n: Int) -> Int { return n + step(a: abs n); }",
            "verb side(abs b: Int) -> Int { return b; } open verb go(erg n: Int) -> Int { return side(b: abs n) * 9; }",
            "8 2 9 ",
        ),
        (
            "results",
            "import { open a, m, }; verb main() -> Int { erg x: Int = go(n: 2); erg b = m::go(n: 4); \
             println(int: x); println(int: buffer_length(buffer: abs b)); return 0; }"
                .to_owned(),
            "open verb go(erg n: Int) -> Int { return n; }",
            "open verb go(erg n: Int) -> Buffer { return Buffer[n]; }",
            "2 4 ",
        ),
        (
            "none",
            "import { open a, m, }; verb main() -> Int { go(n: 2); println(int: m::go(n: 4)); return 0; }"
                .to_owned(),
            "open verb go(erg n: Int) { println(int: n); }",
            "open verb go(erg n: Int) -> Int { return n; }",
            "2 4 ",
        ),
        (
            "generic",
            "import { open a, m, }; verb main() -> Int { println(int: go[Int](x: dat 3)); \
             println(int: m::go[Int](y: dat 5)); println(int: go(x: dat 4)); return 0; }"
                .to_owned(),
            "open verb go[T](dat x: T) -> Int { return 1; }",
            "open verb go[U](dat y: U) -> Int { return 2; }",
            "1 2 1 ",
        ),
    ] {
        assert_eq!(Project::new(&main, a, m).run(label), expected, "{label}");
    }
}

/// A method that a type of the program performs calls the verbs of the program, also when a
/// generic verb of another module, which has verbs of the same names, calls the method.
///
/// REQ-MOD-0026
#[test]
fn a_method_that_another_module_calls_names_the_verbs_of_its_own_module() {
    let main = "import { a, }; verb step(erg n: Int) -> Int { return n + 1; } \
        struct Walker { at: Int, } \
        perform a::Walk for Walker { verb walk(abs self: Walker) -> Int { return step(n: self.at); } } \
        verb main() -> Int { erg w = Walker { at: 4, }; println(int: a::twice(of: abs w)); return 0; }";
    let a = "open role Walk { verb walk(abs self: Self) -> Int; } \
        verb step(abs by: Int) -> Int { return by * 100; } \
        open verb twice[T: Walk](abs of: T) -> Int { return walk(self: abs of) + step(by: abs 2); }";
    assert_eq!(Project::new(main, a, "open verb unused() {}").run("method"), "205 ");
}

/// A path that leads to no verb of its module is not answered by a verb of another one.
///
/// REQ-MOD-0026
#[test]
fn a_path_is_not_answered_by_a_verb_of_another_module() {
    let only = "verb only(erg n: Int) -> Int { return n; }";
    let calls = "verb main() -> Int { return m::only(n: 1); }";
    for (main, a) in [
        (format!("import {{ open a, m, }}; {calls}"), format!("open {only}")),
        (format!("import {{ m, }}; {only} {calls}"), "open verb unused() {}".to_owned()),
    ] {
        let (accepted, errors) = Project::new(&main, &a, "open verb other() {}").check();
        assert!(!accepted && errors.contains("unknown verb `m::only`"), "{main}: {errors}");
    }
}

/// The signature of a verb names the types of the module that declares it, also in a program that
/// reaches the verb through another module and declares a type of the same name.
///
/// REQ-MOD-0026, REQ-TYPE-0027
#[test]
fn a_signature_names_the_types_of_the_module_that_declares_it() {
    let main = "import { m, }; struct Row { n: Int, } \
        verb main() -> Int { erg r = Row { n: 3, }; println(int: r.n + m::width()); return 0; }";
    let a =
        "open struct Row[T] { v: T, } open verb wide() -> Row[Int] { return Row[Int] { v: 4, }; }";
    let m = "import { open a, }; open verb width() -> Int { erg r = wide(); return r.v; } \
        open verb row() -> Row[Int] { return wide(); }";
    assert_eq!(Project::new(main, a, m).run("signature"), "7 ");
}
