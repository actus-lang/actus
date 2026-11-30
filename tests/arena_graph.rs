#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::sync::atomic::{AtomicUsize, Ordering};

#[cfg(unix)]
use actus::cli::run_with_args;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
#[cfg(unix)]
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

#[cfg(unix)]
#[test]
fn executes_arena_tree_through_indirect_reference_fields() {
    let root = std::env::temp_dir().join(format!("actus-arena-graph-{}", unique_suffix()));
    let input = root.with_extension("act");
    let output = root.with_extension("bin");
    let source = r#"
struct Leaf { value: Int, }
struct Node { value: Int, abs left: Leaf, abs right: Leaf, }

verb main() -> Int {
    erg arena: Arena[128] = Arena[128]();
    erg left = place(arena: ins arena, value: Leaf { value: 10, });
    erg right = place(arena: ins arena, value: Leaf { value: 20, });
    erg root = place(arena: ins arena, value: Node { value: 12, left: left, right: right, });
    return root.value + root.left.value + root.right.value;
}
"#;
    fs::write(&input, source).expect("write graph fixture");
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
    let status = std::process::Command::new(&output).status().expect("run graph fixture");
    assert_eq!(status.code(), Some(42));
    let _ = fs::remove_file(input);
    let _ = fs::remove_file(output);
}
