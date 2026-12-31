//! Native objects of the compiler, built with `actus build` on every back end
//! that is built in: symbols, relocations, machine code and target contracts.

#[cfg(not(target_os = "macos"))]
use super::cli_objects::undefined_symbol_names;
use super::cli_objects::{
    object_of, object_of_valid, on_every_backend, project_object_of, symbol_matches, symbol_names,
    text_section,
};
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;
use actus::target::TargetSpec;
use object::{Object, ObjectSection, ObjectSymbol, RelocationTarget};

const VERIFY_NO_FLOAT_IR: &str = "verify_no_float_ir = true\n";

/// A role object called through its vtable (REQ-CG-0012).
const DYNAMIC_ROLE: &str = r#"struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return self.value + 1; } } verb send(abs writer: dynamic Writer) -> Int { return write(self: abs writer); } verb main() -> Int { erg file = File { value: 41, }; return send(writer: ref file); }"#;

/// The object of `source` built with the verification of float IR on.
fn verified_object(label: &str, backend: &str, source: &str) -> Vec<u8> {
    project_object_of(label, backend, ("main", VERIFY_NO_FLOAT_IR), source)
        .unwrap_or_else(|diagnostics| panic!("{label} on {backend}: {diagnostics}"))
}

#[cfg(all(feature = "cranelift", target_arch = "x86_64"))]
#[test]
fn x86_64_machine_code_matches_the_return_zero_golden() {
    let bytes = object_of_valid("golden", "cranelift", "verb main() -> Int { return 0; }");

    assert_eq!(
        text_section(&bytes),
        [0x55, 0x48, 0x89, 0xe5, 0x33, 0xc0, 0x48, 0x89, 0xec, 0x5d, 0xc3]
    );
}

#[test]
fn native_backend_accepts_externalized_build_settings() {
    on_every_backend(|backend| {
        let object = project_object_of(
            "settings",
            backend,
            ("main", "native_module = \"actus-test-module\"\nposition_independent = false\n"),
            "verb main() -> Int { return 42; }",
        )
        .unwrap_or_else(|diagnostics| panic!("on {backend}: {diagnostics}"));
        object::File::parse(object.as_slice()).expect("object format should parse");
    });
}

#[test]
fn test_only_metadata_does_not_change_native_artifact_emission() {
    let sources = [
        "verb main() -> Int { return 42; }",
        "meta test meta fault(\"short_write\") verb main() -> Int { return 42; }",
    ];
    on_every_backend(|backend| {
        let objects = sources.map(|source| object_of_valid("metadata", backend, source));
        assert_eq!(objects[0], objects[1], "on {backend}");
    });
}

#[test]
fn test_zero_float_verification_inspects_generated_integer_ir() {
    let source = "verb main() -> Int { erg value: u32 = 1u32; return (value + 1u32) as Int; }";
    on_every_backend(|backend| {
        verified_object("float-integer", backend, source);
    });
}

#[test]
fn generated_scalar_locals_have_no_allocation_relocations() {
    let source = r#"verb read(abs value: u32) -> Int { return value as Int; } verb main() -> Int { erg index: u32 = 41u32; return read(value: abs (index + 1u32)); }"#;
    on_every_backend(|backend| {
        let bytes = verified_object("scalar-relocations", backend, source);
        let file = object::File::parse(bytes.as_slice()).expect("object format should parse");
        let relocation_names = file
            .sections()
            .flat_map(|section| section.relocations())
            .filter_map(|(_, relocation)| match relocation.target() {
                RelocationTarget::Symbol(index) => file.symbol_by_index(index).ok(),
                _ => None,
            })
            .filter_map(|symbol| symbol.name().ok())
            .collect::<Vec<_>>();
        assert!(!relocation_names.iter().any(|name| name.contains("allocate")), "on {backend}");
    });
}

#[test]
fn lowers_constant_abs_scalar_arguments_before_native_inlining() {
    let source = r#"const VERSION: u16 = 7u16; verb append_u16(ins output: Buffer, abs value: u16) { append(ins output, value as u8); } verb main() -> Int { erg output: Buffer = Buffer[0]; append_u16(output: ins output, value: abs VERSION); return 0; }"#;
    on_every_backend(|backend| {
        verified_object("constant-abs", backend, source);
    });
}

#[test]
fn generated_and_explicit_scalar_locals_emit_identical_text() {
    let sources = [
        r#"verb read(abs value: u32) -> Int { return value as Int; } verb main() -> Int { erg index: u32 = 41u32; return read(value: abs (index + 1u32)); }"#,
        r#"verb read(abs value: u32) -> Int { return value as Int; } verb main() -> Int { erg index: u32 = 41u32; erg next: u32 = index + 1u32; return read(value: abs next); }"#,
    ];
    on_every_backend(|backend| {
        let text_sections =
            sources.map(|source| text_section(&verified_object("identical-text", backend, source)));
        assert_eq!(text_sections[0], text_sections[1], "on {backend}");
    });
}

#[test]
fn zero_float_verification_rejects_generated_float_ir() {
    let source = "verb main() -> Int { erg value: f32 = 1.0f32; return 0; }";
    on_every_backend(|backend| {
        let diagnostics =
            project_object_of("float-rejected", backend, ("main", VERIFY_NO_FLOAT_IR), source)
                .expect_err("float IR must be rejected by the zero-float contract");
        assert!(diagnostics.contains("native function `main`"), "on {backend}: {diagnostics}");
        assert!(
            diagnostics.contains("floating-point IR instructions"),
            "on {backend}: {diagnostics}"
        );
    });
}

#[test]
fn native_backend_rejects_registered_but_unlowered_collection_types() {
    let source = "verb main(erg items: Array) -> Int { return 0; }";
    on_every_backend(|backend| {
        let diagnostics = object_of("collection", backend, source)
            .expect_err("unlowered collection types must be rejected");
        assert!(diagnostics.contains("Array"), "on {backend}: {diagnostics}");
    });
}

#[test]
fn declares_external_c_functions_as_imported_symbols() {
    let source = r#"unsafe extern "C" verb rand() -> Int; verb main() -> Int { return rand(); }"#;
    on_every_backend(|backend| {
        let symbols = symbol_names(&object_of_valid("external", backend, source));
        assert!(symbols.iter().any(|symbol| symbol_matches(symbol, "rand")), "on {backend}");
    });
}

/// REQ-CG-0012
#[test]
fn emits_a_deterministic_role_vtable_data_object() {
    on_every_backend(|backend| {
        let first = object_of_valid("vtable-first", backend, DYNAMIC_ROLE);
        let second = object_of_valid("vtable-second", backend, DYNAMIC_ROLE);
        assert_eq!(first, second, "on {backend}");
        assert!(
            symbol_names(&first)
                .iter()
                .any(|symbol| symbol_matches(symbol, "actus_root__vtable_Writer__File")),
            "on {backend}"
        );
    });
}

#[test]
fn lowers_dynamic_role_call_through_fat_pointer_abi() {
    on_every_backend(|backend| {
        let object = object_of_valid("dynamic-call", backend, DYNAMIC_ROLE);
        object::File::parse(object.as_slice()).expect("native object should parse");
    });
}

#[test]
fn lowers_ins_parameters_without_a_wrapper_or_extra_allocation() {
    let source = r#"verb mutate(ins buffer: Buffer) -> Int { return 0; } verb main() -> Int { erg buffer = Buffer[1]; return mutate(buffer: ins buffer); }"#;
    on_every_backend(|backend| {
        let symbols = symbol_names(&object_of_valid("ins-parameter", backend, source));
        assert!(
            symbols.iter().any(|symbol| symbol_matches(symbol, "actus_root__verb_mutate")),
            "on {backend}"
        );
    });
}

#[test]
fn lowers_region_owner_cleanup_to_the_runtime_release_bridge() {
    let source = "verb main(erg region: Region[u32]) -> Int { return 0; }";
    on_every_backend(|backend| {
        let symbols = symbol_names(&verified_object("region-cleanup", backend, source));
        assert!(
            symbols.iter().any(|symbol| symbol_matches(symbol, "actus_region_drop")),
            "on {backend}"
        );
    });
}

#[cfg(feature = "cranelift")]
#[test]
fn lowers_fixed_aggregate_copies_through_target_aware_memory_copy() {
    let source = r#"struct Payload { bytes: Array[u8, 64], } verb main() -> Int { erg values: Array[Payload, 2] = Array[Payload, 2](); values[1] = Payload { bytes: Array[u8, 64](), }; return 0; }"#;
    let bytes = verified_object("aggregate-copy", "cranelift", source);
    let symbols = symbol_names(&bytes);
    assert!(
        symbols.iter().any(|symbol| symbol.contains("memmove") || symbol.contains("memcpy")),
        "aggregate lowering must use a target-aware memory copy primitive: {symbols:?}"
    );
}

#[test]
fn lowers_size_of_to_a_compile_time_integer_constant() {
    let source = "verb main() -> u64 { return size_of[u32](); }";
    on_every_backend(|backend| {
        let symbols = symbol_names(&verified_object("size-of", backend, source));
        assert!(!symbols.iter().any(|symbol| symbol.contains("size_of")), "on {backend}");
    });
}

#[test]
fn lowers_align_of_to_a_compile_time_integer_constant() {
    let source = "verb main() -> u64 { return align_of[u64](); }";
    on_every_backend(|backend| {
        let symbols = symbol_names(&verified_object("align-of", backend, source));
        assert!(!symbols.iter().any(|symbol| symbol.contains("align_of")), "on {backend}");
    });
}

#[test]
fn generic_external_abi_uses_the_canonical_native_symbol() {
    let source = r#"unsafe extern "C" verb bridge[N: Usize]() -> Int; verb main() -> Int { return bridge[4](); }"#;
    on_every_backend(|backend| {
        let symbols = symbol_names(&verified_object("generic-external", backend, source));
        assert!(symbols.iter().any(|symbol| symbol_matches(symbol, "bridge")), "on {backend}");
        assert!(!symbols.iter().any(|symbol| symbol.contains("bridge__u32")), "on {backend}");
    });
}

#[test]
fn keeps_region_symbols_bounded_by_logical_capacity() {
    let source = "verb inspect(abs region: Region[Array[u8, 1048576]]) -> Int { return 0; } verb main() -> Int { return 0; }";
    on_every_backend(|backend| {
        let symbols = symbol_names(&verified_object("region-capacity", backend, source));
        assert!(!symbols.iter().any(|symbol| symbol.contains("1048576")), "on {backend}");
    });
}

#[test]
fn rejects_ins_aliasing_before_native_lowering() {
    let source = r#"verb merge(ins left: Buffer, abs view: Buffer) -> Int { return 0; } verb main() -> Int { erg buffer = Buffer[1]; return merge(left: ins buffer, view: abs buffer); }"#;
    on_every_backend(|backend| {
        let diagnostics = object_of("ins-aliasing", backend, source)
            .expect_err("semantic aliasing must stop native lowering");
        assert!(diagnostics.contains("E1065"), "on {backend}: {diagnostics}");
    });
}

#[test]
fn pack_source_is_valid_for_freestanding_target_contract() {
    let source = r#"pack Register { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs _reserved: u31 at 1 = 0; } } verb main() -> Int { erg register = Register { storage: 0, }; register.enabled = 1; return register.enabled as Int; }"#;
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty());
    let program = parse(tokens).expect("pack source should parse");
    let target =
        TargetSpec::parse("x86_64-unknown-uefi").expect("freestanding target should parse");
    assert_eq!(target.entry_contract(), actus::target::EntryContract::Freestanding);
    analyze(&program).expect("pack should be semantically valid for a freestanding target");
}

#[cfg(not(target_os = "macos"))]
const FREESTANDING: &str = "target = \"x86_64-unknown-uefi\"\nverify_no_float_ir = true\n";

#[cfg(not(target_os = "macos"))]
#[test]
fn arena_lowering_is_freestanding_and_has_no_host_runtime_imports() {
    let source = r#"struct Node { value: Int, } verb main() -> Int { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 7, }); return node.value; }"#;
    on_every_backend(|backend| {
        let bytes =
            project_object_of("arena-freestanding", backend, ("main", FREESTANDING), source)
                .unwrap_or_else(|diagnostics| panic!("on {backend}: {diagnostics}"));
        let undefined = undefined_symbol_names(&bytes);
        assert!(
            undefined.is_empty(),
            "freestanding arena object imports host symbols on {backend}: {undefined:?}"
        );
    });
}

#[cfg(not(target_os = "macos"))]
#[test]
fn array_and_pack_lowering_is_freestanding_and_has_no_host_runtime_imports() {
    let source = r#"pack Register { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs _reserved: u31 at 1 = 0; } } verb main() -> Int { erg registers: Array[Register, 2] = Array[Register, 2](); registers[1] = Register { storage: 0, }; registers[1].enabled = 1; return registers[1].enabled as Int; }"#;
    on_every_backend(|backend| {
        let bytes =
            project_object_of("array-freestanding", backend, ("main", FREESTANDING), source)
                .unwrap_or_else(|diagnostics| panic!("on {backend}: {diagnostics}"));
        let undefined = undefined_symbol_names(&bytes);
        assert!(
            undefined.is_empty(),
            "freestanding array object imports host symbols on {backend}: {undefined:?}"
        );
    });
}

#[cfg(target_os = "macos")]
#[test]
fn arena_freestanding_contract_is_valid_on_macos() {
    let source = r#"struct Node { value: Int, } verb main() -> Int { erg arena: Arena[128] = Arena[128](); erg node = place(arena: ins arena, value: Node { value: 7, }); return node.value; }"#;
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty());
    let program = parse(tokens).expect("arena source should parse");
    let target =
        TargetSpec::parse("x86_64-unknown-uefi").expect("freestanding target should parse");
    assert_eq!(target.entry_contract(), actus::target::EntryContract::Freestanding);
    analyze(&program).expect("arena should be semantically valid for a freestanding target");
}

/// REQ-CG-0002
#[test]
fn no_back_end_builds_a_program_whose_view_escapes() {
    let held = "struct Hv { abs b: Buffer, } ";
    for (label, program) in [
        (
            "returned in a struct",
            "verb f() -> Hv { erg buf: Buffer = Buffer[4]; return Hv { b: buf, }; } \
             verb main() -> Int { erg h = f(); return buffer_length(buffer: abs h.b); }",
        ),
        (
            "stored in an outer binding",
            "verb main() -> Int { erg keep: Buffer = Buffer[1]; erg h = Hv { b: keep, }; \
             { erg local: Buffer = Buffer[4]; h = Hv { b: local, }; } \
             return buffer_length(buffer: abs h.b); }",
        ),
    ] {
        let source = format!("{held}{program}");
        on_every_backend(|backend| {
            let diagnostics = object_of(label, backend, &source)
                .expect_err("a program whose view escapes must not reach the back end");
            assert!(diagnostics.contains("E1018"), "{label} on {backend}: {diagnostics}");
        });
    }
}

/// REQ-VIEW-0097, BUG-0210
#[test]
fn no_back_end_builds_a_call_that_observes_and_hands_over_one_participant() {
    // Built before the fix, this program read freed memory under valgrind.
    let source = "verb f(abs a: Buffer, dat b: Buffer) -> Int { drop(b); return a[0] as Int; } \
                  verb main() -> Int { erg x: Buffer = Buffer[2]; x[0] = 5; \
                  println(int: f(a: abs x, b: dat x)); return 0; }";
    on_every_backend(|backend| {
        let diagnostics = object_of("observed-handed-over", backend, source)
            .expect_err("the call must be rejected before the back end");
        assert!(diagnostics.contains("E1065"), "on {backend}: {diagnostics}");
        assert!(
            diagnostics.contains("observed with `abs` and handed over with `dat`"),
            "{diagnostics}"
        );
    });
}
