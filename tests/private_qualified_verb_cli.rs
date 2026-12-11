//! A verb that is not `open` in a module is reported as private (E1109) when
//! another module calls it qualified, instead of as an unknown verb (E1069).
//! `check` and `build` agree.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const FACADE: &str =
    "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n";
const API: &str = "\"\"\"Returns the constant 1.\"\"\"\nverb helper() -> Int { return 1; }\n\"\"\"Return the fixed integer value 2 for the qualified call fixture.\"\"\" open verb shown() -> Int { return 2; }\nconst K: Int = 3;\n";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, main: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("actus-private-qualified-{name}-{}", unique_suffix()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("src/m")).expect("create fixture");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"private-qualified\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    )
    .expect("write manifest");
    fs::write(root.join("Actus.lock"), "lockfile_version = 4\nruntime = \"core\"\npackage = []\n")
        .expect("write lockfile");
    fs::write(root.join("src/main.act"), main).expect("write main");
    fs::write(root.join("src/m/m.act"), FACADE).expect("write facade");
    fs::write(root.join("src/m/api.act"), API).expect("write api");
    root
}

fn actus(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(root)
        .output()
        .expect("run actus")
}

/// Runs `check` and `build`, returning each command's success and stderr.
fn both(root: &Path) -> Vec<(bool, String)> {
    [
        vec!["check", "--strict", "src/main.act"],
        vec!["build", "--strict", "--emit", "exe", "-o", "main.bin", "src/main.act"],
    ]
    .iter()
    .map(|command| {
        let output = actus(root, command);
        (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
    })
    .collect()
}

#[test]
fn private_verb_called_qualified_is_private_not_unknown() {
    let root = project(
        "verb",
        "import m; \"\"\"Entry point that returns the result of helper in module m.\"\"\"\nverb main() -> Int {\n    return m::helper();\n}\n",
    );
    for (success, stderr) in both(&root) {
        assert!(!success, "{stderr}");
        assert!(stderr.contains("error[E1109] at 3:12:"), "{stderr}");
        assert!(stderr.contains("private declaration `helper` from module `m`"), "{stderr}");
        assert!(stderr.contains("mark `helper` as `open`"), "{stderr}");
        assert!(!stderr.contains("E1069") && !stderr.contains("unknown verb"), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn private_constant_read_qualified_is_private_not_undeclared() {
    let root = project(
        "constant",
        "import m; \"\"\"Entry point that returns the constant K of module m.\"\"\"\nverb main() -> Int {\n    return m::K;\n}\n",
    );
    for (success, stderr) in both(&root) {
        assert!(!success, "{stderr}");
        assert!(stderr.contains("error[E1109] at 3:12:"), "{stderr}");
        assert!(stderr.contains("private declaration `K` from module `m`"), "{stderr}");
        assert!(!stderr.contains("E1003"), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn nonexistent_qualified_verb_is_still_unknown() {
    let root = project(
        "missing",
        "import m; \"\"\"Entry point that calls the verb nothing of module m, which is declared without exposing it.\"\"\"\nverb main() -> Int {\n    return m::nothing();\n}\n",
    );
    for (success, stderr) in both(&root) {
        assert!(!success, "{stderr}");
        assert!(stderr.contains("error[E1069] at 3:12:"), "{stderr}");
        assert!(stderr.contains("unknown verb `m::nothing`"), "{stderr}");
        assert!(!stderr.contains("E1109"), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

#[test]
fn open_verb_called_qualified_builds() {
    let root = project(
        "open",
        "import m; \"\"\"Entry point that returns the result of shown in module m minus 2.\"\"\"\nverb main() -> Int {\n    return m::shown() - 2;\n}\n",
    );
    for (success, stderr) in both(&root) {
        assert!(success, "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

/// Only the importer's own namespace is stripped: `other::helper` names no
/// imported module, so it stays an unknown verb even though `m` has a private
/// `helper`. (Two modules cannot both declare `helper`, E1110, so a
/// same-name open verb in a second module is not expressible.)
#[test]
fn private_name_behind_an_unrelated_qualifier_is_still_unknown() {
    let root = project(
        "unrelated",
        "import m; \"\"\"Entry point that calls helper in the module other, which the test expects to be unreachable from here.\"\"\"\nverb main() -> Int {\n    return other::helper();\n}\n",
    );
    for (success, stderr) in both(&root) {
        assert!(!success, "{stderr}");
        assert!(stderr.contains("error[E1069] at 3:12:"), "{stderr}");
        assert!(stderr.contains("unknown verb `other::helper`"), "{stderr}");
        assert!(!stderr.contains("E1109"), "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

/// A private declaration is reported wherever a verb or a performed method names it.
/// REQ-MOD-0020
#[test]
fn a_private_verb_is_private_in_every_block_of_every_method() {
    let text = "import m;\n\"\"\"A number.\"\"\"\nstruct N { \"\"\"The number.\"\"\" n: Int, }\n\
        \"\"\"Two actions on a number.\"\"\"\nrole Two { \"\"\"The first.\"\"\" verb first(abs self: Self) -> Int; \
        \"\"\"The second.\"\"\" verb second(abs self: Self) -> Int; }\n\
        \"\"\"The two actions.\"\"\"\nperform Two for N {\n\
        \"\"\"Returns the number.\"\"\" verb first(abs self: N) -> Int { return self.n; }\n\
        \"\"\"Returns a number.\"\"\" verb second(abs self: N) -> Int { return SECOND; }\n}\n\
        \"\"\"Entry point that returns a number.\"\"\"\nverb main() -> Int { erg k = 3; \
        if k == 1 { return 1; } else if k == 2 { return ELSE_IF; } else if CONDITION { return 2; } return 0; }\n";
    let program = |changes: [&str; 3]| {
        text.replace("SECOND", changes[0])
            .replace("ELSE_IF", changes[1])
            .replace("CONDITION", changes[2])
    };
    for (label, changes) in [
        ("method", ["m::helper()", "4", "k == 3"]),
        ("else-if", ["4", "m::helper()", "k == 3"]),
        ("condition", ["4", "4", "m::helper() == 3"]),
        ("length", ["buffer_length(buffer: abs Buffer[m::K])", "4", "k == 3"]),
        ("method-type", ["m::Hidden { n: 4, }.n", "4", "k == 3"]),
        ("else-if-type", ["4", "m::Hidden { n: 4, }.n", "k == 3"]),
    ] {
        let root = project(label, &program(changes));
        let hidden = "\"\"\"A number.\"\"\"\nstruct Hidden { \"\"\"The number.\"\"\" n: Int, }\n";
        fs::write(root.join("src/m/hidden.act"), hidden).expect("write hidden");
        for (success, stderr) in both(&root) {
            assert!(!success, "{label}: {stderr}");
            assert!(stderr.contains("error[E1109]"), "{label}: {stderr}");
        }
        fs::remove_dir_all(root).expect("remove fixture");
    }
    let root = project("accepted", &program(["m::shown()", "m::shown()", "m::shown() == 3"]));
    for (success, stderr) in both(&root) {
        assert!(success, "{stderr}");
    }
    fs::remove_dir_all(root).expect("remove fixture");
}

/// A name means the binding in scope that has it, wherever it stands: the private constant
/// `hidden` of the module is not meant.
/// REQ-MOD-0020
#[test]
fn a_binding_has_its_name_whatever_a_module_keeps_private() {
    let text = "import m;\n\"\"\"A number.\"\"\"\nstruct N { \"\"\"The number.\"\"\" n: Int, }\n\
        \"\"\"Two actions on a number.\"\"\"\nrole Two { \"\"\"The first.\"\"\" verb first(abs self: Self) -> Int; \
        \"\"\"The second.\"\"\" verb second(abs self: Self, erg hidden: Int) -> Int; }\n\
        \"\"\"The two actions.\"\"\"\nperform Two for N {\n\
        \"\"\"Returns the number.\"\"\" verb first(abs self: N) -> Int { return self.n; }\n\
        \"\"\"Returns the other.\"\"\" verb second(abs self: N, erg hidden: Int) -> Int { return hidden; }\n}\n\
        \"\"\"The length of a row.\"\"\"\nverb length[hidden: Usize](abs row: Array[Int, hidden]) -> Int \
        { erg total = 0; for erg i: Int in 0..(hidden as Int) { total += row[i]; } return total; }\n\
        \"\"\"The same value.\"\"\"\nverb same[Secret](dat value: Secret) -> Secret { return value; }\n\
        \"\"\"Returns the number of the choice.\"\"\"\nverb chosen(abs o: Option[Int]) -> Int \
        { return case abs o { Option.Some(hidden) if hidden > 1 => hidden, _ => 0, }; }\n\
        \"\"\"Entry point that returns a number.\"\"\"\nverb main() -> Int { erg k = 3; erg o = Option[Int].Some(4); \
        erg n = N { n: 1, }; \
        if k == 1 { return 1; } else if k == 3 { erg hidden = 1; k += hidden; } \
        for erg hidden: Int in 0..2 { k += hidden; } \
        { erg hidden = 3; erg b = Buffer[hidden]; k += buffer_length(buffer: abs b) + hidden; } \
        return k + chosen(o: abs o) + second(self: abs n, hidden: 2) + same(value: 1) SCOPE; }\n";
    let secret = "\"\"\"A number.\"\"\"\nstruct Secret { \"\"\"The number.\"\"\" n: Int, }\n\
        \"\"\"A number.\"\"\"\nconst hidden: Int = 5;\n";
    for (label, scope, accepted) in [("own", "", true), ("outside", "+ hidden", false)] {
        let root = project(label, &text.replace("SCOPE", scope));
        fs::write(root.join("src/m/secret.act"), secret).expect("write secret");
        for (success, stderr) in both(&root) {
            assert_eq!(success, accepted, "{label}: {stderr}");
            assert_eq!(stderr.contains("error[E1109]"), !accepted, "{label}: {stderr}");
        }
        fs::remove_dir_all(root).expect("remove fixture");
    }
}
