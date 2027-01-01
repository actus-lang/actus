//! The address of a volatile register has one owner (ADR-0101, ADR-0124): read from a field or an
//! element it moves as from a binding, and a view or a loan never gives it away.
use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "meta repr(C) meta volatile struct Registers { status: u32, } \
struct Port { erg address: ADDRESS, } \
verb take(dat address: ADDRESS) {} verb look(abs address: ADDRESS) {} ";

const ADDRESSES: [&str; 2] = ["VolatileAddress[Registers]", "VolatileWriteAddress[Registers]"];

/// The code that the analyzer rejects `verb` with, with each type of address in place of `ADDRESS`.
fn judged(verb: &str) -> [Option<String>; 2] {
    ADDRESSES.map(|address| {
        let source = format!("{PRELUDE}{verb} verb main() -> Int {{ return 0; }}")
            .replace("ADDRESS", address);
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let program = parse(tokens).expect("source should parse");
        analyze(&program).err().map(|error| semantic_diagnostic(&error).code().to_string())
    })
}

/// REQ-OWN-0141
#[test]
fn an_address_leaves_its_owner_once() {
    for verb in [
        "verb open_twice(erg port: Port) { erg first = port.address; erg second = port.address; }",
        "verb give_twice(erg port: Port) { take(address: dat port.address); take(address: dat port.address); }",
        "verb look_after(erg port: Port) { take(address: dat port.address); look(address: abs port.address); }",
    ] {
        for verdict in judged(verb) {
            assert_eq!(verdict.as_deref(), Some("E1005"), "{verb}");
        }
    }
}

/// REQ-OWN-0141, REQ-VIEW-0037, REQ-OWN-0031
#[test]
fn no_view_loan_or_array_gives_an_address_away() {
    for (verb, code) in [
        ("verb keep(abs port: Port) { erg address = port.address; }", "E1010"),
        ("verb hand(abs port: Port) -> ADDRESS { return port.address; }", "E1010"),
        ("verb keep(ins port: Port) { erg address = port.address; }", "E1082"),
        ("verb keep(abs ports: Array[ADDRESS, 2]) { erg address = ports[1]; }", "E1010"),
        ("verb keep(dat ports: Array[ADDRESS, 2]) { erg address = ports[1]; }", "E1010"),
    ] {
        for verdict in judged(verb) {
            assert_eq!(verdict.as_deref(), Some(code), "{verb}");
        }
    }
}

/// REQ-OWN-0141
#[test]
fn an_address_is_handed_over_once_and_observed_freely() {
    for verb in [
        "verb open_once(erg port: Port) { erg address = port.address; look(address: abs address); }",
        "verb give_once(erg port: Port) { look(address: abs port.address); take(address: dat port.address); }",
        "verb observe(abs port: Port) { look(address: abs port.address); look(address: abs port.address); }",
    ] {
        for verdict in judged(verb) {
            assert_eq!(verdict, None, "{verb}");
        }
    }
}
