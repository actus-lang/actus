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
fn executes_pack_field_reads_and_erg_mutation_natively() {
    run_pack_fixture("actus-pack", pack_field_source(), 32);
}

#[cfg(unix)]
fn pack_field_source() -> &'static str {
    r#"
pack Control {
    erg storage: u32;
    layout little;
    fields {
        erg enabled: u1 at 0;
        abs mode: u3 at 1;
        erg channel: u5 at 4;
        abs _reserved: u23 at 9;
    }
}

pack BigControl {
    erg storage: u8;
    layout big;
    fields {
        erg high: u4 at 0;
        abs low: u4 at 4;
    }
}

verb main() -> Int {
    erg control = Control { storage: 0, };
    control.enabled = 1;
    control.channel = 21;
    erg big = BigControl { storage: 0, };
    big.high = 10;
    return (control.enabled as Int) + (control.channel as Int) + (control.mode as Int) + (big.high as Int);
}
"#
}

#[cfg(unix)]
#[test]
fn executes_big_endian_network_frame_layout_natively() {
    run_pack_fixture("actus-network-frame", network_frame_source(), 154);
}

#[cfg(unix)]
#[test]
fn sign_extends_signed_pack_fields_after_native_extraction() {
    run_pack_fixture("actus-signed-pack", signed_pack_source(), 1);
}

#[cfg(unix)]
fn network_frame_source() -> &'static str {
    r#"
pack NetworkHeader {
    erg storage: u32;
    layout big;
    fields {
        erg version: u4 at 0;
        abs header_length: u4 at 4;
        erg total_length: u8 at 8;
        abs _reserved: u16 at 16 = 0;
    }
}

verb main() -> Int {
    erg header = NetworkHeader { storage: 0, };
    header.version = 4;
    header.total_length = 150;
    return (header.version as Int) + (header.total_length as Int);
}
"#
}

#[cfg(unix)]
fn signed_pack_source() -> &'static str {
    r#"
pack SignedControl {
    erg storage: u8;
    layout little;
    fields {
        erg negative: i4 at 0;
        erg positive: i4 at 4;
    }
}

verb main() -> Int {
    erg control = SignedControl { storage: 0, };
    control.negative = -1;
    control.positive = 2;
    return (control.negative + control.positive) as Int;
}
"#
}

#[cfg(unix)]
fn run_pack_fixture(name: &str, source: &str, expected: i32) {
    #[cfg(feature = "cranelift")]
    run_pack_fixture_with_backend(name, source, expected, "cranelift");
    #[cfg(feature = "llvm")]
    run_pack_fixture_with_backend(name, source, expected, "llvm");
}

#[cfg(unix)]
fn run_pack_fixture_with_backend(name: &str, source: &str, expected: i32, backend: &str) {
    let root = std::env::temp_dir().join(format!("{name}-{}", unique_suffix()));
    let input = root.with_extension(format!("{backend}.act"));
    let output = root.with_extension(format!("{backend}.bin"));
    fs::write(&input, source).expect("write network frame fixture");
    let result = run_with_args(
        vec![
            "build".to_owned(),
            input.display().to_string(),
            "--backend".to_owned(),
            backend.to_owned(),
            "--emit".to_owned(),
            "exe".to_owned(),
            "-o".to_owned(),
            output.display().to_string(),
        ]
        .into_iter(),
    );
    assert_eq!(result, 0);
    let status = std::process::Command::new(&output).status().expect("run network frame fixture");
    assert_eq!(status.code(), Some(expected), "packed fixture failed on {backend}");
    let _ = fs::remove_file(input);
    if status.code().is_none() {
        eprintln!("preserving failed packed fixture executable: {}", output.display());
    } else {
        let _ = fs::remove_file(output);
    }
}
