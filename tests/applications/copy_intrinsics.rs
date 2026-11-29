use super::support::{build, project, run};
use std::fs;

/// REQ-TYPE-0009
#[test]
fn imported_io_copy_does_not_capture_scalar_copy_intrinsic() {
    let source = r#"import { open io };

"""Copies a u32 value with the scalar copy intrinsic and returns the copy as Int, so the imported io copy name cannot be mistaken for the intrinsic."""
verb scalar_copy() -> Int {
    erg value: u32 = 41u32;
    erg reused: u32 = copy(value: abs value);
    return reused as Int;
}

"""Entry point that returns the result of scalar_copy as the process exit status."""
verb main() -> Int {
    return scalar_copy();
}
"#;
    let (root, input, output) = project("imported-io-copy-intrinsic", source);
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(41));
    fs::remove_dir_all(root).expect("remove imported io copy project");
}

/// REQ-TYPE-0009
#[test]
fn nested_facade_keeps_scalar_copy_intrinsic_separate_from_imported_io_copy() {
    let source = "import { open feature };\n\"\"\"Entry point that returns the result of scalar_copy as the process exit status.\"\"\"\nverb main() -> Int { return scalar_copy(); }\n";
    let (root, input, output) = project("nested-imported-io-copy-intrinsic", source);
    fs::create_dir_all(root.join("src/feature")).expect("create feature module");
    fs::write(
        root.join("src/feature/feature.act"),
        r#""""Re-export the feature implementation."""
open implementation;
"#,
    )
    .expect("write feature facade");
    fs::write(
        root.join("src/feature/implementation.act"),
        r#"import { open io };

"""A storage cell that holds one 32-bit value."""
open struct Storage[N: Usize] {
    """The stored value."""
    erg value: u32,
}

"""Store the index in the storage and return it; the storage is loaned for the call."""
open verb configure(ins storage: Storage[64], erg index: u32) -> u32 {
    storage.value = index;
    return index;
}

"""Return `Some(41)`; the storage is loaned for the call and left unchanged."""
open verb produce[N: Usize](ins storage: Storage[N]) -> Option[u32] {
    return Option[u32].Some(41u32);
}

"""Copy a scalar selected from a produced option and return it as an integer."""
open verb scalar_copy() -> Int {
    erg storage: Storage[64] = Storage[64] { value: 0u32, };
    erg created: Option[u32] = produce(storage: ins storage);
    erg selected: u32 = case dat created {
        Option.Some(index) => configure(storage: ins storage, index: erg index),
        Option.None => 0u32,
    };
    erg reused: u32 = copy(value: abs selected);
    return reused as Int;
}
"#,
    )
    .expect("write feature implementation");
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(41));
    fs::remove_dir_all(root).expect("remove nested imported io copy project");
}
