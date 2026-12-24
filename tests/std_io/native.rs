use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::cli::run_with_args;
#[cfg(feature = "cranelift")]
use object::{Object, ObjectSymbol};

use super::fixtures::library_source;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn project(name: &str, facade: &str, files: &[&str], source: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("actus-std-{name}-{}", unique_suffix()));
    let source_root = root.join("src");
    let io_root = source_root.join("io");
    fs::create_dir_all(&io_root).expect("create std io fixture");
    fs::write(io_root.join("io.act"), facade).expect("write io facade");
    for file in files {
        fs::write(io_root.join(file), library_source(file)).expect("copy std io source");
    }
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"std-{name}-fixture\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n"
        ),
    )
    .expect("write fixture manifest");
    let input = source_root.join("main.act");
    fs::write(&input, source).expect("write fixture entry");
    let output = root.join(name);
    (root, input, output)
}

fn build(input: &Path, output: &Path) {
    #[cfg(feature = "cranelift")]
    build_with_backend(input, output, "cranelift");
    #[cfg(all(not(feature = "cranelift"), feature = "llvm"))]
    build_with_backend(input, output, "llvm");
}

fn build_with_backend(input: &Path, output: &Path, backend: &str) {
    assert_eq!(
        run_with_args(
            vec![
                "build".to_owned(),
                input.display().to_string(),
                "--emit".to_owned(),
                "exe".to_owned(),
                "--backend".to_owned(),
                backend.to_owned(),
                "-o".to_owned(),
                output.display().to_string(),
            ]
            .into_iter(),
        ),
        0
    );
}

#[test]
fn std_io_native_buffer_flushes_pending_bytes() {
    let (root, input, output) = project(
        "buffered",
        "open error;\n",
        &["error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write the six bytes abcdef to standard output through a buffer and flush it.\noutputs:\n    0.\nownership:\n    The buffer is borrowed by the print call.\nside_effects:\n    Writes to standard output and flushes it.\n\"\"\"\nverb main() -> Int { erg storage = Buffer[0]; append(ins storage, 97); append(ins storage, 98); append(ins storage, 99); append(ins storage, 100); append(ins storage, 101); append(ins storage, 102); print(buffer: abs storage); flush(); return 0; }\n",
    );
    build(&input, &output);
    let child =
        Command::new(&output).stdout(Stdio::piped()).spawn().expect("buffered fixture should run");
    let execution = child.wait_with_output().expect("wait for buffered fixture");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"abcdef");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_bridge_separates_stdout_and_stderr() {
    let (root, input, output) = project(
        "streams",
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Print the number 42 to standard output and the number 42 and the boolean true to standard error.\noutputs:\n    0.\nside_effects:\n    Writes to standard output and standard error.\n\"\"\"\nverb main() -> Int { erg value = 42; erg flag = true; println(int: value); eprintln(int: value); eprintln(bool: flag); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("std io fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"42\n");
    assert_eq!(execution.stderr, b"42\ntrue\n");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_bridge_prints_borrowed_buffer_text() {
    let (root, input, output) = project(
        "text",
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write the bytes Hi to standard output without and with a newline, and to standard error without and with a newline, then flush.\noutputs:\n    0.\nownership:\n    The buffer is borrowed by every print call.\nside_effects:\n    Writes to standard output and standard error and flushes.\n\"\"\"\nverb main() -> Int { erg text = Buffer[0]; append(ins text, 72); append(ins text, 105); print(buffer: abs text); println(buffer: abs text); eprint(buffer: abs text); eprintln(buffer: abs text); flush(); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("text fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"HiHi\n");
    assert_eq!(execution.stderr, b"HiHi\n");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_bridge_prints_string_text() {
    let (root, input, output) = project(
        "string-text",
        "open error;\n",
        &["error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Print the string Hello to standard output without a newline and then with one.\noutputs:\n    0.\nownership:\n    The string is borrowed by each print call.\nside_effects:\n    Writes to standard output.\n\"\"\"\nverb main() -> Int { erg text = \"Hello\"; print(string: abs text); println(string: abs text); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("string fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"HelloHello\n");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_print_without_newline_reaches_stdout_at_exit() {
    let (root, input, output) = project(
        "unflushed",
        "open error;\n",
        &["error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Print the string no newline to standard output and return without a result.\noutputs:\n    No value.\nownership:\n    The string is borrowed by the print call.\nside_effects:\n    Writes to standard output.\n\"\"\"\nverb main() { erg text = \"no newline\"; print(string: abs text); }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("unflushed fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"no newline");
    let _ = fs::remove_dir_all(root);
}

fn assert_labelled_print_output(backend: &str) {
    let (root, input, output) = project(
        &format!("labelled-{backend}"),
        "open error;\n",
        &["error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Print a string, a number and a boolean through the typed print forms, then two formatted lines with a number and a boolean.\noutputs:\n    0.\nownership:\n    The string is borrowed by the print call.\nside_effects:\n    Writes to standard output.\n\"\"\"\nverb main() -> Int { erg text = \"Hi\"; erg value = 42; erg flag = true; println(string: abs text); println(int: value); println(bool: flag); println(format: \"score={}\", int: value); println(format: \"ok={}\", bool: flag); return 0; }\n",
    );
    build_with_backend(&input, &output, backend);
    let execution = Command::new(&output).output().expect("labelled print fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"Hi\n42\ntrue\nscore=42\nok=true\n");
    assert_eq!(execution.stderr, b"");
    let _ = fs::remove_dir_all(root);
}

#[test]
#[cfg(feature = "cranelift")]
fn std_io_native_labelled_print_works_on_cranelift() {
    assert_labelled_print_output("cranelift");
}

#[test]
#[cfg(feature = "llvm")]
fn std_io_native_labelled_print_works_on_llvm() {
    assert_labelled_print_output("llvm");
}

#[test]
fn native_string_collection_covers_case_blocks_and_else_if() {
    let (root, input, output) = project(
        "string-control-flow",
        "\"\"\"Re-export the error module declarations for the fixture project.\"\"\" open error;\n",
        &["error.act"],
        r#"import { open io };
"""
contract:
purpose:
    Print the branch that is actually taken by a guarded case and by an if-else chain, so the output shows which branches ran.
outputs:
    0.
ownership:
    Each string is borrowed by the print call.
side_effects:
    Writes the selected strings to standard output.
"""
verb main() -> Int {
    erg selected = "selected";
    case true {
        true if false => {
            erg guard_text = "guard branch";
            print(string: abs guard_text);
        },
        _ => {
            print(string: abs selected);
        },
    };
    if false {
        erg unreachable = "unreachable";
        print(string: abs unreachable);
    } else if true {
        erg nested = "else-if branch";
        println(string: abs nested);
    }
    return 0;
}
"#,
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("string control-flow fixture");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"selectedelse-if branch\n");
    assert_eq!(execution.stderr, b"");
    let object = output.with_extension("obj");
    let object_build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().expect("source path"), "--strict", "--emit", "obj", "-o"])
        .arg(&object)
        .current_dir(&root)
        .output()
        .expect("build string control-flow object");
    assert!(object_build.status.success(), "object build failed: {:?}", object_build);
    assert!(object.is_file());
    let _ = fs::remove_dir_all(root);
}

#[test]
#[cfg(feature = "cranelift")]
fn native_string_data_is_deduplicated_and_deterministic() {
    let (root, input, output) = project(
        "string-data",
        "\"\"\"Re-export the standard output declarations.\"\"\"\n\n\"\"\"Re-export the input and output error declarations.\"\"\"\nopen error;\n",
        &["error.act"],
        r#"import { open io };
"""
contract:
purpose:
    Print the string zeta without a newline and the string alpha with one, so the output order can be checked.
outputs:
    0.
ownership:
    Each string is borrowed by the print call.
side_effects:
    Writes to standard output.
"""
verb main() -> Int {
    erg first = "zeta";
    erg repeated = "alpha";
    print(string: abs first);
    println(string: abs repeated);
    return 0;
}
"#,
    );
    let first = output.with_extension("first.obj");
    let second = output.with_extension("second.obj");
    for object in [&first, &second] {
        let result = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args([
                "build",
                input.to_str().expect("source path"),
                "--strict",
                "--backend",
                "cranelift",
                "--emit",
                "obj",
                "-o",
            ])
            .arg(object)
            .current_dir(&root)
            .output()
            .expect("build string object");
        assert!(result.status.success(), "object build failed: {:?}", result);
    }
    assert_eq!(fs::read(&first).expect("first object"), fs::read(&second).expect("second object"));
    assert_eq!(
        fs::read_to_string(root.join("string-data.first.obj.symbols")).expect("first symbols"),
        fs::read_to_string(root.join("string-data.second.obj.symbols")).expect("second symbols")
    );
    let bytes = fs::read(&first).expect("read string object");
    let object_file = object::File::parse(bytes.as_slice()).expect("parse string object");
    let string_symbols = object_file
        .symbols()
        .filter_map(|symbol| symbol.name().ok())
        .filter(|name| {
            name.contains("__data_string_")
                && !name.starts_with(".refptr.")
                && !name.starts_with("__imp_")
        })
        .collect::<Vec<_>>();
    assert_eq!(string_symbols.len(), 2, "string symbols: {string_symbols:?}");
    assert!(string_symbols.iter().any(|name| name.contains("__data_string_5f0")));
    assert!(string_symbols.iter().any(|name| name.contains("__data_string_5f1")));
    fs::remove_dir_all(root).expect("remove string data project");
}

#[test]
fn std_io_native_bridge_reads_line_into_exclusive_buffer() {
    let (root, input, output) = project(
        "stdin",
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Read one line from standard input into a buffer and echo the buffer to standard output.\noutputs:\n    0.\nownership:\n    The buffer is lent exclusively to read_line and then borrowed by printb.\nside_effects:\n    Reads standard input, writes to standard output and flushes it.\n\"\"\"\nverb main() -> Int { erg buffer = Buffer[0]; erg line_read = read_line(buffer: ins buffer); case dat line_read { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; print(buffer: abs buffer); flush(); return 0; }\n",
    );
    build(&input, &output);
    let mut child = Command::new(&output)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("stdin fixture should run");
    child.stdin.take().expect("stdin pipe should exist").write_all(b"hello\n").unwrap();
    let execution = child.wait_with_output().expect("wait for stdin fixture");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"hello");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_bridge_reports_eof_from_read_byte() {
    let (root, input, output) = project(
        "byte",
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Read one byte from standard input with the question operator and return Ok 0, propagating a read failure.\noutputs:\n    Result.Ok with 0, or the IoError from read_byte.\nerrors:\n    An IoError from read_byte is returned immediately by the question operator.\nside_effects:\n    Consumes one byte of standard input.\n\"\"\"\nverb consume_byte() -> Result[Int, IoError] { read_byte()?; return Result[Int, IoError].Ok(0); }\n\"\"\"Entry point that calls consume_byte, discarding its result explicitly with drop, and returns 42.\"\"\"\nverb main() -> Int { drop(consume_byte()); return 42; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("byte fixture should run");
    assert_eq!(execution.status.code(), Some(42));
    let _ = fs::remove_dir_all(root);
}

#[test]
#[cfg(feature = "cranelift")]
fn std_io_native_bridge_mutates_ins_scalar_after_read_byte() {
    run_mutating_ins_scalar_fixture("cranelift");
}

#[test]
#[cfg(feature = "cranelift")]
fn std_io_native_bridge_carries_mutated_ins_scalar_through_loop() {
    run_loop_mutating_ins_scalar_fixture("cranelift");
}

#[test]
#[cfg(feature = "cranelift")]
fn std_io_native_bridge_reads_multiple_bytes_in_loop() {
    run_loop_read_byte_fixture("cranelift");
}

#[cfg(feature = "llvm")]
#[test]
fn std_io_llvm_bridge_mutates_ins_scalar_after_read_byte() {
    run_mutating_ins_scalar_fixture("llvm");
}

#[cfg(feature = "llvm")]
#[test]
fn std_io_llvm_bridge_carries_mutated_ins_scalar_through_loop() {
    run_loop_mutating_ins_scalar_fixture("llvm");
}

#[cfg(feature = "llvm")]
#[test]
fn std_io_llvm_bridge_reads_multiple_bytes_in_loop() {
    run_loop_read_byte_fixture("llvm");
}

fn run_mutating_ins_scalar_fixture(backend: &str) {
    let (root, input, output) = project(
        &format!("byte-ins-{backend}"),
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Read one byte and count it in the exclusively borrowed total only when the read succeeded.\ninputs:\n    total: exclusive ins loan of u32 counter incremented on success.\noutputs:\n    Result.Ok with the byte read, or Result.Err with the IoError.\nownership:\n    The total is an exclusive ins loan that is mutated only on the success arm.\nerrors:\n    An IoError from read_byte is returned and leaves the total unchanged.\nside_effects:\n    Consumes one byte of standard input.\n\"\"\"\nverb read_one(ins total: u32) -> Result[Int, IoError] { erg next = read_byte(); return case dat next { Result.Err(error) => Result[Int, IoError].Err(error), Result.Ok(value) => { total += 1u32; return Result[Int, IoError].Ok(value); }, }; }\n\"\"\"Entry point that runs read_one once, drops its result and returns the counted total as Int.\"\"\"\nverb main() -> Int { erg total: u32 = 0u32; erg result = read_one(total: ins total); drop(result); return total as Int; }\n",
    );
    build_with_backend(&input, &output, backend);
    let mut child =
        Command::new(&output).stdin(Stdio::piped()).spawn().expect("byte-ins fixture should run");
    child.stdin.take().expect("stdin pipe should exist").write_all(b"x").unwrap();
    let execution = child.wait_with_output().expect("wait for byte-ins fixture");
    assert_eq!(execution.status.code(), Some(1));
    let _ = fs::remove_dir_all(root);
}

fn run_loop_mutating_ins_scalar_fixture(backend: &str) {
    let (root, input, output) = project(
        &format!("loop-byte-ins-{backend}"),
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Increment the exclusively borrowed total and report success.\ninputs:\n    total: exclusive ins loan of u32 counter incremented once.\noutputs:\n    Result.Ok with 0.\nownership:\n    The total is an exclusive ins loan that is mutated.\nside_effects:\n    Mutates the counter.\n\"\"\"\nverb bump(ins total: u32) -> Result[Int, IoError] { total += 1u32; return Result[Int, IoError].Ok(0); }\n\"\"\"Entry point that calls bump once inside a one-step for loop, ignoring its result, and returns the counted total as Int.\"\"\"\nverb main() -> Int { erg total: u32 = 0u32; for erg index: u32 in 0u32 .. 1u32 { erg bumped = bump(total: ins total); case dat bumped { Result.Ok(_) => {}, Result.Err(_) => { return 99; }, }; } return total as Int; }\n",
    );
    build_with_backend(&input, &output, backend);
    let execution = Command::new(&output).output().expect("loop byte-ins fixture should run");
    assert_eq!(execution.status.code(), Some(1));
    let _ = fs::remove_dir_all(root);
}

fn run_loop_read_byte_fixture(backend: &str) {
    let (root, input, output) = project(
        &format!("loop-read-byte-{backend}"),
        "open stdin;\nopen error;\n",
        &["stdin.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Read up to three bytes from standard input and return how many were read before the first failure.\noutputs:\n    The number of bytes read, from 0 to 3, as Int.\nerrors:\n    A read error ends the loop and returns the count so far.\nside_effects:\n    Consumes up to three bytes of standard input.\n\"\"\"\nverb main() -> Int { erg count: u32 = 0u32; for erg index: u16 in 0u16 .. 3u16 { erg next = read_byte(); case dat next { Result.Err(_) => { return count as Int; }, Result.Ok(_) => { count += 1u32; }, }; } return count as Int; }\n",
    );
    build_with_backend(&input, &output, backend);
    let mut child = Command::new(&output)
        .stdin(Stdio::piped())
        .spawn()
        .expect("loop read-byte fixture should run");
    child.stdin.take().expect("stdin pipe should exist").write_all(b"ABC").unwrap();
    let execution = child.wait_with_output().expect("wait for loop read-byte fixture");
    assert_eq!(execution.status.code(), Some(3));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_stream_result_chain_propagates_success() {
    let (root, input, output) = project(
        "stream",
        "open stdin;\nopen error;\nopen read;\nopen write;\n",
        &["stdin.act", "error.act", "read.act", "write.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write the bytes of the word stream to standard output with the question operator and return Ok 0, propagating a write failure.\noutputs:\n    Result.Ok with 0, or the IoError from write.\nownership:\n    The buffer is owned locally and borrowed by write.\nerrors:\n    An IoError from write is returned immediately by the question operator.\nside_effects:\n    Writes to standard output with blocking I/O.\n\"\"\"\nmeta effect(\"blocking\") verb stream() -> Result[Int, IoError] { erg buffer = Buffer[0]; append(ins buffer, 115); append(ins buffer, 116); append(ins buffer, 114); append(ins buffer, 101); append(ins buffer, 97); append(ins buffer, 109); write(buffer: abs buffer)?; return Result[Int, IoError].Ok(0); }\n\"\"\"Entry point that runs stream, ignoring its result, and returns 42; it declares the blocking effect that stream requires.\"\"\"\nmeta effect(\"blocking\") verb main() -> Int { erg streamed = stream(); case dat streamed { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; return 42; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("stream fixture should run");
    assert_eq!(execution.status.code(), Some(42));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_cursor_reader_uses_static_generic_dispatch() {
    let (root, input, output) = project(
        "cursor-reader",
        "open cursor;\nopen buffered;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "buffered.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write the bytes Cur into an in-memory cursor, seek back to the start, read them into a second buffer and print it.\noutputs:\n    0.\nownership:\n    The payload is borrowed by cursor_write; the cursor and output are lent exclusively to the cursor calls.\nside_effects:\n    Writes the result to standard output and flushes it.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg payload = Buffer[0]; append(ins payload, 67); append(ins payload, 117); append(ins payload, 114); erg storage = Buffer[0]; erg cursor = Cursor { buffer: storage, position: 0, }; erg written = cursor_write(self: ins cursor, buffer: abs payload); case dat written { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; erg offset = 0; erg sought = seek(self: ins cursor, offset: offset); case dat sought { Result.Ok(_) => {}, Result.Err(_) => { return 92; }, }; erg output = Buffer[0]; erg read_back = cursor_read(self: ins cursor, buffer: ins output); case dat read_back { Result.Ok(_) => {}, Result.Err(_) => { return 93; }, }; print(buffer: abs output); flush(); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("cursor fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"Cur");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_buffered_reader_specializes_cursor() {
    let (root, input, output) = project(
        "buffered-cursor",
        "open cursor;\nopen buffered;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "buffered.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Wrap an in-memory cursor holding the bytes Hi in a buffered reader, refill it and print the buffered bytes.\noutputs:\n    0.\nownership:\n    The cursor moves into the reader; the reader buffer is borrowed by printb.\nside_effects:\n    Reads from the cursor, writes to standard output and flushes it.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg source_bytes = Buffer[0]; append(ins source_bytes, 72); append(ins source_bytes, 105); erg source = Cursor { buffer: source_bytes, position: 0, }; erg storage = Buffer[0]; erg reader: BufferedReader[Cursor] = BufferedReader[Cursor] { source: source, buffer: storage, }; erg refilled = refill(reader: ins reader); case dat refilled { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; print(buffer: abs reader.buffer); flush(); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("buffered Cursor fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"Hi");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_buffered_writer_specializes_cursor() {
    let (root, input, output) = project(
        "buffered-writer-cursor",
        "open cursor;\nopen buffered;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "buffered.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write the bytes OK through a buffered writer with a four-byte buffer over a cursor, flush it and print the cursor contents.\noutputs:\n    0.\nownership:\n    The cursor moves into the writer; the target buffer is borrowed by printb.\nside_effects:\n    Writes to the cursor and to standard output and flushes both.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg storage = Buffer[0]; erg target = Cursor { buffer: storage, position: 0, }; erg scratch = Buffer[0]; erg capacity = 4; erg reserved = reserve(buffer: ins scratch, capacity: capacity); case dat reserved { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; erg writer: BufferedWriter[Cursor] = BufferedWriter[Cursor] { target: target, buffer: scratch, }; erg payload = Buffer[0]; append(ins payload, 79); append(ins payload, 75); erg buffered = buffered_write(writer: ins writer, input: abs payload); case dat buffered { Result.Ok(_) => {}, Result.Err(_) => { return 92; }, }; erg flushed = flush_buffer(writer: ins writer); case dat flushed { Result.Ok(_) => {}, Result.Err(_) => { return 93; }, }; print(buffer: abs writer.target.buffer); flush(); return 0; }\n",
    );
    build(&input, &output);
    let execution =
        Command::new(&output).output().expect("buffered Cursor writer fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"OK");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_buffered_writer_defers_target_write_until_flush() {
    let (root, input, output) = project(
        "buffered-writer-deferred",
        "open cursor;\nopen buffered;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "buffered.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Write a payload through a buffered writer and report the position of the underlying cursor.\ninputs:\n    writer: exclusive ins loan of BufferedWriter over a Cursor; payload: borrowed Buffer to write.\noutputs:\n    The cursor position as Int after the write.\nownership:\n    The writer is an exclusive ins loan that is mutated; the payload is borrowed.\nside_effects:\n    Writes to the buffered writer and may flush to the cursor.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb measure(ins writer: BufferedWriter[Cursor], abs payload: Buffer) -> Int { erg buffered = buffered_write(writer: ins writer, input: abs payload); case dat buffered { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; return writer.target.position; }\n\"\"\"\ncontract:\npurpose:\n    Check that a short buffered write stays in the writer buffer, by returning the cursor position measured before the explicit flush.\noutputs:\n    The cursor position before the flush; the test expects 0.\nownership:\n    The cursor moves into the writer, which is flushed after the measurement.\nside_effects:\n    Writes to the cursor and flushes the writer.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg storage = Buffer[0]; erg target = Cursor { buffer: storage, position: 0, }; erg scratch = Buffer[0]; erg capacity = 4; erg reserved = reserve(buffer: ins scratch, capacity: capacity); case dat reserved { Result.Ok(_) => {}, Result.Err(_) => { return 92; }, }; erg writer: BufferedWriter[Cursor] = BufferedWriter[Cursor] { target: target, buffer: scratch, }; erg payload = Buffer[0]; append(ins payload, 79); append(ins payload, 75); erg before = measure(writer: ins writer, payload: abs payload); erg flushed = flush_buffer(writer: ins writer); case dat flushed { Result.Ok(_) => {}, Result.Err(_) => { return 93; }, }; return before; }\n",
    );
    build(&input, &output);
    let execution =
        Command::new(&output).output().expect("buffered writer deferred fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_copy_propagates_reader_failure() {
    let (root, input, output) = project(
        "copy-reader-error",
        "open cursor;\nopen copy;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "copy.act", "reader.act", "writer.act", "error.act"],
        "import { open io }; struct BrokenReader { erg marker: Int, } perform Reader for BrokenReader { verb read(ins self: BrokenReader, ins buffer: Buffer) -> Result[Int, IoError] { return Result[Int, IoError].Err(IoError.Failed); } }\n\"\"\"\ncontract:\npurpose:\n    Copy a stream from a reader that always fails into a cursor and return 0 only when the failure is IoError.Failed.\noutputs:\n    0 when the copy fails with IoError.Failed, 1 for another error or success.\nownership:\n    The reader and writer are lent exclusively to copy_stream.\nerrors:\n    The Failed error of the broken reader must be reported unchanged.\nside_effects:\n    Reads from the broken reader and writes to a cursor.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg reader = BrokenReader { marker: 0, }; erg output = Buffer[0]; erg writer = Cursor { buffer: output, position: 0, }; erg result = copy_stream(reader: ins reader, writer: ins writer); return case dat result { Result.Err(error) => case dat error { IoError.Failed => 0, IoError.EndOfStream => 1, IoError.InvalidInput => 1, IoError.InvalidData => 1, IoError.Unsupported => 1, IoError.PermissionDenied => 1, IoError.Busy => 1, IoError.CrossDevice => 1, IoError.AlreadyExists => 1, }, Result.Ok(_) => 1, }; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("copy reader error fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_copy_propagates_writer_failure() {
    let (root, input, output) = project(
        "copy-writer-error",
        "open cursor;\nopen copy;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "copy.act", "reader.act", "writer.act", "error.act"],
        "import { open io }; perform Writer for Int { verb write(ins self: Int, abs buffer: Buffer) -> Result[Int, IoError] { return Result[Int, IoError].Err(IoError.Failed); } verb flush(ins self: Int) -> Result[Int, IoError] { return Result[Int, IoError].Err(IoError.Failed); } }\n\"\"\"\ncontract:\npurpose:\n    Copy a stream from a cursor into a writer that does not support writing, and return 0 only when the copy fails with the expected IoError.\noutputs:\n    0 when the copy fails with the expected IoError, 1 for another error or success.\nownership:\n    The reader and the writer are lent exclusively to copy_stream.\nerrors:\n    The writer rejection must be reported as an IoError.\nside_effects:\n    Reads from a cursor.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg input = Buffer[0]; append(ins input, 65); erg reader = Cursor { buffer: input, position: 0, }; erg writer = 0; erg result = copy_stream(reader: ins reader, writer: ins writer); return case dat result { Result.Err(error) => case dat error { IoError.Failed => 0, IoError.EndOfStream => 1, IoError.InvalidInput => 1, IoError.InvalidData => 1, IoError.Unsupported => 1, IoError.PermissionDenied => 1, IoError.Busy => 1, IoError.CrossDevice => 1, IoError.AlreadyExists => 1, }, Result.Ok(_) => 1, }; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("copy writer error fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_cursor_seek_rejects_out_of_bounds_positions() {
    let (root, input, output) = project(
        "cursor-seek",
        "open cursor;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Seek a one-byte cursor to offset 2, past the end, and return 0 only when the seek is rejected.\noutputs:\n    0 when the seek fails, 1 when it succeeds.\nownership:\n    The cursor is lent exclusively to seek.\nerrors:\n    An offset beyond the buffer length must be rejected.\n\"\"\"\nverb main() -> Int { erg bytes = Buffer[0]; append(ins bytes, 88); erg cursor = Cursor { buffer: bytes, position: 0, }; erg offset = 2; erg result = seek(self: ins cursor, offset: offset); return case dat result { Result.Ok(_) => 1, Result.Err(_) => 0, }; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("seek fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn std_io_native_copy_transfers_cursor_streams_until_eof() {
    let (root, input, output) = project(
        "cursor-copy",
        "open cursor;\nopen copy;\nopen reader;\nopen writer;\nopen error;\n",
        &["cursor.act", "copy.act", "reader.act", "writer.act", "error.act"],
        "import { open io };\n\"\"\"\ncontract:\npurpose:\n    Copy the bytes ABC from one cursor to another, seek the target back to the start, read the bytes and print them.\noutputs:\n    0.\nownership:\n    Both cursors are lent exclusively to copy_stream and then the target is read through cursor_read.\nside_effects:\n    Writes the copied bytes to standard output and flushes it.\n\"\"\"\nmeta effect(\"filesystem\", \"blocking\") verb main() -> Int { erg input = Buffer[0]; append(ins input, 65); append(ins input, 66); append(ins input, 67); erg source = Cursor { buffer: input, position: 0, }; erg output = Buffer[0]; erg target = Cursor { buffer: output, position: 0, }; erg copied = copy_stream(reader: ins source, writer: ins target); case dat copied { Result.Ok(_) => {}, Result.Err(_) => { return 91; }, }; erg offset = 0; erg sought = seek(self: ins target, offset: offset); case dat sought { Result.Ok(_) => {}, Result.Err(_) => { return 92; }, }; erg result = Buffer[0]; erg read_back = cursor_read(self: ins target, buffer: ins result); case dat read_back { Result.Ok(_) => {}, Result.Err(_) => { return 93; }, }; print(buffer: abs result); flush(); return 0; }\n",
    );
    build(&input, &output);
    let execution = Command::new(&output).output().expect("copy fixture should run");
    assert_eq!(execution.status.code(), Some(0));
    assert_eq!(execution.stdout, b"ABC");
    let _ = fs::remove_dir_all(root);
}
