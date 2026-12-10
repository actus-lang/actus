use super::*;

/// The LLVM IR of `source`, lowered with `main` as its entry.
fn llvm_ir_of(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "result slot fixture should lex: {errors:?}");
    let program = parse(tokens).expect("result slot fixture should parse");
    let module = lower_scalar_program("actus_root", &program, Some("main"))
        .expect("result slot fixture should lower through the shared contract");
    emit_module(&module).expect("LLVM should emit the result slot fixture")
}

const FOREIGN_RESULTS: &str = r#"
enum Fault { Odd, Negative, }
unsafe extern "C" verb probe_result(erg value: Int) -> Result[u64, Fault];
unsafe extern "C" verb probe_bytes(erg first: u8) -> Array[u8, 4];
verb main() -> Int {
    erg result = probe_result(value: 1);
    erg first: u8 = 2u8;
    erg bytes = probe_bytes(first: first);
    return case dat result { Result.Ok(_) => 0, Result.Err(_) => 1, };
}
"#;

/// A C function that returns a `Result` or an array takes the
/// caller's slot as its first parameter and returns `void`; the caller passes a
/// slot of its own frame and calls no allocator and no release.
///
/// REQ-FFI-0001
#[test]
fn a_foreign_aggregate_result_is_declared_with_a_leading_slot_and_void() {
    let ir = llvm_ir_of(FOREIGN_RESULTS);
    assert!(ir.contains("declare void @probe_result(ptr align 8, i32)"), "{ir}");
    assert!(ir.contains("declare void @probe_bytes(ptr align 1, i8)"), "{ir}");
    assert!(ir.contains("call void @probe_result(ptr %slot"), "{ir}");
    assert!(ir.contains("call void @probe_bytes(ptr %slot"), "{ir}");
}

/// No enum value is held in a block that no owner names, so the
/// module declares no enum allocation or release bridge.
///
/// REQ-CG-0032
#[test]
fn a_foreign_enum_result_uses_no_enum_heap_bridge() {
    let ir = llvm_ir_of(FOREIGN_RESULTS);
    assert!(!ir.contains("actus_enum_"), "{ir}");
    assert!(!ir.contains("malloc"), "{ir}");
}
