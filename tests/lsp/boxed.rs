//! Hover, completion and semantic tokens for `Boxed`, `BoxedError` and the
//! verb `box` (ADR-0147) in a project with the standard library.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use crate::lsp_support::{file_uri, position_after, response_with_id, run_lsp, temp_root};

const MANIFEST: &str = "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n\
    entry = \"main\"\n\n[build]\nruntime = \"std\"\n";

const MAIN: &str = "import { open std::boxed };

struct Page { count: Int, inner: Inner, }
struct Inner { deep: Int, }

meta effect(\"allocation\")
verb make() -> Result[Boxed[Page], BoxedError] {
    return box(value: dat Page { count: 1, inner: Inner { deep: 2, }, });
}

verb main(dat page: Boxed[Page]) -> Int {
    erg box = 3;
    return page.count + box;
}
";

/// A project whose entry file is [`MAIN`], removed when it is dropped.
struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = temp_root().with_file_name(format!(
            "actus-lsp-boxed-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("src")).expect("create directory");
        fs::write(root.join("Actus.toml"), MANIFEST).expect("write manifest");
        fs::write(root.join("src/main.act"), MAIN).expect("write source");
        actus::configuration::ActusLock::sync(&root.join("Actus.toml")).expect("write lockfile");
        Project(root)
    }

    /// The result of `method` with `params` on the entry file of `text`.
    fn ask(&self, text: &str, method: &str, params: Value) -> Value {
        let uri = file_uri(&self.0.join("src/main.act"));
        let mut params = params;
        params["textDocument"] = json!({"uri": uri});
        let messages = [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
            json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":uri,"version":1,"text":text}}}),
            json!({"jsonrpc":"2.0","id":2,"method":method,"params":params}),
            json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
            json!({"jsonrpc":"2.0","method":"exit","params":null}),
        ];
        response_with_id(&run_lsp(messages.to_vec()), 2)["result"].clone()
    }

    fn hover(&self, marker: &str) -> String {
        let params = json!({"position": position_after(MAIN, marker)});
        self.ask(MAIN, "textDocument/hover", params)["contents"].to_string()
    }

    fn labels(&self, text: &str, position: Value) -> Vec<String> {
        let items = self.ask(text, "textDocument/completion", json!({"position": position}));
        items
            .as_array()
            .expect("completion items")
            .iter()
            .filter_map(|item| item["label"].as_str().map(str::to_owned))
            .collect()
    }
}

/// REQ-STD-0018
#[test]
fn hover_explains_the_type_the_verb_and_the_error() {
    let project = Project::new();
    let boxed = project.hover("-> Result[Boxed");
    assert!(boxed.contains("Boxed[T]") && boxed.contains("block of its own"), "{boxed}");
    let verb = project.hover("return box");
    assert!(verb.contains("verb box[T](dat value: T)"), "{verb}");
    assert!(verb.contains("meta intrinsic(\\\"box\\\")"), "{verb}");
    assert!(verb.contains("Builds a value in a block of its own"), "{verb}");
    let error = project.hover("[Page], BoxedError");
    assert!(error.contains("enum BoxedError"), "{error}");
}

/// REQ-STD-0020
#[test]
fn hover_of_a_box_says_what_its_block_holds() {
    let text = "struct Page { count: Int, }\n\
        verb main(dat page: Boxed[Page]) -> Int { return page.count; }\n";
    let params = json!({"position": position_after(text, "return page")});
    let hover = Project::new().ask(text, "textDocument/hover", params)["contents"].to_string();
    assert!(hover.contains("page: Boxed[Page]"), "{hover}");
    assert!(hover.contains("owns a block that holds one `Page`"), "{hover}");
}

/// A type `Boxed` that a program declares is that type, not the standard owner.
///
/// REQ-STD-0018
#[test]
fn a_program_with_its_own_boxed_sees_its_own_type() {
    let project = Project::new();
    let text = "struct Boxed[T] { item: T, weight: Int, }\n\
        verb lift(dat load: Boxed[Int]) -> Int {\n    erg kept: Boxed[Int] = load;\n    \
        return kept.weight;\n}\nverb main() -> Int { return 0; }\n";
    let hover = |marker: &str| {
        let params = json!({"position": position_after(text, marker)});
        project.ask(text, "textDocument/hover", params)["contents"].to_string()
    };
    for place in ["return kept", "erg kept", "dat load", "load: Boxed", "kept: Boxed"] {
        let shown = hover(place);
        assert!(!shown.contains("block"), "{place}: {shown}");
    }
    assert!(hover("load: Boxed").contains("struct Boxed[T]"), "{}", hover("load: Boxed"));
    let mut position = position_after(text, "return kept.");
    position["character"] = json!(position["character"].as_u64().expect("character") + 1);
    let labels = project.labels(text, position);
    assert_eq!(labels, ["item", "weight"]);
}

/// REQ-STD-0018
#[test]
fn completion_offers_the_type_the_verb_and_the_error() {
    let project = Project::new();
    let labels = project.labels(MAIN, position_after(MAIN, "    return box("));
    for name in ["Boxed", "BoxedError", "box"] {
        assert!(labels.iter().any(|label| label == name), "{name}: {labels:?}");
    }
}

/// The members of a box are those of its contents.
///
/// REQ-STD-0020
#[test]
fn completion_after_a_dot_offers_the_fields_of_the_contents() {
    let project = Project::new();
    let cursor = |marker: &str| {
        let mut position = position_after(MAIN, marker);
        position["character"] = json!(position["character"].as_u64().expect("character") + 1);
        position
    };
    let labels = project.labels(MAIN, cursor("return page."));
    assert_eq!(labels, ["count", "inner"]);
    let nested = MAIN.replace("page.count + box", "page.inner.deep + box");
    let mut position = position_after(&nested, "return page.inner.");
    position["character"] = json!(position["character"].as_u64().expect("character") + 1);
    assert_eq!(project.labels(&nested, position), ["deep"]);
}

/// The type of the semantic token at the last byte of `marker` in [`MAIN`].
fn token_at(data: &[Value], marker: &str) -> Option<u64> {
    let position = position_after(MAIN, marker);
    let wanted = (position["line"].as_u64()?, position["character"].as_u64()?);
    let (mut line, mut start) = (0, 0);
    for token in data.as_chunks::<5>().0 {
        let number = |index: usize| token[index].as_u64().expect("token number");
        if number(0) > 0 {
            start = 0;
        }
        line += number(0);
        start += number(1);
        if line == wanted.0 && start <= wanted.1 && wanted.1 < start + number(2) {
            return Some(number(3));
        }
    }
    None
}

/// The type and the error are types, and `box` is a verb where it is called;
/// a binding of that name is not.
///
/// REQ-STD-0018
#[test]
fn semantic_tokens_mark_the_types_and_the_called_verb() {
    const TYPE: u64 = 0;
    const VERB: u64 = 11;
    let tokens = Project::new().ask(MAIN, "textDocument/semanticTokens/full", json!({}));
    let data = tokens["data"].as_array().expect("token data");
    assert_eq!(token_at(data, "-> Result[Boxed"), Some(TYPE));
    assert_eq!(token_at(data, "[Page], BoxedError"), Some(TYPE));
    assert_eq!(token_at(data, "return box"), Some(VERB));
    assert_ne!(token_at(data, "erg box"), Some(VERB));
}
