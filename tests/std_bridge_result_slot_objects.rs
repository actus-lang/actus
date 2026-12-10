//! The region and volatile bridges of the standard library write their
//! `Result` into a slot of the caller's frame (ADR-0147), so an object that
//! reads a region or a volatile register imports the bridges and no enum
//! allocation or release symbol, hosted and on a freestanding target.

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// A program that opens a region, reads one element and a range, and reads a
/// volatile register.
const SOURCE: &str = r#"
import { open std::region };
import { open std::volatile };

meta repr(C)
meta volatile
struct Registers {
    status: u32,
    data: u32,
}

unsafe extern "C" verb provider() -> VolatileAddress[Registers];

meta effect("volatile")
verb read_status() -> Int {
    erg address = provider();
    erg status = volatile_read_u32[Registers, 4](address: abs address);
    return case dat status { Result.Ok(_) => 0, Result.Err(_) => 1, };
}

meta effect("allocation")
meta effect("volatile")
verb boot() -> Int {
    erg backing: Buffer = Buffer[1024];
    erg logical_length: u64 = 1024u64;
    erg window_start: u64 = 0u64;
    erg window_count: u64 = 1024u64;
    erg opened = region_open[u8](backing: dat backing, logical_length: erg logical_length, window_start: erg window_start, window_count: erg window_count);
    return case dat opened {
        Result.Err(_) => 1,
        Result.Ok(region) => {
            erg destination: Buffer = Buffer[1];
            erg index: u64 = 0u64;
            erg read = region_read(region: abs region, index: erg index, destination: ins destination);
            erg count: u64 = 1u64;
            erg ranged = region_read_range(region: abs region, start_index: erg index, element_count: erg count, destination: ins destination);
            drop(ranged);
            erg status = read_status();
            return case dat read { Result.Err(_) => 2, Result.Ok(_) => status, };
        },
    };
}
"#;

/// The bridges the program calls; each must be imported, so the check below
/// looks at an object that does read through them.
const BRIDGES: [&str; 4] = [
    "actus_region_open",
    "actus_region_read",
    "actus_region_read_range",
    "actus_volatile_read_u32",
];

fn assert_bridges_without_enum_storage(label: &str, object: &[u8]) {
    let undefined = cli_objects::undefined_symbol_names(object);
    for bridge in BRIDGES {
        assert!(
            undefined.iter().any(|symbol| cli_objects::symbol_matches(symbol, bridge)),
            "{label}: {bridge} is not imported: {undefined:?}"
        );
    }
    assert!(
        undefined.iter().all(|symbol| !symbol.trim_start_matches('_').starts_with("actus_enum_")),
        "{label}: an enum allocation or release symbol is imported: {undefined:?}"
    );
}

/// REQ-CG-0032, REQ-FFI-0001
#[test]
fn hosted_region_and_volatile_reads_import_no_enum_storage() {
    cli_objects::on_every_backend(|backend| {
        let object = cli_objects::project_object_of("slot-hosted", backend, ("boot", ""), SOURCE)
            .unwrap_or_else(|diagnostics| panic!("hosted build on {backend}: {diagnostics}"));
        assert_bridges_without_enum_storage(&format!("hosted on {backend}"), &object);
    });
}

/// The freestanding target needs no result slab.
/// LLVM is the back end that builds `thumbv7em-none-eabihf`.
///
/// REQ-CG-0032, REQ-FFI-0001
#[cfg(feature = "llvm")]
#[test]
fn freestanding_region_and_volatile_reads_import_no_enum_storage() {
    let settings = ("boot", "target = \"thumbv7em-none-eabihf\"");
    let object = cli_objects::project_object_of("slot-thumb", "llvm", settings, SOURCE)
        .unwrap_or_else(|diagnostics| panic!("thumbv7em build: {diagnostics}"));
    assert_bridges_without_enum_storage("thumbv7em-none-eabihf on llvm", &object);
}
