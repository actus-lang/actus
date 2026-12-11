//! The hosted runtime writes the result of a standard-library bridge into the
//! caller's slot (ADR-0147). These tests check that every layout the runtime
//! writes is the layout the compiler gives the bridge's return type, and that
//! the runtime knows a layout for every return type a bridge declares.

use std::fs;

use actus::codegen::{BackendReturnMode, BackendValueType, lower_scalar_program};
use actus::lexer::scan;
use actus::parser::parse;
use actus::runtime::{RUNTIME_RESULT_LAYOUTS, RuntimeResultLayout};

/// The standard-library files that declare the error enums of the bridges.
const ERROR_SOURCES: [&str; 3] = [
    "library/std/src/region/error.act",
    "library/std/src/volatile/error.act",
    "library/std/src/boxed/error.act",
];

/// The standard-library files that declare runtime bridges returning `Result`.
const BRIDGE_SOURCES: [&str; 2] =
    ["library/std/src/region/api.act", "library/std/src/volatile/api.act"];

/// The return type of every `unsafe extern "C"` declaration in `source`, as
/// it is spelled after its `->`.
fn bridge_return_types(source: &str) -> Vec<String> {
    source
        .split("unsafe extern \"C\" verb ")
        .skip(1)
        .map(|declaration| {
            let signature = &declaration[..declaration.find(';').expect("declaration ends")];
            let arrow = signature.rfind("->").expect("bridge declares a return type");
            signature[arrow + 2..].trim().to_owned()
        })
        .collect()
}

/// The compiler's slot layout of `return_type`, lowered as the return type of
/// a foreign verb next to the standard error enums: the slot size and the
/// payload offset.
fn compiler_result_layout(return_type: &str) -> RuntimeResultLayout {
    let errors = ERROR_SOURCES
        .iter()
        .map(|path| fs::read_to_string(path).expect("std error source should be readable"))
        .collect::<String>();
    let concrete = return_type.replace("Region[T]", "Region[u8]").replace("Boxed[T]", "Boxed[u8]");
    let source = format!(
        "{errors}\nunsafe extern \"C\" verb probe() -> {concrete};\nverb main() -> Int {{ return 0; }}\n"
    );
    let (tokens, scan_errors) = scan(&source);
    assert!(scan_errors.is_empty(), "{return_type}: {scan_errors:?}");
    let program = parse(tokens).expect("probe program should parse");
    let module = lower_scalar_program("actus_root", &program, Some("main"))
        .expect("probe program should lower");
    let probe = module
        .externals
        .iter()
        .find(|external| external.symbol.as_str() == "probe")
        .expect("probe extern should be lowered");
    let BackendReturnMode::ReturnSlot { layout } = probe.return_value.passing else {
        panic!("{return_type} is not returned through a slot: {:?}", probe.return_value);
    };
    let BackendValueType::Enum { layout: enum_layout } = probe.return_value.ty else {
        panic!("{return_type} is not an enum: {:?}", probe.return_value);
    };
    RuntimeResultLayout {
        size: layout.size as usize,
        payload_offset: enum_layout.payload_offset as usize,
    }
}

/// The runtime writes the tag and the payload at exactly the
/// offsets the caller reads, and no byte past the caller's slot.
///
/// REQ-FFI-0001
#[test]
fn every_runtime_result_layout_is_the_compiler_layout_of_its_type() {
    for (return_type, runtime) in RUNTIME_RESULT_LAYOUTS {
        assert_eq!(compiler_result_layout(return_type), runtime, "{return_type}");
    }
}

/// Every `Result` a region or volatile bridge declares has a
/// runtime layout, so no bridge writes a type the agreement above misses.
///
/// REQ-FFI-0001
#[test]
fn every_std_bridge_return_type_has_a_runtime_layout() {
    for path in BRIDGE_SOURCES {
        let source = fs::read_to_string(path).expect("std bridge source should be readable");
        let return_types = bridge_return_types(&source);
        assert!(!return_types.is_empty(), "{path} declares no bridge");
        for return_type in return_types {
            assert!(
                RUNTIME_RESULT_LAYOUTS.iter().any(|(known, _)| *known == return_type),
                "{path}: no runtime layout for {return_type}"
            );
        }
    }
}
