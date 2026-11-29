use object::{Object, ObjectSymbol};
use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn write_fixture(root: &std::path::Path, source: &str) {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"region_aggregate_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(source_root.join("main.act"), source).expect("fixture source should be written");
}

fn build_and_run(root: &std::path::Path) -> std::process::Output {
    let input = root.join("src/main.act");
    let output = root.join("region-fixture");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            input.to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .output()
        .expect("Actus build should start");
    assert!(
        build.status.success(),
        "Region fixture build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    Command::new(output).output().expect("Region fixture should run")
}

fn build_object(root: &std::path::Path) -> Vec<u8> {
    let input = root.join("src/main.act");
    let output = root.join("region-fixture.o");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            input.to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "obj",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .output()
        .expect("Actus object build should start");
    assert!(
        build.status.success(),
        "Region object build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    fs::read(output).expect("Region object should be readable")
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
fn build_and_run_with_backend(
    root: &std::path::Path,
    source: &str,
    backend: &str,
) -> std::process::Output {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("backend fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"region_backend_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\nverify_no_float_ir = true\n"
        ),
    )
    .expect("backend fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(source_root.join("main.act"), source)
        .expect("backend fixture source should be written");
    build_and_run(root)
}

#[cfg(all(unix, feature = "llvm"))]
#[test]
fn aggregate_region_lifecycle_builds_and_runs_through_llvm_cli() {
    let root = std::env::temp_dir().join(format!("actus-llvm-region-{}", unique_suffix()));
    let source = r#"import { open std::region };
"""
contract:
purpose:
    Open a one-element region of 16-byte arrays and drop it unused.
outputs:
    0 when the region opened, 1 when it did not.
ownership:
    The backing buffer is moved into the region and the region is dropped.
errors:
    A RegionError from region_open is mapped to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { drop(region); return 0; },
    };
}
"#;
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("LLVM Region source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"llvm_region_aggregate_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"llvm\"\nverify_no_float_ir = true\n",
    )
    .expect("LLVM Region manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(source_root.join("main.act"), source).expect("LLVM Region source should be written");
    let output = build_and_run(&root);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[cfg(all(unix, feature = "cranelift", feature = "llvm"))]
#[test]
fn aggregate_region_lifecycle_has_matching_hosted_backend_results() {
    let source = r#"import { open std::region };
"""
contract:
purpose:
    Open a one-element region of 16-byte arrays and drop it unused.
outputs:
    0 when the region opened, 1 when it did not.
ownership:
    The backing buffer is moved into the region and the region is dropped.
errors:
    A RegionError from region_open is mapped to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { drop(region); return 0; },
    };
}
"#;
    let cranelift_root =
        std::env::temp_dir().join(format!("actus-region-cross-backend-clif-{}", unique_suffix()));
    let llvm_root =
        std::env::temp_dir().join(format!("actus-region-cross-backend-llvm-{}", unique_suffix()));
    let cranelift = build_and_run_with_backend(&cranelift_root, source, "cranelift");
    let llvm = build_and_run_with_backend(&llvm_root, source, "llvm");
    assert_eq!(cranelift.status.code(), Some(0));
    assert_eq!(llvm.status.code(), Some(0));
    assert!(cranelift.stdout.is_empty());
    assert!(llvm.stdout.is_empty());
    assert!(cranelift.stderr.is_empty());
    assert!(llvm.stderr.is_empty());
    let _ = fs::remove_dir_all(cranelift_root);
    let _ = fs::remove_dir_all(llvm_root);
}

#[test]
fn aggregate_region_fixture_passes_semantic_analysis_separately() {
    let source = "\"\"\"Borrows a region of 16-byte arrays and does nothing with it; it exists so a call can take a borrowed region.\"\"\"\nverb inspect(abs values: Region[Array[u8, 16]]) { }";
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "semantic fixture lexing failed: {errors:?}");
    let program = actus::parser::parse(tokens).expect("semantic fixture should parse");
    actus::semantic::analyze(&program).expect("semantic fixture should analyze");
}

#[test]
fn aggregate_region_lifecycle_is_native() {
    let root = std::env::temp_dir().join(format!("actus-region-aggregate-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Write a source buffer into a region of 16-byte arrays, publish it, read it back, and close the region, reporting each failing step.
inputs:
    region: exclusive ins loan of Region of 16-byte arrays; source: borrowed Buffer written into element 0.
outputs:
    0 when every step succeeds, otherwise 2 for write, 3 for publish, 4 for read or 5 for close.
ownership:
    The region is an exclusive ins loan that is mutated and closed; the source is borrowed.
errors:
    Each RegionError maps to the exit code of its step.
side_effects:
    Writes, publishes and closes the region.
"""
verb finish_lifecycle(ins region: Region[Array[u8, 16]], abs source: Buffer) -> Int {
    erg index: u64 = 0u64;
    erg written = region_write(region: ins region, index: erg index, source: abs source);
    return case dat written {
        Result.Err(_) => 2,
        Result.Ok(_) => {
            erg published = region_publish(region: ins region);
            return case dat published {
                Result.Err(_) => 3,
                Result.Ok(_) => {
                    erg destination: Buffer = Buffer[16];
                    erg read = region_read(region: abs region, index: erg index, destination: ins destination);
                    return case dat read {
                        Result.Err(_) => 4,
                        Result.Ok(_) => {
                            erg closed = region_close(region: ins region);
                            return case dat closed {
                                Result.Err(_) => 5,
                                Result.Ok(_) => 0,
                            };
                        },
                    };
                },
            };
        },
    };
}

"""Checks that a 16-byte array has size 16 and alignment 1, returning 0 on success and 6 or 7 when the size or the alignment differs."""
verb verify_layout() -> Int {
    erg aggregate_size: u64 = size_of[Array[u8, 16]]();
    erg aggregate_alignment: u64 = align_of[Array[u8, 16]]();
    if aggregate_size != 16u64 { return 6; }
    if aggregate_alignment != 1u64 { return 7; }
    return 0;
}

"""
contract:
purpose:
    Verify the array layout, open a region of 16-byte arrays and run the full region lifecycle on it.
outputs:
    0 on success, the layout status when it differs, 1 when the region cannot be opened, otherwise the status of finish_lifecycle.
ownership:
    The backing buffer is moved into the region; the source buffer is borrowed by finish_lifecycle.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg layout_status: Int = verify_layout();
    if layout_status != 0 { return layout_status; }
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { erg source: Buffer = Buffer[16]; return finish_lifecycle(region: ins region, source: abs source); },
    };
}

"#,
    );
    let execution = build_and_run(&root);
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn aggregate_region_object_emission_exposes_runtime_bridges() {
    let root = std::env::temp_dir().join(format!("actus-region-object-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Open a one-element region of 16-byte arrays and drop the whole result without inspecting it.
outputs:
    0.
ownership:
    The backing buffer is moved into the region and the result is dropped.
errors:
    region_open can fail with a RegionError, which is discarded here.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    drop(opened);
    return 0;
}
"#,
    );
    let object = build_object(&root);
    let file = object::File::parse(object.as_slice()).expect("Region object should parse");
    let symbols = file.symbols().filter_map(|symbol| symbol.name().ok()).collect::<Vec<_>>();
    assert!(symbols.iter().any(|symbol| symbol.contains("region_5fopen")));
    assert!(symbols.iter().any(|symbol| symbol.contains("actus_region_drop")));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn region_layout_registry_stays_consistent_across_semantic_intrinsics_and_runtime_stride() {
    let root =
        std::env::temp_dir().join(format!("actus-region-layout-consistency-{}", unique_suffix()));
    let source = r#"
import { open std::region };

struct Pair {
    first: u16,
    second: u32,
}

pack Frame {
    erg storage: Array[u8, 16];
    layout little;
    fields {
        erg marker: u8 at 0;
        abs _reserved: u120 at 8 = 0;
    }
}

"""
contract:
purpose:
    Open a one-element region of 16-byte arrays over a given buffer and close it again.
inputs:
    backing: owned Buffer that becomes the region storage.
outputs:
    0 on success, 1 when the region cannot be opened, 2 when it cannot be closed.
ownership:
    The backing buffer is moved into the region and the region is closed.
errors:
    Open and close errors map to the exit codes 1 and 2.
side_effects:
    Allocates region storage and closes the region.
"""
meta effect("allocation")
verb open_and_close(dat backing: Buffer) -> Int {
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](
        backing: dat backing,
        logical_length: erg logical_length,
        window_start: erg window_start,
        window_count: erg window_count
    );
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => {
            erg closed = region_close(region: ins region);
            return case dat closed {
                Result.Err(_) => 2,
                Result.Ok(_) => 0,
            };
        },
    };
}

"""Entry point that checks the sizes and alignments of u32, byte arrays, nested arrays, Pair, Pair arrays and Frame, opens and closes a region over a 16-byte aggregate, and returns 0 or the number of the first failing check from 1 to 7."""
meta effect("allocation")
verb main() -> Int {
    if size_of[u32]() != 4u64 || align_of[u32]() != 4u64 { return 1; }
    if size_of[Array[u8, 16]]() != 16u64 || align_of[Array[u8, 16]]() != 1u64 { return 2; }
    if size_of[Array[Array[u8, 4], 4]]() != 16u64 || align_of[Array[Array[u8, 4], 4]]() != 1u64 { return 3; }
    if size_of[Pair]() != 8u64 || align_of[Pair]() != 4u64 { return 4; }
    if size_of[Array[Pair, 2]]() != 16u64 || align_of[Array[Pair, 2]]() != 4u64 { return 5; }
    if size_of[Frame]() != 16u64 || align_of[Frame]() != 1u64 { return 6; }

    erg aggregate: Buffer = Buffer[16];
    if open_and_close(backing: dat aggregate) != 0 { return 7; }
    return 0;
}
"#;
    write_fixture(&root, source);
    let status = build_and_run(&root);
    assert_eq!(status.status.code(), Some(0));
}

#[test]
fn hosted_bulk_range_accepts_the_configured_limit() {
    let root = std::env::temp_dir().join(format!("actus-region-range-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Bulk-write 131072 bytes into a u8 region, publish them, and bulk-read them back, checking the written and read counts.
inputs:
    region: exclusive ins loan of Region of u8 values; source: borrowed Buffer of 131072 bytes.
outputs:
    0 when the counts match, 2 or 4 or 5 for a write, publish or read error, 3 for a short write, 6 for a short read.
ownership:
    The region is an exclusive ins loan that is mutated; the source is borrowed.
errors:
    Each RegionError maps to the exit code of its step.
side_effects:
    Writes and publishes the region contents.
"""
verb copy_bulk(ins region: Region[u8], abs source: Buffer) -> Int {
    erg start: u64 = 0u64;
    erg count: u64 = 131072u64;
    erg written = region_write_range(region: ins region, start_index: erg start, element_count: erg count, source: abs source);
    return case dat written {
        Result.Err(_) => 2,
        Result.Ok(value) => {
            if value != count { return 3; }
            erg published = region_publish(region: ins region);
            return case dat published {
                Result.Err(_) => 4,
                Result.Ok(_) => {
                    erg destination: Buffer = Buffer[131072];
                    erg read = region_read_range(region: abs region, start_index: erg start, element_count: erg count, destination: ins destination);
                    return case dat read {
                        Result.Err(_) => 5,
                        Result.Ok(read_count) => if read_count == count { return 0; } else { return 6; },
                    };
                },
            };
        },
    };
}

"""
contract:
purpose:
    Open a u8 region of 131072 elements and run the bulk copy round trip on it.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of copy_bulk.
ownership:
    The backing buffer is moved into the region; the source buffer is borrowed by copy_bulk.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[131072];
    erg logical_length: u64 = 131072u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 131072u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { erg source: Buffer = Buffer[131072]; return copy_bulk(region: ins region, source: abs source); },
    };
}
"#,
    );
    let execution = build_and_run(&root);
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn aggregate_region_rejects_wrong_buffer_without_dirtying_state() {
    let root =
        std::env::temp_dir().join(format!("actus-region-invalid-buffer-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Try to write a source that is one byte too short into a 16-byte element, and check that the write fails and leaves the region clean.
inputs:
    region: exclusive ins loan of Region of 16-byte arrays.
outputs:
    0 when the short write is rejected, the region is not dirty and it closes, 2 when the write succeeds, 3 or 4 for dirty-state problems, 5 when the close fails.
ownership:
    The region is an exclusive ins loan and is closed here; the source is borrowed.
errors:
    The expected RegionError of the write is the success path; other statuses signal unexpected behavior.
side_effects:
    Closes the region.
"""
verb reject_write(ins region: Region[Array[u8, 16]]) -> Int {
    erg source: Buffer = Buffer[15];
    erg index: u64 = 0u64;
    erg written = region_write(region: ins region, index: erg index, source: abs source);
    return case dat written {
        Result.Ok(_) => 2,
        Result.Err(_) => {
            erg dirty = region_dirty(region: abs region);
            return case dat dirty {
                Result.Err(_) => 3,
                Result.Ok(value) => {
                    if value != 0 { return 4; }
                    erg closed = region_close(region: ins region);
                    return case dat closed { Result.Err(_) => 5, Result.Ok(_) => 0, };
                },
            };
        },
    };
}

"""
contract:
purpose:
    Open a region of 16-byte arrays and run the rejected short write check on it.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of reject_write.
ownership:
    The backing buffer is moved into the region and the region is handed to reject_write.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { return reject_write(region: ins region); },
    };
}
"#,
    );
    let execution = build_and_run(&root);
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn aggregate_region_rejects_wrong_destination_size() {
    let root =
        std::env::temp_dir().join(format!("actus-region-invalid-destination-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Try to read an element into a destination that is one byte too short, check that the read fails, and close the region.
inputs:
    region: exclusive ins loan of Region of 16-byte arrays.
outputs:
    0 when the short read is rejected and the region closes, 2 when the read succeeds, 3 when the close fails.
ownership:
    The region is an exclusive ins loan and is closed here; the destination is borrowed.
errors:
    The expected RegionError of the read is the success path.
side_effects:
    Closes the region.
"""
verb reject_read(ins region: Region[Array[u8, 16]]) -> Int {
    erg destination: Buffer = Buffer[15];
    erg index: u64 = 0u64;
    erg read = region_read(region: abs region, index: erg index, destination: ins destination);
    return case dat read {
        Result.Ok(_) => 2,
        Result.Err(_) => {
            erg closed = region_close(region: ins region);
            return case dat closed { Result.Err(_) => 3, Result.Ok(_) => 0, };
        },
    };
}

"""
contract:
purpose:
    Open a region of 16-byte arrays and run the rejected short read check on it.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of reject_read.
ownership:
    The backing buffer is moved into the region and the region is handed to reject_read.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[16];
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[Array[u8, 16]](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { return reject_read(region: ins region); },
    };
}
"#,
    );
    let execution = build_and_run(&root);
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_bulk_range_rejects_payload_above_the_limit() {
    let root = std::env::temp_dir().join(format!("actus-region-range-limit-{}", unique_suffix()));
    write_fixture(
        &root,
        r#"import { open std::region };

"""
contract:
purpose:
    Try to bulk-write one more element than the region holds, and check that the write fails and leaves the region clean.
inputs:
    region: exclusive ins loan of Region of u8 values of length 131073.
outputs:
    0 when the oversized write is rejected, the region is not dirty and it closes, 2 when the write succeeds, 3 or 4 for dirty-state problems, 5 when the close fails.
ownership:
    The region is an exclusive ins loan and is closed here; the source is borrowed.
errors:
    The expected RegionError of the write is the success path.
side_effects:
    Closes the region.
"""
verb reject_bulk(ins region: Region[u8]) -> Int {
    erg source: Buffer = Buffer[131073];
    erg start: u64 = 0u64;
    erg count: u64 = 131073u64;
    erg written = region_write_range(region: ins region, start_index: erg start, element_count: erg count, source: abs source);
    return case dat written {
        Result.Ok(_) => 2,
        Result.Err(_) => {
            erg dirty = region_dirty(region: abs region);
            return case dat dirty {
                Result.Err(_) => 3,
                Result.Ok(value) => {
                    if value != 0 { return 4; }
                    erg closed = region_close(region: ins region);
                    return case dat closed { Result.Err(_) => 5, Result.Ok(_) => 0, };
                },
            };
        },
    };
}

"""
contract:
purpose:
    Open a u8 region of 131073 elements and run the rejected oversized bulk write check on it.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of reject_bulk.
ownership:
    The backing buffer is moved into the region and the region is handed to reject_bulk.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[131073];
    erg logical_length: u64 = 131073u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 131073u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => { return reject_bulk(region: ins region); },
    };
}
"#,
    );
    let execution = build_and_run(&root);
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}
