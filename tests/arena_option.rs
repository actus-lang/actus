#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(unix)]
use actus::cli::run_with_args;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(unix)]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

/// REQ-TYPE-0003
#[test]
fn accepts_option_reference_payloads_for_recursive_nodes() {
    analyze_source(
        "struct ListNode { value: Int, next: Option[abs ListNode], }\n\"\"\"Entry point that returns 0 without doing any work.\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect("Option[abs Node] should be a valid recursive type");
}

#[test]
fn rejects_arena_drop_while_an_option_reference_is_live() {
    let error = analyze_source(
        "struct Node { value: Int, }\n\"\"\"Entry point that places a Node in an arena, takes a borrowed view of it, drops the arena while the view is alive, and returns the node value; the test expects the compiler to reject the use after drop.\"\"\"\nverb main() -> Int { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 1, }); abs view = ref node; drop(arena); return view.value; }",
    )
    .expect_err("an arena owner must not be dropped while its view is live");
    assert!(
        matches!(error, SemanticErrorKind::ArenaReferenceLive { arena, reference } if arena == "arena" && reference == "view")
    );
}

#[cfg(unix)]
#[test]
fn executes_recursive_option_list_with_pointer_niche() {
    let root = std::env::temp_dir().join(format!("actus-arena-option-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    fs::write(&input, recursive_option_source()).expect("write recursive option fixture");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run option fixture");
    assert_eq!(status.code(), Some(60));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
#[test]
fn recursive_option_list_with_pointer_niche_has_backend_parity() {
    for backend in ["cranelift", "llvm"] {
        let root =
            std::env::temp_dir().join(format!("actus-arena-option-{backend}-{}", unique_suffix()));
        let input = root.join("main.act");
        let output = root.join("main.bin");
        fs::create_dir_all(&root).expect("create recursive option parity directory");
        fs::write(
            root.join("Actus.toml"),
            format!(
                "[package]\nname = \"arena-option-{backend}\"\nversion = \"1.0.0\"\n\n[build]\nbackend = \"{backend}\"\n"
            ),
        )
        .expect("write recursive option parity manifest");
        fs::write(&input, recursive_option_source()).expect("write recursive option parity source");

        let result = run_with_args(
            vec![
                "build".to_owned(),
                input.display().to_string(),
                "--strict".to_owned(),
                "--emit".to_owned(),
                "exe".to_owned(),
                "-o".to_owned(),
                output.display().to_string(),
            ]
            .into_iter(),
        );
        assert_eq!(result, 0, "backend {backend} should build recursive option fixture");
        let status = std::process::Command::new(&output)
            .status()
            .expect("run recursive option parity fixture");
        assert_eq!(status.code(), Some(60), "backend {backend} recursive option result");
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(unix)]
fn recursive_option_source() -> &'static str {
    r#"
struct ListNode {
    value: Int,
    next: Option[abs ListNode],
}

"""Returns the sum of the value of a list node and of every node reachable through its next link, recursing over the borrowed child nodes."""
verb sum(abs node: ListNode) -> Int {
    abs next = ref node.next;
    return node.value + case next {
        Option.Some(child) => sum(node: abs child),
        Option.None => 0,
    };
}

"""Entry point that places a three-node list holding 10, 20 and 30 in an arena, borrows its head and returns the sum computed by sum."""
verb main() -> Int {
    erg arena: Arena[256] = Arena[256]();
    erg tail = place(arena: ins arena, value: ListNode { value: 30, next: Option[abs ListNode].None, });
    erg middle = place(arena: ins arena, value: ListNode { value: 20, next: Option[abs ListNode].Some(tail), });
    erg head = place(arena: ins arena, value: ListNode { value: 10, next: Option[abs ListNode].Some(middle), });
    abs root = ref head;
    return sum(node: abs root);
}
"#
}
