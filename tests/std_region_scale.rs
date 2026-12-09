use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const CASES: &[(u64, &str)] =
    &[(1_048_576u64, "1MiB"), (1_073_741_824u64, "1GiB"), (1_099_511_627_776u64, "1TiB")];

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn run_case(
    logical_length: u64,
    label: &str,
    element_type: &str,
    resident_bytes: u64,
    declaration: &str,
) {
    let root = std::env::temp_dir()
        .join(format!("actus-region-scale-{element_type}-{label}-{}", unique_suffix()));
    let source_root = root.join("src");
    let output = root.join("region-scale-example");
    fs::create_dir_all(&source_root).expect("scale fixture source directory should be created");
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"std_region_scale_fixture\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nverify_no_float_ir = true\n",
    )
    .expect("scale fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(
        source_root.join("main.act"),
        format!(
            "{declaration}import {{ open std::region }};\n\"\"\"\ncontract:\npurpose:\n    Open a region of the element type chosen by the test and read element 0 into a destination of the resident size.\noutputs:\n    0 on success, 1 when the region cannot be opened, 2 when the read fails.\nownership:\n    The backing buffer is moved into the region; the destination is borrowed by the read.\nerrors:\n    region_open and region_read errors map to the exit codes 1 and 2.\nside_effects:\n    Allocates region storage.\n\"\"\"\nmeta effect(\"allocation\") verb main() -> Int {{ erg backing: Buffer = Buffer[{resident_bytes}]; erg logical_length: u64 = {logical_length}u64; erg window_start: u64 = 0u64; erg window_count: u64 = 1u64; erg opened = region_open[{element_type}](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count); return case dat opened {{ Result.Err(_) => 1, Result.Ok(region) => {{ erg destination: Buffer = Buffer[{resident_bytes}]; erg index: u64 = 0u64; erg read = region_read(region: abs region, index: erg index, destination: ins destination); return case dat read {{ Result.Err(_) => 2, Result.Ok(_) => 0, }}; }}, }}; }}\n"
        ),
    )
    .expect("scale fixture source should be written");

    let started = Instant::now();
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
        .expect("Actus scale build should start");
    let build_ms = started.elapsed().as_millis();
    assert!(
        build.status.success(),
        "scale build failed for {label}: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let executable_bytes = fs::metadata(&output).expect("read scale executable metadata").len();
    let started = Instant::now();
    let execution = Command::new(&output).output().expect("scale executable should run");
    let run_us = started.elapsed().as_micros();
    assert_eq!(execution.status.code(), Some(0), "scale execution failed for {label}");
    assert!(execution.stdout.is_empty());
    assert!(execution.stderr.is_empty());
    println!(
        "REGION_SCALE element={element_type} logical_label={label} logical_bytes={logical_length} resident_bytes={resident_bytes} build_ms={build_ms} executable_bytes={executable_bytes} run_us={run_us} status=0"
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn hosted_region_scales_logical_capacity_with_one_resident_byte() {
    for &(logical_length, label) in CASES {
        run_case(logical_length, label, "u8", 1, "");
    }
}

#[test]
fn hosted_packed_region_scales_logical_capacity_with_one_resident_element() {
    const DECLARATION: &str = "pack CacheRecord { erg storage: Array[u8, 64]; layout little; fields { erg marker: u8 at 0; abs _reserved_0: u128 at 8 = 0; abs _reserved_1: u128 at 136 = 0; abs _reserved_2: u128 at 264 = 0; abs _reserved_3: u120 at 392 = 0; } } ";
    for &(logical_length, label) in CASES {
        run_case(logical_length, label, "CacheRecord", 64, DECLARATION);
    }
}
