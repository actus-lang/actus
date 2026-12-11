//! A drop contract that starts itself again is rejected wherever the action
//! that ends the owner is declared: a module is a unit of naming, not a
//! boundary of an action (ADR-0149). Each command that checks a program
//! reports the same `E1157`, in the file of the contract.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

type Files = [(&'static str, &'static str)];

/// Module `a` declares `Node`, and its drop contract calls into module `b`,
/// which imports `a`.
const NODE_IN_A: &str = "import { b, };\nopen struct Node {\n    erg id: Int,\n}\nopen perform Drop for Node {\n    verb drop(ins self: Node) {\n        b::CALL;\n    }\n}\n";
const USES_A: &str =
    "import { a, };\nverb main() -> Int {\n    erg n = a::Node { id: 4, };\n    return n.id;\n}\n";
/// The verbs of module `b`: `churn` makes and ends a `Node`, `renew` gives the
/// participant it is lent a new value, `late` reaches `churn` in module `c`.
const B: &str = "import { a, c, };\nopen verb churn() {\n    erg n = a::Node { id: 1, };\n    println(int: n.id);\n}\nopen verb renew(ins n: a::Node) {\n    n = a::Node { id: 1, };\n}\nopen verb late() {\n    c::churn();\n}\nopen verb look(abs n: a::Node) {\n    println(int: n.id);\n}\n";
const C: &str = "import { a, };\nopen verb churn() {\n    erg n = a::Node { id: 1, };\n    println(int: n.id);\n}\n";
/// Generic verbs of a module that imports nothing.
const LIB: &str = "open role Speaker {\n    verb speak(abs self: Self) -> Int;\n}\nopen verb consume[T](dat x: T) {\n}\nopen verb renew[T](ins n: T, dat v: T) {\n    n = v;\n}\nopen verb observe[T](abs x: T) {\n}\nopen verb say(abs who: dynamic Speaker) -> Int {\n    return speak(self: abs who);\n}\nopen verb tell[T: Speaker](abs who: T) -> Int {\n    return speak(self: abs who);\n}\n";
/// The root declares `Node`, whose role method makes another `Node`, and whose
/// drop contract calls the module `lib`.
const NODE_IN_ROOT: &str = "import { lib, };\nstruct Node {\n    erg id: Int,\n}\nstruct Tag {\n    erg id: Int,\n}\nperform lib::Speaker for Node {\n    verb speak(abs self: Node) -> Int {\n        erg other = Node { id: 2, };\n        return other.id;\n    }\n}\nperform lib::Speaker for Tag {\n    verb speak(abs self: Tag) -> Int {\n        return self.id;\n    }\n}\nperform Drop for Node {\n    verb drop(ins self: Node) {\n        CALL;\n    }\n}\nverb main() -> Int {\n    erg n = Node { id: 4, };\n    return n.id;\n}\n";

/// A directory of a project, removed when the test ends.
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Project {
    /// The files of a project, with `call` in place of `CALL`.
    fn new(files: &Files, call: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("actus-drop-cycles-{}-{next}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let manifest =
            "[package]\nname = \"m\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n";
        let lock = "lockfile_version = 4\nruntime = \"core\"\npackage = []\n";
        for (path, text) in [("Actus.toml", manifest), ("Actus.lock", lock)]
            .into_iter()
            .chain(files.iter().copied())
        {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            fs::write(path, text.replace("CALL", call)).expect("write file");
        }
        Self(root)
    }

    fn cycle(call: &str) -> Self {
        let files = [
            ("src/main.act", USES_A),
            ("src/a/a.act", "open node;\n"),
            ("src/a/node.act", NODE_IN_A),
            ("src/b/b.act", "open verbs;\n"),
            ("src/b/verbs.act", B),
            ("src/c/c.act", "open verbs;\n"),
            ("src/c/verbs.act", C),
        ];
        Self::new(&files, call)
    }

    fn importer(call: &str) -> Self {
        let files = [
            ("src/main.act", NODE_IN_ROOT),
            ("src/lib/lib.act", "open verbs;\n"),
            ("src/lib/verbs.act", LIB),
        ];
        Self::new(&files, call)
    }

    /// Whether `actus` accepted the project, and what it wrote, with the paths of
    /// Windows written like the others.
    fn run(&self, arguments: &[&str]) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(&self.0)
            .output()
            .expect("run actus");
        let written = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8_lossy(&written).replace('\\', "/"))
    }

    /// What a server started with `argument` writes for the bytes `input`.
    fn serve(&self, argument: &str, input: &[u8]) -> String {
        let mut child = Command::new(env!("CARGO_BIN_EXE_actus"))
            .arg(argument)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("start the server");
        child.stdin.take().expect("input").write_all(input).expect("write messages");
        let output = child.wait_with_output().expect("wait for the server");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }
}

fn message(contract: &str, place: &str) -> String {
    format!(
        "the drop contract of `{contract}` creates an owner of `{contract}` {place}; \
         that owner's release runs the same drop contract again, so the cleanup never ends"
    )
}

/// A drop contract whose call into another module ends an owner of its type,
/// in a cycle of modules, through a generic verb, through a role method that
/// the module calls back, or through a third module, is rejected in the file
/// and at the place of the contract, and the message names each module the
/// path enters.
///
/// REQ-CLEAN-0086, REQ-DIAG-0026, REQ-CLEAN-0089, BUG-0229
#[test]
fn a_drop_contract_that_ends_its_own_type_in_another_module_is_rejected() {
    let cycle = Project::cycle as fn(&str) -> Project;
    let importer = Project::importer as fn(&str) -> Project;
    for (project, call, file, place) in [
        (cycle, "churn()", "src/a/node.act: error[E1157] at 7:9", "through `b::churn`"),
        (cycle, "renew(n: ins self)", "src/a/node.act: error[E1157] at 7:9", "through `b::renew`"),
        (
            cycle,
            "late()",
            "src/a/node.act: error[E1157] at 7:9",
            "through `b::late`, then `c::churn`",
        ),
        (
            importer,
            "lib::consume[Node](x: dat Node { id: 2, })",
            "src/main.act: error[E1157] at 21:9",
            "through `lib::consume`",
        ),
        (
            importer,
            "lib::renew(n: ins self, v: dat Node { id: 2, })",
            "src/main.act: error[E1157] at 21:9",
            "through `lib::renew`",
        ),
        (
            importer,
            "println(int: lib::say(who: abs self))",
            "src/main.act: error[E1157] at 21:22",
            "through `lib::say`, then `Node`'s `Speaker::speak`",
        ),
        (
            importer,
            "println(int: lib::tell(who: abs self))",
            "src/main.act: error[E1157] at 21:22",
            "through `lib::tell`, then `Node`'s `Speaker::speak`",
        ),
    ] {
        let project = project(call);
        for command in [&["check"][..], &["build", "--emit", "exe", "-o", "main.bin"]] {
            let (accepted, errors) = project.run(command);
            assert!(!accepted, "{call}: {command:?}");
            assert!(errors.contains(file), "{call}: {command:?}: {errors}");
            assert!(errors.contains(&message("Node", place)), "{call}: {command:?}: {errors}");
        }
    }
}

/// A drop contract that lends itself to another module, or hands it an owner
/// of another type, ends no owner of its own type and is accepted.
///
/// REQ-CLEAN-0086, REQ-CLEAN-0052
#[test]
fn a_drop_contract_that_lends_itself_to_another_module_is_accepted() {
    let cycle = Project::cycle as fn(&str) -> Project;
    let importer = Project::importer as fn(&str) -> Project;
    for (project, call) in [
        (cycle, "look(n: abs self)"),
        (importer, "lib::observe(x: abs self)"),
        (importer, "lib::consume(x: dat Tag { id: 2, })"),
        (importer, "erg tag = Tag { id: 2, }; println(int: lib::tell(who: abs tag))"),
    ] {
        let project = project(call);
        let (accepted, errors) = project.run(&["check"]);
        assert!(accepted, "{call}: {errors}");
    }
}

/// The message and the code of each diagnostic the language server publishes
/// for the document `file` of `project`.
fn published(project: &Project, file: &Path) -> Vec<(String, String)> {
    let uri = format!("file://{}", file.to_string_lossy().replace('\\', "/"));
    let text = fs::read_to_string(file).expect("read the file");
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit","params":null}),
    ];
    let input = messages.iter().map(|message| {
        let body = message.to_string();
        format!("Content-Length: {}\r\n\r\n{body}", body.len())
    });
    let output = project.serve("lsp", input.collect::<String>().as_bytes());
    let bodies = output.split("Content-Length: ").filter_map(|part| part.split_once("\r\n\r\n"));
    bodies
        .filter_map(|(_, body)| serde_json::from_str::<Value>(body).ok())
        .filter(|message| message["method"] == "textDocument/publishDiagnostics")
        .flat_map(|message| {
            message["params"]["diagnostics"].as_array().cloned().unwrap_or_default()
        })
        .map(|found| (found["code"].to_string(), found["message"].to_string()))
        .collect()
}

/// `actus test`, the language server and the MCP server report the `E1157`
/// that `actus check` and `actus build` report.
///
/// REQ-MOD-0023, REQ-MOD-0022, REQ-CLEAN-0086
#[test]
fn every_command_reports_the_contract_that_reaches_itself_through_a_module() {
    let project = Project::cycle("churn()");
    let expected = message("Node", "through `b::churn`");
    fs::create_dir_all(project.0.join("tests")).expect("create directory");
    let test = "import { a, };\nmeta test\nverb holds() -> Int {\n    erg n = a::Node { id: 4, };\n    return n.id - 4;\n}\n";
    fs::write(project.0.join("tests/holds.act"), test).expect("write the test");
    let (passed, errors) = project.run(&["test"]);
    assert!(!passed && errors.contains(&expected), "{errors}");

    let found = published(&project, &project.0.join("src/a/node.act"));
    assert!(
        found.iter().any(|(code, text)| code.contains("E1157") && text.contains(&expected)),
        "{found:?}"
    );

    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"check","arguments":{}}}),
    ];
    let input = messages.iter().map(|message| format!("{message}\n")).collect::<String>();
    let output = project.serve("mcp", input.as_bytes());
    let answer = output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|message| message["id"] == 2)
        .unwrap_or_else(|| panic!("no answer: {output}"));
    let diagnostics = answer["result"]["structuredContent"]["diagnostics"].to_string();
    assert!(diagnostics.contains("E1157") && diagnostics.contains(&expected), "{answer}");
}
