//! A role is performed for a type once (REQ-TYPE-0028, BUG-0191): a second performance of one
//! role for one type, in the same file or in another module, defines the one action of that
//! participant twice and is rejected at `check` with `E1156`, naming the role, the type and both
//! places. One role performed for two types and two roles performed for one type stay valid, also
//! when the types or the roles share a name.

#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MANIFEST: &str =
    "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";

fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(files: &[(&str, &str)]) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-duplicate-performance-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("create the project");
    fs::write(root.join("Actus.toml"), MANIFEST).expect("write the manifest");
    for (path, content) in files {
        let path = root.join("src").join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, content).expect("write fixture file");
    }
    root
}

fn actus(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

fn backends() -> Vec<&'static str> {
    let mut backends = Vec::new();
    if cfg!(feature = "llvm") {
        backends.push("llvm");
    }
    if cfg!(feature = "cranelift") {
        backends.push("cranelift");
    }
    backends
}

/// The error text of `check --strict`, which must fail.
fn rejected(root: &Path) -> String {
    let check = actus(root, &["check", "--strict"]);
    assert!(!check.status.success(), "the project was accepted");
    String::from_utf8_lossy(&check.stderr).into_owned()
}

/// Checks the project and runs it on every back end; returns the exit status.
fn run_everywhere(root: &Path) -> i32 {
    let check = actus(root, &["check", "--strict"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));
    let statuses = backends()
        .into_iter()
        .map(|backend| {
            actus(root, &["run", "--backend", backend]).status.code().expect("the program exits")
        })
        .collect::<Vec<_>>();
    assert!(statuses.windows(2).all(|pair| pair[0] == pair[1]), "backends disagree: {statuses:?}");
    statuses[0]
}

const ROLE: &str = "\"\"\"A role to speak.\"\"\"\nrole Speak {\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}\n\n";
const THING: &str = "\"\"\"A thing.\"\"\"\nstruct X {\n    \"\"\"Count.\"\"\"\n    v: Int,\n}\n\n";

fn performance(role: &str, target: &str, value: i32) -> String {
    format!(
        "\"\"\"{target} speaks {value}.\"\"\"\nperform {role} for {target} {{\n    \"\"\"Speaks {value}.\"\"\"\n    verb speak(abs self: {target}) -> Int {{ return {value}; }}\n}}\n\n"
    )
}

/// REQ-TYPE-0028, BUG-0191
#[test]
fn two_performances_of_one_role_for_one_type_in_a_file_are_rejected_at_check() {
    let main = format!(
        "{ROLE}{THING}{}{}\"\"\"Runs it.\"\"\"\nverb main() -> Int {{\n    erg x = X {{ v: 0 }};\n    return speak(self: abs x);\n}}\n",
        performance("Speak", "X", 1),
        performance("Speak", "X", 2),
    );
    let root = project(&[("main.act", &main)]);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1156]")
            && stderr.contains("role `Speak` is performed for `X` twice, both in this file"),
        "{stderr}"
    );
    let build = actus(&root, &["build"]);
    assert!(!build.status.success());
    let _ = fs::remove_dir_all(root);
}

/// REQ-TYPE-0028, BUG-0191
#[test]
fn a_performance_of_the_program_and_one_of_a_module_for_one_role_and_type_are_rejected() {
    let roles = "\"\"\"A role to speak.\"\"\"\nopen role Speak {\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}\n";
    let module = "import r;\n\n\"\"\"A thing.\"\"\"\nopen struct X {\n    \"\"\"Count.\"\"\"\n    v: Int,\n}\n\n\"\"\"X speaks one.\"\"\"\nopen perform r::Speak for X {\n    \"\"\"Speaks one.\"\"\"\n    verb speak(abs self: X) -> Int { return 1; }\n}\n\n\"\"\"Makes an X.\"\"\"\nopen verb make() -> X { return X { v: 0 }; }\n\n\"\"\"Asks a speaker.\"\"\"\nopen verb say(abs who: dynamic r::Speak) -> Int { return speak(self: abs who); }\n";
    let main = "import a;\nimport r;\n\n\"\"\"The program performs the same role for the same type again.\"\"\"\nperform r::Speak for a::X {\n    \"\"\"Speaks two.\"\"\"\n    verb speak(abs self: a::X) -> Int { return 2; }\n}\n\n\"\"\"Runs it.\"\"\"\nverb main() -> Int {\n    erg x: a::X = a::make();\n    return a::say(who: abs x);\n}\n";
    let root = project(&[("main.act", main), ("a/a.act", module), ("r/r.act", roles)]);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1156]")
            && stderr.contains(
                "role `Speak` is performed for `X` twice, in module `a` and in the program"
            ),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
}

/// A contract of the program for a type whose module has one: the module's ran and the one of the
/// program was left out.
/// REQ-CLEAN-0104
/// GitHub issue #391
#[test]
fn a_drop_contract_of_the_program_beside_the_one_of_a_module_is_rejected() {
    let contract = |target: &str, number: i32| {
        format!(
            "\"\"\"Ends {target}.\"\"\"\nperform Drop for {target} {{\n    \"\"\"Writes {number}.\"\"\"\n    verb drop(ins self: {target}) {{ println(int: {number}); }}\n}}\n\n"
        )
    };
    let module = format!(
        "\"\"\"A thing.\"\"\"\nopen struct X[T] {{\n    \"\"\"Count.\"\"\"\n    v: Int,\n}}\n\n{}\"\"\"Makes an X.\"\"\"\nopen verb make() -> X[Int] {{ return X[Int] {{ v: 0 }}; }}\n",
        contract("X[Int]", 1)
    );
    let main = |target: &str| {
        format!(
            "import a;\n\n{}\"\"\"Runs it.\"\"\"\nverb main() -> Int {{\n    erg x = a::make();\n    return x.v;\n}}\n",
            contract(target, 2)
        )
    };
    let root = project(&[("main.act", &main("a::X[Int]")), ("a/a.act", &module)]);
    let stderr = rejected(&root);
    assert!(
        stderr.contains("error[E1156]")
            && stderr.contains("role `Drop` is performed for `X[Int]` twice, in module `a`"),
        "{stderr}"
    );
    let _ = fs::remove_dir_all(root);
    let root = project(&[("main.act", &main("a::X[Bool]")), ("a/a.act", &module)]);
    assert_eq!(run_everywhere(&root), 0);
    let _ = fs::remove_dir_all(root);
}

/// A module declares no role `Drop` either, also when a second module has one and when the program
/// uses none of them.
/// REQ-CLEAN-0106
/// GitHub issue #396
#[test]
fn a_module_that_declares_the_role_drop_is_rejected() {
    let role = "\"\"\"A role.\"\"\"\nopen role Drop {\n    \"\"\"Ends.\"\"\"\n    verb drop(ins self: Self);\n}\n";
    let main = "import a;\nimport r;\n\n\"\"\"Runs it.\"\"\"\nverb main() -> Int { return 0; }\n";
    let empty = "\"\"\"Does nothing.\"\"\"\nopen verb idle() { }\n";
    for (first, second, file) in [(empty, role, "r.act"), (role, role, "a.act")] {
        let root = project(&[("main.act", main), ("a/a.act", first), ("r/r.act", second)]);
        let stderr = rejected(&root);
        assert!(
            stderr.contains(&format!("{file}: error[E1055]"))
                && stderr.contains("the language declares the role `Drop`"),
            "{stderr}"
        );
        let _ = fs::remove_dir_all(root);
    }
}

/// REQ-TYPE-0028
#[test]
fn one_role_performed_for_two_types_is_accepted() {
    let other =
        "\"\"\"Another thing.\"\"\"\nstruct Y {\n    \"\"\"Count.\"\"\"\n    v: Int,\n}\n\n";
    let main = format!(
        "{ROLE}{THING}{other}{}{}\"\"\"Runs it.\"\"\"\nverb main() -> Int {{\n    erg x = X {{ v: 0 }};\n    erg y = Y {{ v: 0 }};\n    return speak(self: abs x) + speak(self: abs y);\n}}\n",
        performance("Speak", "X", 1),
        performance("Speak", "Y", 2),
    );
    let root = project(&[("main.act", &main)]);
    assert_eq!(run_everywhere(&root), 3);
    let _ = fs::remove_dir_all(root);
}

/// REQ-TYPE-0028
#[test]
fn one_role_performed_for_two_instances_of_a_generic_type_is_accepted() {
    let pair = "\"\"\"A generic thing.\"\"\"\nstruct Pair[T] {\n    \"\"\"First.\"\"\"\n    first: T,\n}\n\n";
    let main = format!(
        "{ROLE}{pair}{}{}\"\"\"Runs it.\"\"\"\nverb main() -> Int {{\n    erg p = Pair[Int] {{ first: 0 }};\n    erg q = Pair[Bool] {{ first: true }};\n    return speak(self: abs p) + speak(self: abs q);\n}}\n",
        performance("Speak", "Pair[Int]", 1),
        performance("Speak", "Pair[Bool]", 2),
    );
    let root = project(&[("main.act", &main)]);
    assert_eq!(run_everywhere(&root), 3);
    let _ = fs::remove_dir_all(root);
}

/// REQ-TYPE-0028
#[test]
fn a_second_performance_for_one_instance_of_a_generic_type_is_rejected() {
    let pair = "\"\"\"A generic thing.\"\"\"\nstruct Pair[T] {\n    \"\"\"First.\"\"\"\n    first: T,\n}\n\n";
    let main = format!(
        "{ROLE}{pair}{}{}\"\"\"Runs it.\"\"\"\nverb main() -> Int {{\n    return 0;\n}}\n",
        performance("Speak", "Pair[Int]", 1),
        performance("Speak", "Pair[Int]", 2),
    );
    let root = project(&[("main.act", &main)]);
    let stderr = rejected(&root);
    assert!(stderr.contains("error[E1156]") && stderr.contains("`Pair[Int]`"), "{stderr}");
    let _ = fs::remove_dir_all(root);
}

/// REQ-TYPE-0028, REQ-MOD-0013
#[test]
fn two_roles_of_one_name_performed_for_one_type_are_accepted() {
    let role = |owner: &str| {
        format!(
            "\"\"\"Role of {owner}.\"\"\"\nopen role Speak {{\n    \"\"\"Speaks a number.\"\"\"\n    verb speak(abs self: Self) -> Int;\n}}\n\n\"\"\"Says through the role of {owner}.\"\"\"\nopen verb say(abs who: dynamic Speak) -> Int {{\n    return speak(self: abs who);\n}}\n"
        )
    };
    let main = "import wire_home;\nimport wire_work;\n\n\"\"\"A dog of the program.\"\"\"\nstruct Dog {\n    \"\"\"Count.\"\"\"\n    n: Int,\n}\n\n\"\"\"The dog speaks as the home role asks.\"\"\"\nperform wire_home::Speak for Dog {\n    \"\"\"Speaks ten.\"\"\"\n    verb speak(abs self: Dog) -> Int { return 10; }\n}\n\n\"\"\"The dog speaks as the work role asks.\"\"\"\nperform wire_work::Speak for Dog {\n    \"\"\"Speaks twenty.\"\"\"\n    verb speak(abs self: Dog) -> Int { return 20; }\n}\n\n\"\"\"Dispatches the dog through both roles.\"\"\"\nverb main() -> Int {\n    erg dog = Dog { n: 1 };\n    return wire_home::say(who: abs dog) + wire_work::say(who: abs dog);\n}\n";
    let root = project(&[
        ("main.act", main),
        ("wire_home/wire_home.act", &role("home")),
        ("wire_work/wire_work.act", &role("work")),
    ]);
    assert_eq!(run_everywhere(&root), 30);
    let _ = fs::remove_dir_all(root);
}

/// A verb that a `perform` block of another module holds beside the verbs of its role: the module
/// that writes it judges its types.
/// REQ-TYPE-0098
/// GitHub issue #401
#[test]
fn a_further_verb_of_another_module_names_types_like_a_free_verb() {
    let page = |further: &str| {
        format!(
            "open struct Page {{ n: Int, }}\nstruct Hidden {{ n: Int, }}\n\
             open role See {{ verb see(abs self: Self) -> Int; }}\n\
             perform See for Page {{ verb see(abs self: Page) -> Int {{ return self.n; }} {further} }}\n"
        )
    };
    let main = "import { open page };\nverb main() -> Int { erg p = Page { n: 7, }; \
                return see(self: abs p); }\n";
    let hidden = page("verb more(abs self: Page, abs h: Hidden) -> Int { return h.n; }");
    let root = project(&[("main.act", main), ("page/page.act", &hidden)]);
    for backend in backends() {
        let run = actus(&root, &["run", "--backend", backend]);
        assert_eq!(run.status.code(), Some(7), "{}", String::from_utf8_lossy(&run.stderr));
    }
    let _ = fs::remove_dir_all(&root);
    let unknown = page("verb more(abs self: Page, erg k: Nowhere) { }");
    let root = project(&[("main.act", main), ("page/page.act", &unknown)]);
    let error = rejected(&root);
    assert!(error.contains("error[E1023]") && error.contains("page.act"), "{error}");
    let _ = fs::remove_dir_all(&root);
}
