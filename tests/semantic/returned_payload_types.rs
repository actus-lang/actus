//! The payload that `return f()?;` hands to the caller has the type that the signature declares
//! for it (ADR-0152). Two types that are no builtin types were taken for one, so the bytes of a
//! struct were read as another struct.
use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

use crate::explicit_receiver_parity::assert_outcome;

const TYPES: &str = "enum Fault { Failed, } enum Mode { Idle, Busy, } \
     struct Point { x: i64, y: i64, z: i64, } struct Store { erg bytes: Buffer, } \
     struct Cell[T] { item: T, } ";

fn hand_on(held: &str, declared: &str) -> String {
    format!(
        "{TYPES} verb hand[T, U](dat given: Result[{held}, Fault]) -> Result[{declared}, Fault] {{ \
         return given?; }} verb main() -> Int {{ return 0; }}"
    )
}

const PAYLOADS: [&str; 14] = [
    "Point",
    "Store",
    "Mode",
    "Cell[u8]",
    "Cell[u16]",
    "String",
    "Buffer",
    "Bool",
    "u8",
    "T",
    "U",
    "Option[Int]",
    "Array[u8, 2]",
    "Array[u8, 4]",
];

/// REQ-OWN-0121
#[test]
fn a_returned_try_hands_over_a_payload_of_the_declared_type_alone() {
    for held in PAYLOADS {
        for declared in PAYLOADS {
            let source = hand_on(held, declared);
            let expected = if held == declared { "accepted" } else { "E1026" };
            assert_outcome(&source, &source, expected);
        }
        for (held, declared) in [
            (held, "Void"),
            (held, &*format!("Result[{held}, Fault]")),
            (&*format!("Option[{held}]"), held),
        ] {
            let source = hand_on(held, declared);
            assert_outcome(&source, &source, "E1026");
        }
    }
}

/// The struct of three numbers was handed over as a struct that owns a `Buffer`, and the cleanup
/// of the caller released the number 4660 as the address of a heap block.
/// REQ-OWN-0121
#[test]
fn a_struct_of_numbers_is_not_handed_over_as_the_owner_of_a_buffer() {
    let source = format!(
        "{TYPES} verb read(erg c: Int) -> Result[Point, Fault] {{ if c > 90 {{ return \
         Err(Fault.Failed); }} return Ok(Point {{ x: 4660i64, y: 7i64, z: 9i64, }}); }} \
         verb open_store(erg c: Int) -> Result[Store, Fault] {{ return read(c: c)?; }} \
         verb main() -> Int {{ erg store = open_store(c: 1); return case dat store {{ \
         Result.Ok(_) => 1, Result.Err(_) => 50, }}; }}"
    );
    let (tokens, _) = scan(&source);
    let program = parse(tokens).expect("the source parses");
    let error = analyze(&program).expect_err("a `Point` is no `Store`");
    let diagnostic = semantic_diagnostic(&error);
    assert_eq!(diagnostic.code(), "E1026");
    assert_eq!(diagnostic.message(), "return type mismatch: expected `Store`, found `Point`");
    assert_eq!(&source[error.span.start..error.span.end], "read(c: c)?");
}
