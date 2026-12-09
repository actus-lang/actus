use super::support::{build, project, run};
use std::fs;

#[test]
fn nested_snapshot_module_can_lower_facade_constants_in_struct_and_predicate() {
    let source = "import { open app };\n\"\"\"Entry point that returns the result of snapshot_is_valid as the process exit status.\"\"\"\nverb main() -> Int { return snapshot_is_valid(); }\n";
    let (root, input, output) = project("config-snapshot-module", source);
    fs::create_dir_all(root.join("src/config")).expect("create configuration directory");
    fs::write(
        root.join("src/config/config.act"),
        r#""""Re-export the configuration constants."""
open values;
"#,
    )
    .expect("write configuration facade");
    fs::write(
        root.join("src/config/values.act"),
        r#""""The magic number that the worker module reads."""
open const FORMAT_MAGIC: u32 = 42u32;
"#,
    )
    .expect("write configuration values");
    fs::create_dir_all(root.join("src/app/persistence")).expect("create nested module");
    fs::write(
        root.join("src/app/app.act"),
        r#""""Re-export the persistence module."""
open persistence;
"#,
    )
    .expect("write app facade");
    fs::write(
        root.join("src/app/persistence/persistence.act"),
        r#""""Re-export the serialization declarations."""
open serialization;
"#,
    )
    .expect("write persistence facade");
    fs::write(
        root.join("src/app/persistence/serialization.act"),
        r#"import { open config };

"""A snapshot that records the configured magic number."""
open struct Snapshot {
    """The recorded magic number."""
    erg magic: u32,
}

"""Return 42 when a snapshot records the configured magic number."""
open verb snapshot_is_valid() -> Int {
    erg snapshot = Snapshot {
        magic: FORMAT_MAGIC,
    };
    return case snapshot.magic == FORMAT_MAGIC {
        true => 42,
        _ => snapshot.magic as Int,
    };
}
"#,
    )
    .expect("write serialization implementation");

    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(42));
    fs::remove_dir_all(root).expect("remove snapshot configuration project");
}

#[test]
fn nested_facade_constants_lower_inside_indexed_snapshot_loops() {
    let source = "import { open feature };\n\"\"\"Entry point that returns the result of emit as the process exit status.\"\"\"\nverb main() -> Int { return emit(); }\n";
    let (root, input, output) = project("constant-indexed-loop", source);
    fs::create_dir_all(root.join("src/config")).expect("create configuration directory");
    fs::write(
        root.join("src/config/config.act"),
        r#""""Re-export the configuration constants."""
open values;
"#,
    )
    .expect("write configuration facade");
    fs::write(
        root.join("src/config/values.act"),
        r#""""The stride, in bytes, of one snapshot element."""
open const STRIDE: u16 = 24u16;

"""The number of elements that the loop fills."""
open const COUNT: u32 = 4u32;
"#,
    )
    .expect("write configuration values");
    fs::create_dir_all(root.join("src/feature")).expect("create feature directory");
    fs::write(
        root.join("src/feature/feature.act"),
        r#""""Re-export the feature implementation."""
open implementation;
"#,
    )
    .expect("write feature facade");
    fs::write(
        root.join("src/feature/implementation.act"),
        r#"import { open config };

"""Fill the leading elements of a byte array in a loop and return the fourth element plus the stride."""
open verb emit() -> Int {
    erg bytes: Array[u8, 24] = Array[u8, 24]();
    erg index: u32 = 0u32;
    loop {
        if index >= COUNT {
            break;
        }
        bytes[index * (STRIDE as u32) / (STRIDE as u32)] = index as u8;
        index += 1u32;
    }
    return bytes[3u32] as Int + STRIDE as Int;
}
"#,
    )
    .expect("write feature implementation");

    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(27));
    fs::remove_dir_all(root).expect("remove indexed constant project");
}
