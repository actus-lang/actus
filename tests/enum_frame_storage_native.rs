//! A declared enum and a `Result` returned by an Actus verb live in the
//! caller's return slot and then in the frame of their owner (ADR-0147): a
//! loop that receives one per iteration runs correctly and its object imports
//! no allocation or release symbol.

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

const SOURCE: &str = r#"
struct Large { erg first: u64, erg second: u64, erg third: u64, }

enum Reading { Missing, Sample(Large), }

verb sample(erg index: Int) -> Reading {
    if index == 3 { return Reading.Missing; }
    return Reading.Sample(Large { first: 1u64, second: 2u64, third: 3u64, });
}

verb checked(erg index: Int) -> Result[u64, Int] {
    if index == 2 { return Result[u64, Int].Err(index); }
    return Result[u64, Int].Ok(4u64);
}

verb main() -> Int {
    erg total: u64 = 0u64;
    for erg index in 0..5 {
        erg reading = sample(index: index);
        total = total + case dat reading { Reading.Sample(large) => large.third, Reading.Missing => 0u64, };
        erg result = checked(index: index);
        total = total + case dat result { Result.Ok(value) => value, Result.Err(_) => 0u64, };
    }
    if total != 28u64 { return 1; }
    return 0;
}
"#;

/// REQ-CG-0032
#[test]
fn enums_returned_in_a_loop_live_in_frames_and_import_no_allocator() {
    cli_objects::on_every_backend(|backend| {
        assert_eq!(cli_objects::exit_status_of("enum-frames", backend, SOURCE), Some(0));
        let object = cli_objects::object_of_valid("enum-frames", backend, SOURCE);
        let undefined = cli_objects::undefined_symbol_names(&object);
        assert!(
            undefined.iter().all(|symbol| !symbol.trim_start_matches('_').starts_with("actus_")),
            "{backend}: the enum results import a runtime symbol: {undefined:?}"
        );
    });
}
