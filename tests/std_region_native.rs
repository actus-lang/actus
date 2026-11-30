use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use object::{Object, ObjectSection, ObjectSymbol};

#[cfg(feature = "llvm")]
const HOST_OBJECT_BACKEND: &str = "llvm";
#[cfg(all(not(feature = "llvm"), feature = "cranelift"))]
const HOST_OBJECT_BACKEND: &str = "cranelift";

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn write_region_object_fixture(root: &std::path::Path, logical_length: &str) {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_object_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        format!(
            "import {{ open std::region }};\n\"\"\"\ncontract:\npurpose:\n    Open a region over a four-byte backing buffer with the logical length chosen by the test and drop the result.\noutputs:\n    0.\nownership:\n    The backing buffer is moved into the region call and the result is dropped.\nerrors:\n    region_open may fail with a RegionError for an unsupported logical length; the result is discarded.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int {{ erg backing: Buffer = Buffer[4]; erg logical_length: u64 = {logical_length}; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); drop(opened); return 0; }}\n"
        ),
    )
    .expect("fixture source should be written");
}

fn write_inline_object_fixture(root: &std::path::Path) {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root).expect("inline fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"inline_object_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("inline fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "\"\"\"Entry point that creates a two-element u32 array and returns the first element as Int.\"\"\"\nverb main() -> Int { erg values: Array[u32, 2] = Array[u32, 2](); return values[0u32] as Int; }\n",
    )
    .expect("inline fixture source should be written");
}

fn build_region_object(root: &std::path::Path) -> Vec<u8> {
    let input = root.join("src/main.act");
    let output = root.join("region.o");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            input.to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--backend",
            HOST_OBJECT_BACKEND,
            "--emit",
            "obj",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .output()
        .expect("Actus object build should start");
    assert!(
        build.status.success(),
        "hosted Region object build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    fs::read(output).expect("read generated Region object")
}

#[cfg(all(not(target_os = "macos"), feature = "cranelift", feature = "llvm"))]
fn write_freestanding_region_fixture(root: &std::path::Path, backend: &str) {
    let source_root = root.join("src");
    fs::create_dir_all(&source_root)
        .expect("freestanding parity source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"freestanding_region_parity\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nsource_root = \"src\"\nentry = \"boot\"\n\n[build]\nruntime = \"std\"\ntarget = \"x86_64-unknown-uefi\"\nentry_contract = \"freestanding\"\nbackend = \"{backend}\"\nverify_no_float_ir = true\n"
        ),
    )
    .expect("freestanding parity manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Open a one-element u8 region over the given backing buffer and return without closing it.\ninputs:\n    backing: owned Buffer that becomes the region storage.\noutputs:\n    0 when the region opened, 1 when it did not.\nownership:\n    The backing buffer is moved into the region; the region is not used afterwards.\nerrors:\n    A RegionError from region_open is mapped to the exit code 1.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\") verb boot(erg backing: Buffer) -> Int { erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(_region) => { return 0; }, }; }\n",
    )
    .expect("freestanding parity source should be written");
}

#[cfg(all(not(target_os = "macos"), feature = "cranelift", feature = "llvm"))]
fn freestanding_undefined_symbols(object_bytes: &[u8]) -> Vec<String> {
    let file = object::File::parse(object_bytes).expect("freestanding parity object should parse");
    let mut symbols = file
        .symbols()
        .filter(|symbol| symbol.is_undefined())
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect::<Vec<_>>();
    symbols.sort();
    symbols.dedup();
    symbols
}

fn build_object(root: &std::path::Path) -> Vec<u8> {
    let input = root.join("src/main.act");
    let output = root.join("main.o");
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
        "inline object build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    fs::read(output).expect("read generated inline object")
}

#[test]
fn hosted_std_region_operations_build_and_run() {
    let root = std::env::temp_dir().join(format!("actus-std-region-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Open a one-element u32 region over a four-byte buffer and read element 0 into a destination buffer.\noutputs:\n    0 on success, 1 when the region cannot be opened, 2 when the read fails.\nownership:\n    The backing buffer is moved into the region; the destination buffer is borrowed by the read.\nerrors:\n    region_open and region_read errors map to the exit codes 1 and 2.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[4]; erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg destination: Buffer = Buffer[4]; erg index: u64 = 0u64; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read { Result.Err(_) => 2, Result.Ok(_) => 0, }; }, }; }",
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted std region build failed: {status}");

    let execution = Command::new(&output).output().expect("region executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[cfg(all(not(target_os = "macos"), feature = "cranelift", feature = "llvm"))]
#[test]
fn freestanding_region_objects_have_compatible_backend_runtime_symbols() {
    let cranelift_root =
        std::env::temp_dir().join(format!("actus-freestanding-region-clif-{}", unique_suffix()));
    let llvm_root =
        std::env::temp_dir().join(format!("actus-freestanding-region-llvm-{}", unique_suffix()));
    write_freestanding_region_fixture(&cranelift_root, "cranelift");
    write_freestanding_region_fixture(&llvm_root, "llvm");
    let cranelift_symbols = freestanding_undefined_symbols(&build_region_object(&cranelift_root));
    let llvm_symbols = freestanding_undefined_symbols(&build_region_object(&llvm_root));
    let optional_cleanup = ["actus_buffer_drop", "actus_enum_drop"];
    let mut cranelift_semantic = cranelift_symbols
        .iter()
        .filter(|symbol| {
            symbol.starts_with("actus_") && !optional_cleanup.contains(&symbol.as_str())
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut llvm_semantic = llvm_symbols
        .iter()
        .filter(|symbol| {
            symbol.starts_with("actus_") && !optional_cleanup.contains(&symbol.as_str())
        })
        .cloned()
        .collect::<Vec<_>>();
    cranelift_semantic.sort();
    llvm_semantic.sort();
    assert_eq!(cranelift_semantic, llvm_semantic);
    assert_eq!(llvm_semantic, ["actus_region_drop", "actus_region_open"]);
    assert!(cranelift_symbols.iter().all(|symbol| symbol.starts_with("actus_")));
    assert!(llvm_symbols.iter().all(|symbol| symbol.starts_with("actus_") || symbol == "__chkstk"));
    let _ = fs::remove_dir_all(cranelift_root);
    let _ = fs::remove_dir_all(llvm_root);
}

#[test]
fn hosted_std_region_inspection_and_clean_remap_run_natively() {
    let root = std::env::temp_dir().join(format!("actus-std-region-remap-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-remap-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_remap_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"import { open std::region };
"""
contract:
purpose:
    Read the window start of a region and check that it is 0.
inputs:
    region: borrowed Region of u32 values.
outputs:
    0 when the window start is 0, 1 when it cannot be read, 2 when it differs.
ownership:
    The region is a borrowed abs view and is only read.
errors:
    A RegionError from region_window_start maps to 1.
"""
verb check_start(abs region: Region[u32]) -> Int {
    erg result = region_window_start(region: abs region);
    return case dat result { Result.Err(_) => 1, Result.Ok(value) => if value == 0u64 { return 0; } else { return 2; }, };
}

"""
contract:
purpose:
    Read the generation of a region and check that it is 2.
inputs:
    region: borrowed Region of u32 values.
outputs:
    0 when the generation is 2, 1 when it cannot be read, 2 when it differs.
ownership:
    The region is a borrowed abs view and is only read.
errors:
    A RegionError from region_generation maps to 1.
"""
verb check_generation(abs region: Region[u32]) -> Int {
    erg result = region_generation(region: abs region);
    return case dat result { Result.Err(_) => 1, Result.Ok(value) => if value == 2u64 { return 0; } else { return 2; }, };
}
"""
contract:
purpose:
    Open a four-element u32 region, remap it to a new backing window starting at element 2, and check the window start and generation before and after.
outputs:
    0 on success, 20 when the region cannot be opened, 21 to 25 for the failing check or step.
ownership:
    The backing and replacement buffers are moved into the region calls; the region is closed at the end.
errors:
    Open, remap and close errors map to the exit codes 20, 22 and 25.
side_effects:
    Allocates region storage, remaps the window and closes the region.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[4];
    erg logical_length: u64 = 4u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 20,
        Result.Ok(region) => {
            erg before = check_start(region: abs region);
            if before != 0 { return 21; }
            erg replacement: Buffer = Buffer[8];
            erg replacement_start: u64 = 2u64;
            erg replacement_count: u64 = 2u64;
            erg remapped = region_remap(region: ins region, backing: dat replacement, window_start: erg replacement_start, window_count: erg replacement_count);
            return case dat remapped {
                Result.Err(_) => 22,
                Result.Ok(generation) => {
                    if generation != 2u64 { return 23; }
                    erg after = check_generation(region: abs region);
                    if after != 0 { return 24; }
                    erg closed = region_close(region: ins region);
                    return case dat closed { Result.Err(_) => 25, Result.Ok(_) => 0, };
                },
            };
        },
    };
}
"#,
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted Region remap build failed: {status}");

    let execution = Command::new(&output).output().expect("Region remap executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_std_region_bounded_ranges_run_natively() {
    let root = std::env::temp_dir().join(format!("actus-std-region-range-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-range-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_range_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"import { open std::region };
"""
contract:
purpose:
    Publish a region of u32 values, read two elements back with a range read, and check that reading an empty range at the end succeeds with count 0.
inputs:
    region: exclusive ins loan of Region of u32 values.
outputs:
    0 on success, 6 when publishing fails, 7 or 9 when a read fails, 8 or 10 for a wrong count.
ownership:
    The region is an exclusive ins loan that is published and then read.
errors:
    Each RegionError maps to the exit code of its step.
side_effects:
    Publishes the region contents.
"""
verb verify_published(ins region: Region[u32]) -> Int {
    erg published = region_publish(region: ins region);
    return case dat published {
        Result.Err(_) => 6,
        Result.Ok(_) => {
            erg destination: Buffer = Buffer[8];
            erg read_start: u64 = 0u64;
            erg range_count: u64 = 2u64;
            erg read = region_read_range(region: abs region, start_index: erg read_start, element_count: erg range_count, destination: ins destination);
            return case dat read {
                Result.Err(_) => 7,
                Result.Ok(count) => {
                    if count != 2u64 { return 8; }
                    erg empty: Buffer = Buffer[0];
                    erg empty_start: u64 = 4u64;
                    erg empty_count: u64 = 0u64;
                    erg no_op = region_read_range(region: abs region, start_index: erg empty_start, element_count: erg empty_count, destination: ins empty);
                    return case dat no_op { Result.Err(_) => 9, Result.Ok(empty_result) => if empty_result == 0u64 { return 0; } else { return 10; }, };
                },
            };
        },
    };
}
"""
contract:
purpose:
    Check that a range write crossing the end of the window is rejected, then write a valid two-element range and verify it by publishing.
inputs:
    region: exclusive ins loan of Region of u32 values; source: borrowed Buffer holding the elements.
outputs:
    0 on success, 3 when the crossing write is accepted, 4 or 5 when the valid write fails or reports a wrong count, otherwise the status of verify_published.
ownership:
    The region is an exclusive ins loan that is mutated; the source is borrowed.
errors:
    The crossing write must report a RegionError.
side_effects:
    Writes the valid range into the region.
"""
verb verify_ranges(ins region: Region[u32], abs source: Buffer) -> Int {
    erg crossing_start: u64 = 1u64;
    erg range_count: u64 = 2u64;
    erg crossing = region_write_range(region: ins region, start_index: erg crossing_start, element_count: erg range_count, source: abs source);
    erg crossed = case dat crossing { Result.Err(_) => 0, Result.Ok(_) => 2, };
    if crossed != 0 { return 3; }
    erg write_start: u64 = 0u64;
    erg written = region_write_range(region: ins region, start_index: erg write_start, element_count: erg range_count, source: abs source);
    return case dat written { Result.Err(_) => 4, Result.Ok(count) => if count == 2u64 { return verify_published(region: ins region); } else { return 5; }, };
}
"""
contract:
purpose:
    Open a four-element u32 region with a two-element window and run the range write checks on it.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of verify_ranges.
ownership:
    The backing and source buffers are owned locally; the region is handed to verify_ranges.
errors:
    Open errors map to the exit code 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[8];
    erg source: Buffer = Buffer[8];
    erg logical_length: u64 = 4u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 2u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { return verify_ranges(region: ins region, source: abs source); }, };
}
"#,
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted Region range build failed: {status}");

    let execution = Command::new(&output).output().expect("Region range executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_std_region_volatile_ranges_run_with_explicit_effects() {
    let root = std::env::temp_dir().join(format!("actus-std-region-volatile-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-volatile-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_volatile_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"import { open std::region };
"""
contract:
purpose:
    Open a two-byte region, write two bytes with a volatile range write, read them back with a volatile range read and compare them.
outputs:
    0 on success, 1 when the region cannot be opened, 2 to 5 for the failing step or a data mismatch.
ownership:
    The backing buffer is moved into the region; the source and destination buffers are borrowed.
errors:
    Open, volatile write and volatile read errors map to distinct exit codes.
side_effects:
    Allocates region storage and performs volatile accesses.
"""
meta effect("allocation", "volatile")
verb main() -> Int {
    erg backing: Buffer = Buffer[2];
    erg source: Buffer = Buffer[0];
    append(source, 41u8);
    append(source, 42u8);
    erg logical_length: u64 = 2u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 2u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => {
            erg access_start: u64 = 0u64;
            erg access_count: u64 = 2u64;
            erg written = region_volatile_write_range(region: ins region, start_index: erg access_start, element_count: erg access_count, source: abs source);
            return case dat written {
                Result.Err(_) => 2,
                Result.Ok(count) => {
                    if count != 2u64 { return 3; }
                    erg destination: Buffer = Buffer[2];
                    erg read = region_volatile_read_range(region: abs region, start_index: erg access_start, element_count: erg access_count, destination: ins destination);
                    return case dat read {
                        Result.Err(_) => 4,
                        Result.Ok(read_count) => if read_count == 2u64 && destination[0u32] == 41u8 && destination[1u32] == 42u8 { return 0; } else { return 5; },
                    };
                },
            };
        },
    };
}
"#,
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted volatile Region build failed: {status}");
    let execution = Command::new(&output).output().expect("volatile executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_std_region_accepts_exact_128_kib_bulk_transfer() {
    let root = std::env::temp_dir().join(format!("actus-std-region-128k-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-128k-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_128k_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Open a u8 region of 131072 elements, bulk-write and publish all elements, bulk-read them back and close the region.\noutputs:\n    0 on success, otherwise 1 to 6 for the failing step.\nownership:\n    The backing buffer is moved into the region; the source and destination buffers are borrowed.\nerrors:\n    Each RegionError maps to the exit code of its step.\nside_effects:\n    Allocates region storage, writes and closes the region.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[131072]; erg logical_length: u64 = 131072u64; erg window_start: u64 = 0u64; erg window_count: u64 = 131072u64; erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg source: Buffer = Buffer[131072]; erg start: u64 = 0u64; erg count: u64 = 131072u64; erg written = region_write_range(region: ins region, start_index: erg start, element_count: erg count, source: abs source); return case dat written { Result.Err(_) => 2, Result.Ok(_) => { erg published = region_publish(region: ins region); return case dat published { Result.Err(_) => 3, Result.Ok(_) => { erg destination: Buffer = Buffer[131072]; erg read = region_read_range(region: abs region, start_index: erg start, element_count: erg count, destination: ins destination); return case dat read { Result.Err(_) => 4, Result.Ok(value) => { if value != 131072u64 { return 5; } erg closed = region_close(region: ins region); return case dat closed { Result.Err(_) => 6, Result.Ok(_) => 0, }; }, }; }, }; }, }; }, }; }",
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted 128 KiB Region build failed: {status}");

    let execution = Command::new(&output).output().expect("128 KiB Region executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_std_region_write_publish_and_read_are_visible() {
    let root = std::env::temp_dir().join(format!("actus-std-region-write-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-write-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_write_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Open a one-element u32 region, write, publish and read element 0, and close the region, dropping the close result.\noutputs:\n    0 on success, otherwise 1 to 4 for the failing step.\nownership:\n    The backing buffer is moved into the region; the source and destination buffers are borrowed.\nerrors:\n    Each RegionError maps to the exit code of its step.\nside_effects:\n    Allocates region storage, writes and closes the region.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[4]; erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg source: Buffer = Buffer[4]; erg index: u64 = 0u64; erg written = region_write(region: ins region, index: erg index, source: abs source); return case dat written { Result.Err(_) => 2, Result.Ok(_) => { erg published = region_publish(region: ins region); return case dat published { Result.Err(_) => 3, Result.Ok(_) => { erg destination: Buffer = Buffer[4]; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read { Result.Err(_) => 4, Result.Ok(_) => { erg closed = region_close(region: ins region); drop(closed); return 0; }, }; }, }; }, }; }, }; }",
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted std region write build failed: {status}");

    let execution = Command::new(&output).output().expect("region executable should run");
    assert_eq!(execution.status.code(), Some(0));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_std_region_rejects_out_of_window_read_without_trap() {
    let root = std::env::temp_dir().join(format!("actus-std-region-bounds-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-bounds-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_bounds_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Open a one-element u32 region, then read index 1, which is out of range, and expect the read to fail.\noutputs:\n    0 when the out-of-range read fails as expected, 1 when the region cannot be opened, 2 when the read unexpectedly succeeds.\nownership:\n    The backing buffer is moved into the region; the destination buffer is borrowed by the read.\nerrors:\n    region_read must report a RegionError for the out-of-range index.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[4]; erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg destination: Buffer = Buffer[4]; erg index: u64 = 1u64; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read { Result.Err(_) => 0, Result.Ok(_) => 2, }; }, }; }\n",
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus bounds build should start");
    assert!(status.success(), "hosted Region bounds build failed: {status}");

    let execution = Command::new(&output).output().expect("bounds executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

/// REQ-OWN-0072
#[test]
fn hosted_std_region_pinning_blocks_remap_until_unpinned() {
    let root = std::env::temp_dir().join(format!("actus-std-region-pinning-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-pinning-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_pinning_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Pin a region, check that it reports as pinned, verify that remapping a pinned region is rejected, then unpin and close it.\noutputs:\n    0 on success, otherwise 1 to 7 for the failing step.\nownership:\n    The region is lent exclusively to the pin, remap, unpin and close calls.\nerrors:\n    Remapping a pinned region must fail; every other RegionError maps to an exit code.\nside_effects:\n    Allocates region storage, pins, unpins and closes the region.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[4]; erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg pinned = region_pin(region: ins region); return case dat pinned { Result.Err(_) => 2, Result.Ok(_) => { erg state = region_pinned(region: abs region); return case dat state { Result.Err(_) => 3, Result.Ok(value) => { if value != 1 { return 4; } erg replacement: Buffer = Buffer[4]; erg remapped = region_remap(region: ins region, backing: dat replacement, window_start: erg window_start, window_count: erg window_count); return case dat remapped { Result.Ok(_) => 5, Result.Err(_) => { erg unpinned = region_unpin(region: ins region); return case dat unpinned { Result.Err(_) => 6, Result.Ok(_) => { erg closed = region_close(region: ins region); return case dat closed { Result.Err(_) => 7, Result.Ok(_) => 0, }; }, }; }, }; }, }; }, }; }, }; }",
    )
    .expect("fixture source should be written");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .output()
        .expect("Actus pinning fixture should build");
    assert!(
        build.status.success(),
        "pinning fixture build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(&output).output().expect("pinning fixture should run");
    assert!(run.status.success(), "pinning fixture returned {:?}", run.status);
    let _ = fs::remove_dir_all(root);
}

/// REQ-CLEAN-0074
#[test]
fn hosted_std_region_rejects_access_after_close_without_trap() {
    let root = std::env::temp_dir().join(format!("actus-std-region-closed-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-closed-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_closed_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        "import { open std::region };\n\"\"\"\ncontract:\npurpose:\n    Close a region and check that reading from it afterwards fails.\noutputs:\n    0 when the read after close fails, 1 or 2 when open or close fails, 3 when the read succeeds.\nownership:\n    The region is lent exclusively to close and then borrowed by read.\nerrors:\n    The read after close must report a RegionError.\nside_effects:\n    Allocates region storage and closes the region.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int { erg backing: Buffer = Buffer[4]; erg logical_length: u64 = 1u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { erg closed = region_close(region: ins region); return case dat closed { Result.Err(_) => 2, Result.Ok(_) => { erg destination: Buffer = Buffer[4]; erg index: u64 = 0u64; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read { Result.Err(_) => 0, Result.Ok(_) => 3, }; }, }; }, }; }\n",
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus closed-region build should start");
    assert!(status.success(), "hosted closed Region build failed: {status}");

    let execution = Command::new(&output).output().expect("closed-region executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

/// REQ-OWN-0069, REQ-OWN-0070, REQ-CLEAN-0073, REQ-CLEAN-0075
#[test]
fn hosted_std_region_cleanup_handles_early_return_and_nested_transfer() {
    let root = std::env::temp_dir().join(format!("actus-std-region-cleanup-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-cleanup-example");
    fs::create_dir_all(&source_root).expect("fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_cleanup_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"import { open std::region };
"""Takes ownership of a region of u32 values and returns 0; the region is released when the verb ends."""
verb consume_region(dat region: Region[u32]) -> Int {
    return 0;
}
"""
contract:
purpose:
    Open a region over the given buffer and return from the Ok arm without closing it, so the region is released at the early return.
inputs:
    backing: owned Buffer that becomes the region storage.
outputs:
    0 when the region opened, 1 when it did not.
ownership:
    The backing buffer is moved into the region, which is released at the early return.
errors:
    A RegionError from region_open maps to 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb open_and_return(dat backing: Buffer) -> Int {
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened { Result.Err(_) => 1, Result.Ok(region) => { return 0; }, };
}
"""
contract:
purpose:
    Open a region over the given buffer and transfer ownership of it to consume_region.
inputs:
    backing: owned Buffer that becomes the region storage.
outputs:
    The result of consume_region, or 2 when the region cannot be opened.
ownership:
    The region is moved into consume_region.
errors:
    A RegionError from region_open maps to 2.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb open_and_transfer(dat backing: Buffer) -> Int {
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened { Result.Err(_) => 2, Result.Ok(region) => { return consume_region(region: dat region); }, };
}
"""
contract:
purpose:
    Open a region and release it on only one branch of a conditional, checking that the region is cleaned up on each path.
inputs:
    backing: owned Buffer that becomes the region storage.
outputs:
    0 on the taken branch, 5 on the other, or 4 when the region cannot be opened.
ownership:
    The region is released at the end of its scope on every path.
errors:
    A RegionError from region_open maps to 4.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb open_and_branch(dat backing: Buffer) -> Int {
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened { Result.Err(_) => 4, Result.Ok(region) => { erg branch: Bool = true; if branch { return 0; } return 5; }, };
}
"""
contract:
purpose:
    Open a one-element region over a given buffer, then read an element into a one-byte destination, expecting the mismatched read to fail.
inputs:
    backing: owned Buffer that becomes the region storage.
outputs:
    0 when the read fails as expected, 6 when the region cannot be opened, 7 when the read succeeds.
ownership:
    The region is released at the end of the verb; the destination buffer is borrowed by the read.
errors:
    The expected RegionError of the read is the success path.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb open_and_fail(dat backing: Buffer) -> Int {
    erg logical_length: u64 = 1u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u32](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened { Result.Err(_) => 6, Result.Ok(region) => { erg destination: Buffer = Buffer[1]; erg index: u64 = 0u64; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read { Result.Err(_) => 0, Result.Ok(_) => 7, }; }, };
}
"""Entry point that runs the open_and_return, open_and_transfer, open_and_branch and open_and_fail verbs on separate four-byte buffers and returns 0 when each region is cleaned up as expected, otherwise the status of the first failing verb."""
meta effect("allocation")
verb main() -> Int {
    erg first: Buffer = Buffer[4];
    erg early = open_and_return(backing: dat first);
    if early != 0 { return 3; }
    erg second: Buffer = Buffer[4];
    erg transferred = open_and_transfer(backing: dat second);
    if transferred != 0 { return transferred; }
    erg third: Buffer = Buffer[4];
    erg branched = open_and_branch(backing: dat third);
    if branched != 0 { return branched; }
    erg fourth: Buffer = Buffer[4];
    return open_and_fail(backing: dat fourth);
}
"#,
    )
    .expect("fixture source should be written");

    let status = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "exe",
            "-o",
            output.to_str().expect("output path should be valid UTF-8"),
        ])
        .status()
        .expect("Actus build should start");
    assert!(status.success(), "hosted Region cleanup build failed: {status}");

    let execution = Command::new(&output).output().expect("Region cleanup executable should run");
    assert_eq!(execution.status.code(), Some(0));
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_region_object_has_bounded_abi_sections_and_relocations() {
    let small_root =
        std::env::temp_dir().join(format!("actus-region-object-small-{}", unique_suffix()));
    let large_root =
        std::env::temp_dir().join(format!("actus-region-object-large-{}", unique_suffix()));
    write_region_object_fixture(&small_root, "1u64");
    write_region_object_fixture(&large_root, "4294967296u64");

    let small_bytes = build_region_object(&small_root);
    let large_bytes = build_region_object(&large_root);
    let small = object::File::parse(small_bytes.as_slice()).expect("parse small Region object");
    let large = object::File::parse(large_bytes.as_slice()).expect("parse large Region object");

    for file in [&small, &large] {
        assert!(file.sections().any(|section| section.kind() == object::SectionKind::Text));
        let symbols = file.symbols().filter_map(|symbol| symbol.name().ok()).collect::<Vec<_>>();
        assert!(symbols.iter().all(|symbol| symbol.len() <= 128));
        assert!(symbols.iter().any(|symbol| symbol.contains("actus_region_drop")));
        assert!(symbols.iter().any(|symbol| symbol.contains("region_5fopen")));
        assert!(!symbols.iter().any(|symbol| symbol.contains("4294967296")));

        let relocation_count =
            file.sections().map(|section| section.relocations().count()).sum::<usize>();
        assert!(relocation_count <= 32, "unexpected relocation growth: {relocation_count}");

        let initialized_bytes = file
            .sections()
            .filter(|section| section.kind() == object::SectionKind::Data)
            .map(|section| section.size())
            .sum::<u64>();
        assert!(
            initialized_bytes <= 4096,
            "unexpected inline initializer growth: {initialized_bytes}"
        );
    }

    assert!(large_bytes.len() <= small_bytes.len() * 2, "logical extent inflated object size");

    let inline_root = std::env::temp_dir().join(format!("actus-inline-object-{}", unique_suffix()));
    write_inline_object_fixture(&inline_root);
    let inline_bytes = build_object(&inline_root);
    let inline = object::File::parse(inline_bytes.as_slice()).expect("parse inline object");
    let inline_symbols =
        inline.symbols().filter_map(|symbol| symbol.name().ok()).collect::<Vec<_>>();
    assert!(!inline_symbols.iter().any(|symbol| symbol.contains("actus_region_open")));
    assert!(!inline_symbols.iter().any(|symbol| symbol.contains("region_5fopen")));
    assert!(
        small_bytes.len() > inline_bytes.len(),
        "runtime-backed Region must retain a distinct descriptor/bridge ABI"
    );

    let _ = fs::remove_dir_all(small_root);
    let _ = fs::remove_dir_all(large_root);
    let _ = fs::remove_dir_all(inline_root);
}

#[cfg(all(not(target_os = "macos"), feature = "cranelift", feature = "llvm"))]
#[test]
fn freestanding_region_object_imports_only_target_provider_bridges() {
    let root = std::env::temp_dir().join(format!("actus-freestanding-region-{}", unique_suffix()));
    let source_root = root.join("src");
    fs::create_dir_all(&source_root)
        .expect("freestanding fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"freestanding_region_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nsource_root = \"src\"\nentry = \"boot\"\n\n[build]\nruntime = \"std\"\ntarget = \"x86_64-unknown-uefi\"\nentry_contract = \"freestanding\"\nverify_no_float_ir = true\n",
    )
    .expect("freestanding fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        r#"import { open std::region };
"""
contract:
purpose:
    Publish a region, cancel it, then read element 0 and close the region, mapping every failure to an exit code.
inputs:
    region: exclusive ins loan of Region of u8 values; destination: exclusive ins loan of Buffer receiving the element.
outputs:
    0 on success, 3 when publishing fails, 4 when canceling fails, 5 when the read fails.
ownership:
    Both parameters are exclusive ins loans; the region is published, canceled and closed.
errors:
    Each RegionError maps to the exit code of its step.
side_effects:
    Publishes, cancels and closes the region.
"""
verb after_write(ins region: Region[u8], ins destination: Buffer) -> Int {
    erg published = region_publish(region: ins region);
    return case dat published {
        Result.Err(_) => 3,
        Result.Ok(_) => {
            erg cancelled = region_cancel(region: ins region);
            return case dat cancelled {
                Result.Err(_) => 4,
                Result.Ok(_) => {
                    erg index: u64 = 0u64;
                    erg read = region_read(region: abs region, index: erg index, destination: ins destination);
                    return case dat read {
                        Result.Err(_) => 5,
                        Result.Ok(_) => {
                            erg closed = region_close(region: ins region);
                            drop(closed);
                            return 0;
                        },
                    };
                },
            };
        },
    };
}
"""
contract:
purpose:
    Write a source into element 0 of a region and continue with after_write.
inputs:
    region: exclusive ins loan of Region of u8 values; source: borrowed Buffer written; destination: exclusive ins loan of Buffer passed on.
outputs:
    0 on success, 2 when the write fails, otherwise the status of after_write.
ownership:
    The region and destination are exclusive ins loans; the source is borrowed.
errors:
    A RegionError from region_write maps to 2.
side_effects:
    Writes into the region.
"""
verb write_and_continue(ins region: Region[u8], abs source: Buffer, ins destination: Buffer) -> Int {
    erg index: u64 = 0u64;
    erg written = region_write(region: ins region, index: erg index, source: abs source);
    return case dat written {
        Result.Err(_) => 2,
        Result.Ok(_) => {
            return after_write(region: ins region, destination: ins destination);
        },
    };
}
"""
contract:
purpose:
    Open a u8 region with a very large logical length and run write_and_continue on it.
inputs:
    backing: owned Buffer; destination: owned Buffer; source: owned Buffer.
outputs:
    0 on success, 1 when the region cannot be opened, otherwise the status of write_and_continue.
ownership:
    The backing buffer is moved into the region; the region is handed on as an exclusively borrowed view.
errors:
    A RegionError from region_open maps to 1.
side_effects:
    Allocates region storage.
"""
meta effect("allocation")
verb boot(erg backing: Buffer, erg destination: Buffer, erg source: Buffer) -> Int {
    erg logical_length: u64 = 1099511627776u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => {
            return write_and_continue(region: ins region, source: abs source, destination: ins destination);
        },
    };
}
"#,
    )
    .expect("freestanding fixture source should be written");

    let output = root.join("main.o");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args([
            "build",
            source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
            "--strict",
            "--emit",
            "obj",
            "-o",
            output.to_str().expect("object path should be valid UTF-8"),
        ])
        .output()
        .expect("freestanding Region object build should start");
    assert!(
        build.status.success(),
        "freestanding Region object build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let mut defined = Vec::new();
    let mut undefined = Vec::new();
    for entry in fs::read_dir(&root).expect("read freestanding fixture directory") {
        let path = entry.expect("read fixture entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("o") {
            continue;
        }
        let bytes = fs::read(&path).expect("read generated freestanding object");
        let file =
            object::File::parse(bytes.as_slice()).expect("parse generated freestanding object");
        for symbol in file.symbols() {
            let Some(name) = symbol.name().ok().map(str::to_owned) else {
                continue;
            };
            if symbol.is_undefined() {
                undefined.push(name);
            } else {
                defined.push(name);
            }
        }
    }
    undefined.retain(|symbol| !defined.iter().any(|defined_symbol| defined_symbol == symbol));
    undefined.sort();
    undefined.dedup();
    assert_eq!(
        undefined,
        [
            "actus_buffer_drop",
            "actus_enum_drop",
            "actus_region_cancel",
            "actus_region_close",
            "actus_region_drop",
            "actus_region_open",
            "actus_region_publish",
            "actus_region_read",
            "actus_region_write",
        ]
    );

    let _ = fs::remove_dir_all(root);
}

#[cfg(all(not(target_os = "macos"), feature = "cranelift", feature = "llvm"))]
#[test]
fn freestanding_region_object_scales_logical_capacity_with_bounded_output() {
    let logical_lengths = ["1048576u64", "4294967296u64", "1099511627776u64"];
    let mut object_sizes = Vec::new();

    for (case_index, logical_length) in logical_lengths.iter().enumerate() {
        let root = std::env::temp_dir()
            .join(format!("actus-freestanding-region-scale-{}-{case_index}", unique_suffix()));
        let source_root = root.join("src");
        fs::create_dir_all(&source_root)
            .expect("freestanding scale fixture source directory should be created");
        fs::write(
            root.join("Actus.toml"),
            "[package]\nname = \"freestanding_region_scale_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nsource_root = \"src\"\nentry = \"boot\"\n\n[build]\nruntime = \"std\"\ntarget = \"x86_64-unknown-uefi\"\nentry_contract = \"freestanding\"\nverify_no_float_ir = true\n",
        )
        .expect("freestanding scale fixture manifest should be written");
        let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
        fs::write(
            source_root.join("main.act"),
            format!(
                "import {{ open std::region }};\n\"\"\"\ncontract:\npurpose:\n    Open a u8 region over the given backing buffer with the logical length chosen by the test, then drop it.\ninputs:\n    backing: owned Buffer that becomes the region storage.\noutputs:\n    0 when the region opened, 1 when it did not.\nownership:\n    The backing buffer is moved into the region, which is dropped.\nerrors:\n    A RegionError from region_open maps to 1.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\")\nverb boot(erg backing: Buffer) -> Int {{\n    erg logical_length: u64 = {logical_length};\n    erg window_start: u64 = 0u64;\n    erg window_count: u64 = 1u64;\n    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);\n    return case dat opened {{\n        Result.Err(_) => 1,\n        Result.Ok(region) => {{ drop(region); return 0; }},\n    }};\n}}\n"
            ),
        )
        .expect("freestanding scale fixture source should be written");

        let output = root.join("main.o");
        let build = Command::new(env!("CARGO_BIN_EXE_actus"))
            .args([
                "build",
                source_root.join("main.act").to_str().expect("fixture path should be valid UTF-8"),
                "--strict",
                "--backend",
                "llvm",
                "--emit",
                "obj",
                "-o",
                output.to_str().expect("object path should be valid UTF-8"),
            ])
            .output()
            .expect("freestanding scale object build should start");
        assert!(
            build.status.success(),
            "freestanding scale object build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
        object_sizes.push(fs::metadata(&output).expect("read scale object metadata").len());

        let mut defined = Vec::new();
        let mut undefined = Vec::new();
        for entry in fs::read_dir(&root).expect("read freestanding scale fixture directory") {
            let path = entry.expect("read scale fixture entry").path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("o") {
                continue;
            }
            let bytes = fs::read(&path).expect("read generated scale object");
            let file = object::File::parse(bytes.as_slice()).expect("parse generated scale object");
            for symbol in file.symbols() {
                let Some(name) = symbol.name().ok().map(str::to_owned) else {
                    continue;
                };
                if symbol.is_undefined() {
                    undefined.push(name);
                } else {
                    defined.push(name);
                }
            }
        }
        undefined.retain(|symbol| !defined.iter().any(|defined_symbol| defined_symbol == symbol));
        undefined.sort();
        undefined.dedup();
        assert_eq!(undefined, ["actus_enum_drop", "actus_region_drop", "actus_region_open"]);
        let _ = fs::remove_dir_all(root);
    }

    let smallest = *object_sizes.iter().min().expect("scale objects should exist");
    let largest = *object_sizes.iter().max().expect("scale objects should exist");
    assert!(largest <= smallest * 2, "logical extent inflated object output: {object_sizes:?}");
}
