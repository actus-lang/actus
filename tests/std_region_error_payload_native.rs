//! The hosted region runtime writes the `Err` payload of a
//! `Result[u64, RegionError]` at the payload offset the compiler reads
//! (ADR-0147). Before, it wrote the error code at offset 4 of a zeroed block
//! while the payload of that layout sits at offset 8, so every such error read
//! back as `RegionError.InvalidDescriptor`.
#![cfg(unix)]

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// A range read past the resident window; 0 only when the error read back is
/// `OutOfWindow`, 3 when it is the `InvalidDescriptor` of a misplaced payload.
const SOURCE: &str = r#"
import { open std::region };

meta effect("allocation")
verb main() -> Int {
    erg backing: Buffer = Buffer[4];
    erg logical_length: u64 = 4u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 4u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => {
            erg destination: Buffer = Buffer[8];
            erg start: u64 = 2u64;
            erg count: u64 = 8u64;
            erg read = region_read_range(region: abs region, start_index: erg start, element_count: erg count, destination: ins destination);
            return case dat read {
                Result.Ok(_) => 2,
                Result.Err(error) => case dat error {
                    RegionError.OutOfWindow => 0,
                    RegionError.InvalidDescriptor => 3,
                    _ => 4,
                },
            };
        },
    };
}
"#;

/// REQ-FFI-0001
#[test]
fn a_u64_region_result_reports_the_error_it_failed_with() {
    cli_objects::on_every_backend(|backend| {
        assert_eq!(run(backend), Some(0), "region error payload on {backend}");
    });
}

fn run(backend: &str) -> Option<i32> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-region-error-payload-{backend}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(root.join("src")).expect("fixture directory should be created");
    fs::write(
        root.join("Actus.toml"),
        format!(
            "[package]\nname = \"region_error_payload\"\nversion = \"0.1.0\"\nsource_root = \"src\"\nentry = \"main\"\n\n[build]\nruntime = \"std\"\nbackend = \"{backend}\"\n"
        ),
    )
    .expect("fixture manifest should be written");
    let _ = actus::configuration::ActusLock::sync(&root.join("Actus.toml"));
    fs::write(root.join("src/main.act"), SOURCE).expect("fixture source should be written");
    let executable = root.join("main");
    let build = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", "src/main.act", "--emit", "exe", "-o"])
        .arg(&executable)
        .current_dir(&root)
        .output()
        .expect("actus build should start");
    assert!(
        build.status.success(),
        "region error fixture should build on {backend}: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let status = Command::new(&executable).status().expect("fixture should run");
    fs::remove_dir_all(&root).expect("fixture directory should be removed");
    status.code()
}
