//! An enum element of an array is its bytes in the array, on every back end
//! (REQ-CG-0022). The Cranelift back end stored the address of the enum's
//! frame slot instead, so an element held nothing once the verb that wrote
//! it had returned, and an element that was never written was a null address.
#![cfg(unix)]

#[path = "codegen/cli_objects.rs"]
mod cli_objects;

/// REQ-CG-0022
#[test]
fn an_enum_element_written_by_another_verb_keeps_its_value() {
    let source = r#"
verb read(abs value: Option[Int]) -> Int {
    return case abs value { Option.Some(number) => number, Option.None => 100, };
}

verb fill(ins values: Array[Option[Int], 4], erg number: Int) {
    values[1] = Option[Int].None;
    values[2] = Option[Int].Some(number);
}

verb main() -> Int {
    erg first = Array[Option[Int], 4]();
    fill(values: ins first, number: 7);
    erg second = Array[Option[Int], 4]();
    fill(values: ins second, number: 9);
    return read(value: abs first[1]) + read(value: abs first[2]) + read(value: abs second[2]);
}
"#;
    cli_objects::on_every_backend(|backend| {
        let status = cli_objects::exit_status_of("enum-elements", backend, source);
        assert_eq!(status, Some(116), "{backend}");
    });
}

/// An element that no verb wrote is the first variant, zeroed.
///
/// REQ-CG-0022
#[test]
fn an_enum_element_that_was_never_written_is_its_zeroed_first_variant() {
    let source = r#"
enum Signal { Level(Int), Silent, }

verb read(abs signal: Signal) -> Int {
    return case abs signal { Signal.Level(level) => level + 1, Signal.Silent => 50, };
}

verb main() -> Int {
    erg signals = Array[Signal, 3]();
    signals[2] = Signal.Silent;
    return read(signal: abs signals[0]) + read(signal: abs signals[2]);
}
"#;
    cli_objects::on_every_backend(|backend| {
        let status = cli_objects::exit_status_of("enum-zeroed", backend, source);
        assert_eq!(status, Some(51), "{backend}");
    });
}
