//! A verb under `meta bounded`, `meta stack_limit` or `meta realtime` reaches no recursive path,
//! in whichever module the path goes on (ADR-0149): a module is a unit of naming, not a boundary
//! of an action.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// The contract, the code that a recursive path of a verb with it is reported by, and the build
/// section of the project. No target has the machine proof of `stack_limit` yet (ADR-0103), so a
/// verb of that row without a recursive path is reported by [`UNPROVED`].
const CONTRACTS: &[(&str, &str, &str)] = &[
    ("meta bounded(max_iterations: 9u32)", "E1130", ""),
    ("meta stack_limit(bytes: 4096u32)", "E1858", ""),
    ("meta realtime", "E1129", ""),
];
/// The code of a `stack_limit` that no back end proves, which is reported after a recursive path.
const UNPROVED: &str = "E1863";
const MAIN: &str = "import { a, };\nverb main() -> Int {\n    return a::ping(n: 3);\n}\n";

/// A directory of a project, removed when the test ends.
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What `actus check` writes about the project of `files`, where `contract` stands for `META`,
/// and whether it accepts it.
fn check(label: &str, (contract, build): (&str, &str), files: &[(&str, &str)]) -> (bool, String) {
    let root = std::env::temp_dir().join(format!("actus-paths-{}-{label}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let project = Project(root);
    let manifest = format!(
        "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n{build}"
    );
    let lock = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";
    let all = [("Actus.toml", manifest.as_str()), ("Actus.lock", lock)];
    for (path, text) in all.into_iter().chain(files.iter().copied()) {
        let path = project.0.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text.replace("META", contract)).expect("write file");
    }
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(&project.0)
        .output()
        .expect("run actus");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

/// Three modules, where the last one calls `end`.
fn chain(end: &str) -> [(&'static str, String); 7] {
    let verb = |name: &str, imports: &str, call: &str| {
        format!(
            "{imports}META\nopen verb {name}(erg n: Int) -> Int {{\n    if n < 1 {{ return 0; }}\n    \
             return {call};\n}}\n"
        )
    };
    let own = "META\nopen verb leaf(erg n: Int) -> Int {\n    return n;\n}\n";
    let last = verb("pang", "import { a, };\n", end);
    [
        ("src/main.act", MAIN.to_owned()),
        ("src/a/a.act", "open verbs;\n".to_owned()),
        ("src/a/verbs.act", verb("ping", "import { b, };\n", "b::pong(n: n - 1)") + own),
        ("src/b/b.act", "open verbs;\n".to_owned()),
        ("src/b/verbs.act", verb("pong", "import { c, };\n", "c::pang(n: n - 1)")),
        ("src/c/c.act", "open verbs;\n".to_owned()),
        ("src/c/verbs.act", last),
    ]
}

/// REQ-EFF-0006, REQ-EFF-0012
#[test]
fn a_path_that_returns_from_another_module_is_recursive() {
    for &(contract, code, build) in CONTRACTS {
        for (end, recursive) in [("a::ping(n: n - 1)", true), ("a::leaf(n: n - 1)", false)] {
            let files = chain(end);
            let files = files.iter().map(|(path, text)| (*path, text.as_str())).collect::<Vec<_>>();
            let (accepted, errors) = check("chain", (contract, build), &files);
            let unproved = !recursive && code == "E1858";
            assert_eq!(accepted, !recursive && !unproved, "{contract} {end}: {errors}");
            assert_eq!(errors.contains(UNPROVED), unproved, "{contract} {end}: {errors}");
            assert_eq!(errors.contains(code), recursive, "{contract} {end}: {errors}");
        }
    }
}

/// The end of an owner is an action of the verb in which it ends: its drop contract, which calls a
/// verb of another module here. Where the path is not recursive, the drop contract and that verb
/// declare the contract too, as every callee of a verb with a budget does.
///
/// REQ-EFF-0008
#[test]
fn the_end_of_an_owner_is_a_step_of_a_path() {
    let verbs = "open struct Node {\n    erg id: Int,\n}\nopen perform Drop for Node {\n    \
                 DECLAREDverb drop(ins self: Node) {\n        b::CALL(n: self.id);\n    }\n}\nMETA\nopen \
                 verb ping(erg n: Int) -> Int {\n    erg node = Node { id: n, };\n    return node.id;\n}\n";
    let ends = "open verb again(erg n: Int) {\n    if n > 0 { again(n: n - 1); }\n}\nDECLAREDopen verb \
                once(erg n: Int) {\n    if n > 9 { }\n}\n";
    for &(contract, code, build) in CONTRACTS {
        for (call, recursive, declared) in [("again", true, ""), ("once", false, "META\n")] {
            let verbs = verbs.replace("CALL", call).replace("DECLARED", declared);
            let verbs = format!("import {{ b, }};\n{verbs}");
            let ends = ends.replace("DECLARED", declared);
            let files = [
                ("src/main.act", MAIN),
                ("src/a/a.act", "open verbs;\n"),
                ("src/a/verbs.act", verbs.as_str()),
                ("src/b/b.act", "open verbs;\n"),
                ("src/b/verbs.act", ends.as_str()),
            ];
            let (accepted, errors) = check("ends", (contract, build), &files);
            let unproved = !recursive && code == "E1858";
            assert_eq!(accepted, !recursive && !unproved, "{contract} {call}: {errors}");
            assert_eq!(errors.contains(UNPROVED), unproved, "{contract} {call}: {errors}");
            assert_eq!(errors.contains(code), recursive, "{contract} {call}: {errors}");
        }
    }
}

/// `helper` hands a `TAKEN` to `run`, which `A` and `B` perform: the path goes on in the method of
/// that type, also where the role, the types and `helper` stand in a module of their own.
///
/// REQ-EFF-0004, REQ-EFF-0006
#[test]
fn a_program_has_the_same_paths_in_one_module_and_in_two() {
    let verbs = "OPENstruct A {\n    n: Int,\n}\nOPENstruct B {\n    n: Int,\n}\nOPENrole Run {\n    \
                 verb run(abs self: Self) -> Int;\n}\nOPENperform Run for A {\n    verb run(abs \
                 self: A) -> Int {\n        return self.n;\n    }\n}\nOPENperform Run for B {\n    \
                 verb run(abs self: B) -> Int {\n        return helper(x: self.n);\n    }\n}\n\
                 OPENverb helper(erg x: Int) -> Int {\n    erg made = TAKEN { n: x, };\n    return \
                 run(self: abs made);\n}\n";
    let main = "meta realtime\nverb top() -> Int {\n    return HELPER(x: 3);\n}\nverb main() -> Int {\n    \
                return top();\n}\n";
    for (taken, recursive) in [("A", false), ("B", true)] {
        let verbs = verbs.replace("TAKEN", taken);
        let one = verbs.replace("OPEN", "") + &main.replace("HELPER", "helper");
        let two = format!("import {{ a, }};\n{}", main.replace("HELPER", "a::helper"));
        let shared = verbs.replace("OPEN", "open ");
        let one = [("src/main.act", one.as_str())];
        let two = [
            ("src/main.act", two.as_str()),
            ("src/a/a.act", "open verbs;\n"),
            ("src/a/verbs.act", shared.as_str()),
        ];
        for (label, files) in [("one", &one[..]), ("two", &two[..])] {
            let (accepted, errors) = check(label, ("", ""), files);
            assert_eq!(accepted, !recursive, "{label} {taken}: {errors}");
            assert_eq!(errors.contains("E1129"), recursive, "{label} {taken}: {errors}");
        }
    }
}
