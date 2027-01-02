use super::*;
use actus::ast::Program;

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
    assert!(ir.contains("call void @probe_result(ptr %aggregate.construct"), "{ir}");
    assert!(ir.contains("call void @probe_bytes(ptr %aggregate.construct"), "{ir}");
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

/// The LLVM IR of `program` for `target`, with the verb `entry` as its entry.
pub(super) fn llvm_ir_for(target: &str, program: &Program, entry: &str) -> String {
    let target = actus::target::TargetSpec::parse(target).expect("target");
    let module = lower_scalar_program_for_target("actus_root", program, Some(entry), &target)
        .expect("target fixture should lower through the shared contract");
    emit_module_for_target(&module, &target).expect("LLVM should emit the target fixture")
}

const POINTER_RESULT: &str = r#"
struct Held { tag: u8, erg bytes: Buffer, last: u8, }
unsafe extern "C" verb probe_bytes(erg value: Int) -> Result[Buffer, Int];
unsafe extern "C" verb probe_held(erg value: Int) -> Held;
verb boot() -> Int {
    erg held = probe_held(value: 1);
    erg result = probe_bytes(value: 1);
    return case dat result { Result.Ok(bytes) => bytes[0] as Int, Result.Err(error) => error, };
}
"#;

/// A pointer in a result has the size and the alignment of a pointer of the
/// target, so the slot and the offset of the payload are the ones that a C
/// function of the target uses, whatever machine the compiler runs on.
///
/// REQ-CG-0022, REQ-FFI-0001
#[test]
fn a_result_is_read_where_the_target_writes_it() {
    let expected = [
        (
            "thumbv7em-none-eabihf",
            ["%aggregate.construct = alloca [3 x i32], align 4", "i64 4", "align 4"],
        ),
        (
            "x86_64-unknown-linux-gnu",
            ["%aggregate.construct = alloca [3 x i64], align 8", "i64 8", "align 8"],
        ),
    ];
    let (tokens, errors) = scan(POINTER_RESULT);
    assert!(errors.is_empty(), "target fixture should lex: {errors:?}");
    let program = parse(tokens).expect("target fixture should parse");
    for (target, [held, offset, alignment]) in expected {
        let ir = llvm_ir_for(target, &program, "boot");
        for line in [
            format!("declare void @probe_bytes(ptr {alignment}, i32)"),
            "%aggregate.construct1 = alloca [2 x i".to_owned(),
            held.to_owned(),
            format!("%aggregate.field2 = getelementptr i8, ptr %aggregate.construct1, {offset}"),
            format!("load ptr, ptr %aggregate.field2, {alignment}"),
        ] {
            assert!(ir.contains(&line), "{target}: no `{line}`: {ir}");
        }
    }
}
