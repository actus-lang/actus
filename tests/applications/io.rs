use super::support::{build, project, run, std_project};
use std::fs;
#[test]
fn console_application_proves_io_success_and_eof_contracts() {
    let source = include_str!("../../examples/console_application.act");
    let (root, input, output) = std_project("console-application", source);
    build(&root, &input, &output);
    let success = run(&root, &output, b"hello\n");
    assert_eq!(success.status.code(), Some(0));
    assert_eq!(success.stdout, b"hello\n");
    assert_eq!(success.stderr, b"hello\n");
    let eof = run(&root, &output, b"");
    assert_eq!(eof.status.code(), Some(2));
    assert_eq!(eof.stdout, b"");
    assert_eq!(eof.stderr, b"EO\n");
    fs::remove_dir_all(root).expect("remove console project");
}

#[test]
fn file_utility_proves_path_fs_success_and_typed_failure() {
    let source = include_str!("../../examples/file_utility.act");
    let (root, input, output) = std_project("file-utility", source);
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"ACT");
    assert_eq!(execution.stderr, b"");
    assert!(!root.join("actus_192.bin").exists());
    fs::remove_dir_all(root).expect("remove file utility project");
}

#[test]
fn negative_application_proves_missing_file_is_typed() {
    let source = include_str!("../fixtures/applications/missing_file.act");
    let (root, input, output) = std_project("missing-file", source);
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"");
    assert_eq!(execution.stderr, b"");
    fs::remove_dir_all(root).expect("remove negative application project");
}

#[test]
fn temporary_file_drop_removes_resource_after_early_exit() {
    let source = r#"
import {
    open fs,
    open path,
};

"""
contract:
purpose:
    Create an exclusive temporary file in the current directory with the prefix actus-drop and report each failure stage as a distinct exit code.
outputs:
    0 when the file was created, 1 when the root path cannot be built, 2 when the file cannot be created.
ownership:
    The path and prefix buffers are owned locally; the root and prefix are borrowed by the open call.
errors:
    The path conversion and temporary_file_open results are mapped to the exit codes 1 and 2.
side_effects:
    Creates a file with exclusive creation, entropy and blocking filesystem access.
"""
meta capability("filesystem.create_exclusive")
meta effect("filesystem", "blocking", "entropy")
verb main() -> Int {
    erg raw: Buffer = Buffer[0];
    append(ins raw, 46u8);
    append(ins raw, 0u8);
    erg root_result = path_from_ascii(storage: dat raw);
    return case dat root_result {
        Result.Err(_) => 1,
        Result.Ok(root) => {
            erg prefix: Buffer = Buffer[0];
            append(ins prefix, 97u8);
            append(ins prefix, 99u8);
            append(ins prefix, 116u8);
            append(ins prefix, 117u8);
            append(ins prefix, 115u8);
            append(ins prefix, 45u8);
            append(ins prefix, 100u8);
            append(ins prefix, 114u8);
            append(ins prefix, 111u8);
            append(ins prefix, 112u8);
            erg created = temporary_file_open(root: abs root, prefix: abs prefix);
            return case dat created {
                Result.Err(_) => 2,
                Result.Ok(_resource) => 0,
            };
        },
    };
}
"#;
    let (root, input, output) = project("temporary-drop", source);
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(0));
    let leaked = fs::read_dir(&root)
        .expect("read temporary-drop project")
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().starts_with("actus-drop-"));
    assert!(!leaked, "temporary file survived Drop cleanup");
    fs::remove_dir_all(root).expect("remove temporary-drop project");
}

#[test]
fn module_application_executes_public_wrapper_with_private_implementation() {
    let source = "import { open math };\n\"\"\"Entry point that returns the result of add as the process exit status.\"\"\"\nverb main() -> Int { return add(); }\n";
    let (root, input, output) = project("module-wrapper", source);
    fs::create_dir_all(root.join("src/math")).expect("create module directory");
    fs::write(
        root.join("src/math/math.act"),
        r#""""Re-export the math API."""
open api;
"#,
    )
    .expect("write module facade");
    fs::write(
        root.join("src/math/api.act"),
        r#""""Return 42 by calling the private implementation."""
open verb add() -> Int { return hidden(); }

"""Return the constant 42 for the public wrapper."""
verb hidden() -> Int { return 42; }
"#,
    )
    .expect("write module implementation");
    build(&root, &input, &output);
    let execution = run(&root, &output, b"");
    assert_eq!(execution.status.code(), Some(42));
    assert_eq!(execution.stdout, b"");
    assert_eq!(execution.stderr, b"");
    fs::remove_dir_all(root).expect("remove module project");
}
