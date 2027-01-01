use actus::ast::{
    BuiltinType, IntrinsicKind, PrimitiveType, RegistryStatus, Role, lookup_builtin_type,
    lookup_call_intrinsic, lookup_intrinsic, primitive_type,
};
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    ConstantError, ReturnFault, SemanticErrorKind, SemanticType, TypeRegistry, analyze,
};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

/// Every parameter of the intrinsic table has a role entry, the role that a
/// call writes for it or none for a scalar value.
///
/// BUG-0259
#[test]
fn intrinsic_registry_gives_every_parameter_its_role() {
    let names = [
        "append",
        "buffer_length",
        "crc32",
        "crc32_matches",
        "validate_fixed_frame",
        "copy",
        "print",
        "eprint",
        "println",
        "eprintln",
        "flush",
        "drop",
        "size_of",
        "align_of",
    ];
    for name in names {
        let spec = lookup_intrinsic(name).expect("intrinsic").spec();
        assert_eq!(spec.roles.len(), spec.parameters.len(), "{name}");
    }
    assert_eq!(IntrinsicKind::Append.spec().roles, &[Some(Role::Ins), None]);
    assert_eq!(IntrinsicKind::Copy.spec().roles, &[Some(Role::Abs)]);
}

#[test]
fn intrinsic_registry_defines_source_contracts() {
    assert!(lookup_intrinsic("allocate").is_none());
    assert_eq!(IntrinsicKind::Append.spec().parameters, &["handle", "byte"]);
    assert_eq!(IntrinsicKind::Crc32.spec().parameters, &["buffer", "start", "end"]);
    assert_eq!(
        IntrinsicKind::Crc32Matches.spec().parameters,
        &["buffer", "start", "end", "expected"]
    );
    assert_eq!(
        IntrinsicKind::ValidateFixedFrame.spec().parameters,
        &[
            "buffer",
            "little",
            "version_offset",
            "expected_version",
            "payload_offset",
            "payload_length",
            "checksum_start",
            "checksum_end",
            "checksum_offset"
        ]
    );
    assert_eq!(IntrinsicKind::Copy.spec().parameters, &["value"]);
    assert_eq!(IntrinsicKind::Print.spec().parameters, &["value"]);
    assert_eq!(IntrinsicKind::Drop.spec().status, RegistryStatus::Active);
    assert_eq!(lookup_intrinsic("drop"), Some(IntrinsicKind::Drop));
    assert!(lookup_call_intrinsic("drop").is_none());
    assert_eq!(lookup_call_intrinsic("print"), Some(IntrinsicKind::Print));
    assert_eq!(lookup_call_intrinsic("copy"), Some(IntrinsicKind::Copy));
    assert_eq!(lookup_intrinsic("size_of"), Some(IntrinsicKind::SizeOf));
    assert_eq!(lookup_call_intrinsic("size_of[u32]"), Some(IntrinsicKind::SizeOf));
    assert_eq!(lookup_intrinsic("align_of"), Some(IntrinsicKind::AlignOf));
    assert_eq!(lookup_call_intrinsic("align_of[u32]"), Some(IntrinsicKind::AlignOf));
    assert_eq!(lookup_call_intrinsic("crc32"), Some(IntrinsicKind::Crc32));
    assert_eq!(lookup_call_intrinsic("crc32_matches"), Some(IntrinsicKind::Crc32Matches));
    assert_eq!(
        lookup_call_intrinsic("validate_fixed_frame"),
        Some(IntrinsicKind::ValidateFixedFrame)
    );
    assert!(lookup_intrinsic("user_function").is_none());
}

#[test]
fn accepts_compile_time_size_of_for_fixed_types() {
    analyze_source("verb main() -> u64 { return size_of[u32](); }")
        .expect("size_of should accept a fixed-width primitive");
    analyze_source("verb main() -> u64 { return size_of[Array[u8, 4]](); }")
        .expect("size_of should accept a fixed-size array");
}

#[test]
fn accepts_compile_time_align_of_for_fixed_types() {
    analyze_source("verb main() -> u64 { return align_of[u32](); }")
        .expect("align_of should accept a fixed-width primitive");
    analyze_source("verb main() -> u64 { return align_of[Array[u64, 4]](); }")
        .expect("align_of should accept a fixed-size array");
}

#[test]
fn rejects_align_of_without_a_fixed_type_argument() {
    for source in [
        "verb main() -> u64 { return align_of(); }",
        "verb main() -> u64 { return align_of[Buffer](); }",
        "verb main() -> u64 { return align_of[Region[u32]](); }",
    ] {
        analyze_source(source).expect_err("align_of must reject non-fixed or missing types");
    }
}

#[test]
fn rejects_size_of_without_a_fixed_type_argument() {
    for source in [
        "verb main() -> u64 { return size_of(); }",
        "verb main() -> u64 { erg buffer: Buffer = Buffer[4]; return size_of[Buffer](); }",
        "verb main() -> u64 { erg text: String = \"x\"; return size_of[String](); }",
        "verb main() -> u64 { return size_of[Region[u32]](); }",
    ] {
        analyze_source(source).expect_err("size_of must reject non-fixed or missing types");
    }
}

#[test]
fn compiler_provides_serialization_error_domain() {
    analyze_source(
        "verb main() -> Result[Int, SerializationError] { return Result[Int, SerializationError].Err(SerializationError.InvalidChecksum); }",
    )
    .expect("SerializationError should be available as a compiler-provided enum");
}

#[test]
fn accepts_compiler_provided_buffer_length() {
    analyze_source(
        "verb main() -> Int { erg buffer: Buffer = Buffer[4]; return buffer_length(buffer: abs buffer); }",
    )
    .expect("buffer_length should accept a read-only buffer");
}

/// REQ-COPY-0003, REQ-COPY-0020
#[test]
fn accepts_explicit_copy_of_integer_and_boolean_scalars() {
    analyze_source(
        "verb main() -> Int { erg value: u32 = 41u32; erg repeated: u32 = copy(value: abs value); erg flag: Bool = true; erg repeated_flag: Bool = copy(value: abs flag); if repeated_flag { return repeated as Int; } return 0; }",
    )
    .expect("explicit copy should preserve eligible scalar values");
}

/// REQ-OWN-0065
#[test]
fn accepts_bounded_for_ranges_and_rejects_non_integer_bindings() {
    analyze_source(
        "verb main() { for erg index: u32 in 0u32 .. 4u32 { if index == 2u32 { break; } } }",
    )
    .expect("bounded integer range should be valid");
    let error = analyze_source("verb main() { for abs index: u32 in 0u32 .. 4u32 { } }")
        .expect_err("range bindings must be erg");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { callee, .. } if callee == "for")
    );
    let unbounded = analyze_source("verb main() { for erg index: u32 in 1u32 { } }")
        .expect_err("scalar sources must not become unbounded iterators");
    assert!(
        matches!(unbounded.kind, SemanticErrorKind::TypeMismatch { callee, parameter, .. } if callee == "for" && parameter == "array source")
    );
    analyze_source("verb main() { for erg index: u8 in 0u8 .. 255u8 { } }")
        .expect("the maximum representable endpoint is a valid half-open bound");
    analyze_source("verb main() { for erg index: u8 in 0u8 .. 256u16 { } }")
        .expect_err("range bounds must use the declared integer type");
}

/// REQ-COPY-0006, REQ-OWN-0090
#[test]
fn rejects_copy_without_an_explicit_read_only_role() {
    let error = analyze_source(
        "meta copy struct Pair { left: u32, } verb main() { erg value = Pair { left: 41u32, }; erg repeated = copy(value: value); }",
    )
    .expect_err("copy of a participant must require an explicit abs view");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
            if callee == "copy" && parameter == "value"
    ));
}

/// REQ-COPY-0028
#[test]
fn copies_a_scalar_without_a_role() {
    analyze_source(
        "verb main() { erg value: u32 = 41u32; erg repeated: u32 = copy(value: value); erg again = value; }",
    )
    .expect("a scalar is a value and is copied without a role");
}

/// REQ-COPY-0004, REQ-COPY-0007
#[test]
fn rejects_copy_of_owned_aggregate_values() {
    let error = analyze_source(
        "verb main() { erg buffer: Buffer = Buffer[4]; erg repeated = copy(value: abs buffer); drop(buffer); drop(repeated); }",
    )
    .expect_err("copy must reject cleanup-bearing aggregates");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidIntrinsicArgument { callee, parameter }
            if callee == "copy" && parameter == "value"
    ));
}

#[test]
fn rejects_copy_after_an_owning_transfer() {
    let error = analyze_source(
        "meta copy struct Stamp { tick: u32, } verb consume(dat value: Stamp) { } verb main() { erg value = Stamp { tick: 41u32, }; consume(value: dat value); erg repeated: Stamp = copy(value: abs value); }",
    )
    .expect_err("an owning transfer must leave the source unavailable");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "value"
    ));
    // A scalar is a value (ADR-0126): the same transfer of a u32 copies it and
    // the source stays usable.
    analyze_source(
        "verb consume(dat value: u32) { } verb main() { erg value: u32 = 41u32; consume(value: dat value); erg repeated: u32 = copy(value: abs value); }",
    )
    .expect("a scalar given to a dat parameter stays usable");
}

#[test]
fn scalar_copy_preserves_the_owner_across_branch_joins() {
    analyze_source(
        "verb main() -> Int { erg value: u32 = 41u32; if true { erg left: u32 = copy(value: abs value); } else { erg right: u32 = copy(value: abs value); } return value as Int + 1; }",
    )
    .expect("read-only scalar reuse must restore the owner at a branch join");
}

#[test]
fn validates_print_arguments() {
    analyze_source("verb main() { println(int: 42); }").expect("integer output should be valid");
    analyze_source("verb main() { println(string: \"text\"); }")
        .expect("string output should use the same print intrinsic");
    analyze_source("verb main() { erg text = \"text\"; println(string: abs text); }")
        .expect("string bindings should use the same print intrinsic");
}

#[test]
fn accepts_labelled_print_intrinsic_for_strings_and_integers() {
    analyze_source(
        "verb main() { erg bytes = Buffer[1]; println(string: \"text\"); println(int: 42); println(byte: 7u8); println(bool: true); print(buffer: abs bytes); }",
    )
        .expect("labelled output should be valid");
}

#[test]
fn accepts_typed_stderr_and_bounded_format_output() {
    analyze_source(
        "verb main() { erg text = \"value={}\"; erg number = 42; eprintln(string: abs text); eprintln(int: number); eprintln(bool: true); println(format: abs text, int: number); println(format: \"ready={}\", bool: true); }",
    )
    .expect("typed stderr and bounded format output should be valid");
}

#[test]
fn rejects_labelled_print_intrinsic_with_a_mismatched_type() {
    let error = analyze_source("verb main() { print(int: \"text\"); }")
        .expect_err("integer label must reject string values");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidIntrinsicArgument { parameter, .. } if parameter == "int"
    ));
}

#[test]
fn accepts_every_integer_type_for_the_int_label() {
    for type_name in [
        "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "Usize", "Int", "u1", "i7", "u24",
        "i40", "u63",
    ] {
        for verb in ["println", "eprintln"] {
            let source =
                format!("verb main() {{ erg n: {type_name} = 1 as {type_name}; {verb}(int: n); }}");
            analyze_source(&source).unwrap_or_else(|error| {
                panic!("{source}: {verb}(int:) rejected {type_name}: {error:?}")
            });
        }
    }
    analyze_source(
        "verb main() { println(int: 5i64); println(int: 5u64); eprintln(int: 5u8); println(int: 5i16); println(int: 3 as u64 + 4u64); }",
    )
    .expect("integer literals and expressions of any integer type should be valid");
}

#[test]
fn rejects_non_integers_for_the_int_label() {
    for source in [
        "verb main() { erg b: Bool = true; print(int: b); }",
        "verb main() { erg s: String = \"x\"; print(int: s); }",
        "verb main() { print(int: true); }",
        "verb main() { eprint(int: \"x\"); }",
        "verb main() { erg b: Bool = false; eprint(int: b); }",
    ] {
        let error = analyze_source(source).expect_err("int label must reject non-integers");
        assert!(
            matches!(
                error.kind,
                SemanticErrorKind::InvalidIntrinsicArgument { ref parameter, .. } if parameter == "int"
            ),
            "{source}: {error:?}"
        );
    }
}

#[test]
fn rejects_integers_wider_than_64_bits_for_the_int_label() {
    for (source, expected) in [
        ("verb main() { erg a: u128 = 5u128; print(int: a); }", "u128"),
        ("verb main() { erg a: i128 = 5i128; eprint(int: a); }", "i128"),
        ("verb main() { erg a: u65 = 5u65; print(int: a); }", "u65"),
        ("verb main() { print(int: 5i128); }", "i128"),
    ] {
        let error = analyze_source(source).expect_err("int label must reject wide integers");
        assert!(
            matches!(
                error.kind,
                SemanticErrorKind::PrintIntegerTooWide { ref type_name, .. } if type_name == expected
            ),
            "{source}: {error:?}"
        );
    }
}

#[test]
fn accepts_any_integer_up_to_64_bits_in_the_format_form() {
    analyze_source(
        "verb main() { erg a: u33 = 5u33; println(format: \"{}\", int: a); eprintln(format: \"{}\", int: 5u64); println(format: \"{}\", int: 3 as i40); }",
    )
    .expect("format int must accept every integer up to 64 bits");
}

#[test]
fn rejects_integers_wider_than_64_bits_in_the_format_form() {
    for (source, expected) in [
        ("verb main() { erg a: i72 = 5i72; print(format: \"{}\", int: a); }", "i72"),
        ("verb main() { erg a: u128 = 5u128; eprint(format: \"{}\", int: a); }", "u128"),
    ] {
        let error = analyze_source(source).expect_err("format int must reject wide integers");
        assert!(
            matches!(
                error.kind,
                SemanticErrorKind::PrintIntegerTooWide { ref type_name, .. } if type_name == expected
            ),
            "{source}: {error:?}"
        );
    }
}

#[test]
fn rejects_non_integers_in_the_format_form_int_label() {
    let error = analyze_source("verb main() { print(format: \"{}\", int: \"x\"); }")
        .expect_err("format int must reject strings");
    assert!(
        matches!(
            error.kind,
            SemanticErrorKind::InvalidIntrinsicArgument { ref parameter, .. } if parameter == "int"
        ),
        "{error:?}"
    );
}

#[test]
fn accepts_a_u8_binding_for_the_byte_label() {
    analyze_source("verb main() { erg b: u8 = 200u8; println(byte: b); eprintln(byte: b); }")
        .expect("a u8 binding should be valid for the byte label");
}

#[test]
fn rejects_the_byte_label_for_values_that_are_not_u8() {
    for source in [
        "verb main() { erg s: String = \"x\"; print(byte: s); }",
        "verb main() { erg n = 5; print(byte: n); }",
        "verb main() { erg n: u16 = 5u16; print(byte: n); }",
        "verb main() { erg s: String = \"x\"; eprint(byte: s); }",
    ] {
        let error = analyze_source(source).expect_err("byte label must reject non-u8 values");
        assert!(
            matches!(
                error.kind,
                SemanticErrorKind::InvalidIntrinsicArgument { ref parameter, .. } if parameter == "byte"
            ),
            "{source}: {error:?}"
        );
    }
}

#[test]
fn validates_typed_constants_and_resolves_constant_references() {
    analyze_source("const FRAME_HEADER: u16 = 12u16; verb main() -> u16 { return FRAME_HEADER; }")
        .expect("typed constant reference should be valid");
}

#[test]
fn validates_named_pack_offsets_and_rejects_runtime_offsets() {
    analyze_source(
        "const OFFSET: u16 = 8u16; pack Frame { erg storage: Array[u8, 2]; layout little; fields { erg prefix: u8 at 0; erg marker: u8 at OFFSET; } } verb main() { }",
    )
    .expect("named pack offsets should use compile-time constants");
    let error = analyze_source(
        "verb runtime_offset() -> u16 { return 8u16; } pack Frame { erg storage: Array[u8, 2]; layout little; fields { erg marker: u8 at runtime_offset; } } verb main() { }",
    )
    .expect_err("runtime offset names must be rejected");
    assert!(
        matches!(error.kind, SemanticErrorKind::Constant(ConstantError::RuntimeDependency { name }) if name == "runtime_offset")
    );
}

#[test]
fn validates_boolean_literals_and_rejects_integer_bindings() {
    analyze_source(
        "const DEFAULT_LINKED: Bool = false; verb main() -> Bool { erg linked: Bool = false; return linked; }",
    )
    .expect("Boolean literals should be valid values and constants");
    let error = analyze_source("verb main() { erg count: Int = true; }")
        .expect_err("Boolean literals must not coerce to integers");
    assert!(matches!(error.kind, SemanticErrorKind::BindingTypeMismatch { .. }));
}

#[test]
fn rejects_duplicate_and_overflowing_constants() {
    let duplicate = analyze_source("const LIMIT: u8 = 4u8; const LIMIT: u8 = 8u8; verb main() { }")
        .expect_err("duplicate constants must be rejected");
    assert!(
        matches!(duplicate.kind, SemanticErrorKind::DuplicateConstantName { name } if name == "LIMIT")
    );

    analyze_source("const LIMIT: u8 = 256u16; verb main() { }")
        .expect_err("constant overflow must be rejected");

    let cycle =
        analyze_source("const FIRST: u8 = SECOND; const SECOND: u8 = FIRST; verb main() { }")
            .expect_err("constant cycles must be rejected");
    assert!(matches!(cycle.kind, SemanticErrorKind::Constant(ConstantError::Cycle { .. })));
}

#[test]
fn accepts_forward_referenced_constant_expressions() {
    analyze_source(
        "const ANSWER: Int = OFFSET + 1; const OFFSET: Int = 41; verb main() -> Int { return ANSWER; }",
    )
    .expect("constant expressions may reference later constants");
}

#[test]
fn rejects_runtime_dependencies_in_constant_initializers() {
    let error = analyze_source(
        "verb runtime_value() -> Int { return 41; } const ANSWER: Int = runtime_value(); verb main() { }",
    )
    .expect_err("constants must not depend on runtime calls");
    assert!(
        matches!(error.kind, SemanticErrorKind::Constant(ConstantError::RuntimeDependency { name }) if name == "ANSWER")
    );
}

#[test]
fn accepts_statement_if_control_flow_and_diverging_expression_branches() {
    analyze_source("verb main() -> Int { loop { if 1 == 1 { break; } } return 42; }")
        .expect("statement if should participate in loop control flow");
    analyze_source(
        "verb choose(erg ready: Bool) -> Int { return if ready { return 41; } else { 42 }; }",
    )
    .expect("a diverging expression branch should not require a matching value");
}

#[test]
fn accepts_unsuffixed_integer_literals_in_known_integer_operations() {
    analyze_source("verb main() -> u32 { erg index: u32 = 0; index += 1; return index + 1; }")
        .expect("known integer operands should direct unsuffixed literals");
}

#[test]
fn rejects_out_of_range_unsuffixed_integer_literals_in_known_integer_operations() {
    let error =
        analyze_source("verb main() -> u8 { erg value: u8 = 1; value += 256; return value; }")
            .expect_err("type-directed literals must retain range checking");
    assert!(matches!(error.kind, SemanticErrorKind::NumericLiteralOutOfRange { .. }));
}

#[test]
fn validates_relational_operand_families() {
    analyze_source("verb main() -> Bool { return 1 < 2; }")
        .expect("matching Int operands should compare");
    analyze_source(
        "verb main() -> Bool { erg left: u8 = 1; erg right: u8 = 2; return left <= right; }",
    )
    .expect("matching unsigned operands should compare");
    analyze_source(
        "verb main() -> Bool { erg left: u8 = 1; erg right: i8 = 2; return left < right; }",
    )
    .expect_err("signed and unsigned operands must not mix");
    analyze_source("verb main() -> Bool { return 1 < 2.0; }")
        .expect_err("integer and float operands must not mix");
}

#[test]
fn validates_adr44_operator_operand_families() {
    analyze_source("verb main() -> Bool { return 1 == 1; }")
        .expect("integer equality should be valid");
    analyze_source("verb main() -> Bool { return (1 < 2) != (2 < 3); }")
        .expect("Bool equality should be valid");
    analyze_source("verb main() -> Int { return 7 % 3; }")
        .expect("integer remainder should be valid");
    analyze_source("verb main() -> Bool { return !(1 < 2) || (2 == 3); }")
        .expect("Bool logical operators should be valid");
    analyze_source(
        "verb main() -> u8 { erg left: u8 = 7; erg right: u8 = 3; return left & right; }",
    )
    .expect("integer bitwise operators should be valid");
    analyze_source(
        "verb main() -> u8 { erg left: u8 = 7; erg count: u8 = 1; return left << count; }",
    )
    .expect("unsigned shift counts should be valid");
}

#[test]
fn rejects_adr44_invalid_operator_operands() {
    for source in [
        "verb main() -> Bool { erg left: u8 = 1; erg right: i8 = 1; return left == right; }",
        "verb main() -> Int { return 1.5 % 1.0; }",
        "verb main() -> Bool { return 1 && (2 < 3); }",
        "verb main() -> Int { return 1.5 & 2.5; }",
        "verb main() -> u8 { erg left: u8 = 1; erg count: i8 = 1; return left << count; }",
        "verb main() -> Bool { return !1; }",
    ] {
        analyze_source(source).expect_err("invalid ADR-0044 operands must be rejected");
    }
}

/// Trapping arithmetic on integer literals that overflows its type is a
/// compile-time error (`E1138`); results that fit, wrapping and saturating
/// operators, and non-literal operands are accepted (ADR-0115).
#[test]
fn rejects_constant_arithmetic_overflow() {
    for (source, operator, ty) in [
        ("verb main() -> Int { erg x: u8 = 200u8 + 100u8; return x as Int; }", "+", "u8"),
        ("verb main() -> Int { erg x: u8 = 0u8 - 1u8; return x as Int; }", "-", "u8"),
        ("verb main() -> Int { erg x = 2147483647 + 1; return x; }", "+", "Int"),
        ("verb main() -> Int { erg x: i8 = 64i8 * 2i8; return x as Int; }", "*", "i8"),
    ] {
        let error = analyze_source(source).expect_err("constant overflow must be rejected");
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow { operator: found, ty: found_type })
                    if found == operator && found_type == ty
            ),
            "{source}: {:?}",
            error.kind
        );
    }
    for source in [
        "verb main() -> Int { erg x: u8 = 200u8 + 55u8; return x as Int; }",
        "verb main() -> Int { erg x: i8 = -127i8 - 1i8; return x as Int; }",
        "verb main() -> Int { erg x: u8 = 200u8 +% 100u8; return x as Int; }",
        "verb main() -> Int { erg x: u8 = 200u8 +| 100u8; return x as Int; }",
        "verb main() -> Int { erg a: u8 = 200; erg x = a + 100; return x as Int; }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

/// The minimum signed value divided by `-1` on integer literals overflows
/// its type at compile time (`E1138`); other divisions and every remainder
/// are accepted (ADR-0115).
#[test]
fn rejects_constant_minimum_division_by_minus_one() {
    for (source, ty) in [
        ("verb main() -> Int { erg x = -2147483648i32 / -1i32; return x as Int; }", "i32"),
        ("verb main() -> Int { erg x = -128i8 / -1i8; return x as Int; }", "i8"),
        ("verb main() -> Int { erg x = -549755813888i40 / -1i40; return x as Int; }", "i40"),
    ] {
        let error = analyze_source(source).expect_err("constant MIN / -1 must be rejected");
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::Constant(ConstantError::ArithmeticOverflow { operator, ty: found })
                    if operator == "/" && found == ty
            ),
            "{source}: {:?}",
            error.kind
        );
    }
    for source in [
        "verb main() -> Int { erg x = -2147483647i32 / -1i32; return x as Int; }",
        "verb main() -> Int { erg x = -2147483648i32 / 1i32; return x as Int; }",
        "verb main() -> Int { erg x = -2147483648i32 % -1i32; return x as Int; }",
        "verb main() -> Int { erg x: u8 = 200u8 / 255u8; return x as Int; }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

/// Wrapping and saturating operators take integers only.
#[test]
fn rejects_wrapping_and_saturating_operators_on_non_integers() {
    for source in [
        "verb main() -> Int { erg flag = true; erg other = flag +% flag; return 0; }",
        "verb main() -> Int { erg flag = true; erg other = flag *| flag; return 0; }",
        "verb main() -> Int { erg flag = true; erg other = -%flag; return 0; }",
    ] {
        let error = analyze_source(source).expect_err("non-integer operands must be rejected");
        assert!(
            matches!(error.kind, SemanticErrorKind::TypeMismatch { .. }),
            "{source}: {error:?}"
        );
    }
}

#[test]
fn rejects_statically_provable_invalid_integer_operations() {
    let remainder = analyze_source("verb main() -> Int { return 7 % 0; }")
        .expect_err("constant zero remainder must be rejected");
    assert!(matches!(remainder.kind, SemanticErrorKind::Constant(ConstantError::RemainderByZero)));

    let shift =
        analyze_source("verb main() -> u8 { erg input: u8 = 1; return input << (8 as u8); }")
            .expect_err("constant shift count equal to width must be rejected");
    assert!(matches!(
        shift.kind,
        SemanticErrorKind::Constant(ConstantError::ShiftCountOutOfRange { count, width })
            if count == "8" && width == 8
    ));
}

#[test]
fn builtin_type_registry_defines_supported_types() {
    assert_eq!(lookup_builtin_type("Int"), Some(BuiltinType::Int));
    assert_eq!(lookup_builtin_type("String"), Some(BuiltinType::String));
    assert_eq!(BuiltinType::Buffer.spec().name, "Buffer");
    assert_eq!(BuiltinType::Buffer.spec().status, RegistryStatus::Active);
    assert_eq!(lookup_builtin_type("Array"), Some(BuiltinType::Array));
    assert_eq!(lookup_builtin_type("Map"), Some(BuiltinType::Map));
}

#[test]
fn primitive_type_registry_preserves_width_and_signedness() {
    assert_eq!(primitive_type("u3"), Some(PrimitiveType::Integer { signed: false, width: 3 }));
    assert_eq!(primitive_type("i8"), Some(PrimitiveType::Integer { signed: true, width: 8 }));
    let registry = TypeRegistry::new();
    assert_eq!(
        registry.resolve("f32"),
        Some(SemanticType::Primitive(PrimitiveType::Float { width: 32 }))
    );
    assert_eq!(registry.resolve("Void"), Some(SemanticType::Primitive(PrimitiveType::Void)));
}

#[test]
fn accepts_primitive_integer_boundary_literals() {
    analyze_source(
        "verb main() -> Void { erg a: u3 = 7; erg b: u8 = 255; erg c: i8 = -128; erg d: i8 = 127; erg e: i8 = 0x7F; }",
    )
    .expect("boundary literals should be accepted");
}

#[test]
fn accepts_typed_integer_literals_and_preserves_their_type() {
    analyze_source(
        "verb main() -> Void { erg index = 1u32; erg byte: u8 = 0u8; erg signed: i32 = -1i32; }",
    )
    .expect("typed integer literals should infer and preserve their primitive types");
}

#[test]
fn rejects_typed_integer_literal_mismatches_and_overflow() {
    for source in [
        "verb main() { erg byte: u8 = 1u32; }",
        "verb main() { erg byte = 256u8; }",
        "verb main() { erg byte = -1u8; }",
    ] {
        assert!(
            analyze_source(source).is_err(),
            "typed integer literal must match and fit its suffix: {source}"
        );
    }
}

#[test]
fn rejects_primitive_integer_overflow_and_unsigned_underflow() {
    for source in [
        "verb main() { erg value: u3 = 8; }",
        "verb main() { erg value: u1 = 2; }",
        "verb main() { erg value: u8 = 256; }",
        "verb main() { erg value: u8 = -1; }",
    ] {
        let error = analyze_source(source).expect_err("out-of-range literal must be rejected");
        assert!(matches!(error.kind, SemanticErrorKind::NumericLiteralOutOfRange { .. }));
    }
}

#[test]
fn accepts_a_negated_literal_as_one_value_at_the_type_minimum() {
    for source in [
        "verb main() { erg value: i8 = -128i8; }",
        "verb main() { erg value: i32 = -2147483648i32; }",
        "verb main() { erg value: i64 = -9223372036854775808i64; }",
        "verb main() { erg value = -2147483648; }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source} must pass: {error:?}"));
    }
}

#[test]
fn rejects_a_negated_literal_below_the_type_minimum() {
    let error = analyze_source("verb main() { erg value: i8 = -129i8; }")
        .expect_err("-129i8 must be rejected");
    assert!(matches!(
        &error.kind,
        SemanticErrorKind::NumericLiteralOutOfRange { ty, literal }
            if ty == "i8" && literal == "-129"
    ));
}

#[test]
fn rejects_an_unsuffixed_literal_outside_int_when_no_type_is_expected() {
    let error = analyze_source("verb main() { erg value = 2147483648; }")
        .expect_err("an unsuffixed literal without context is an Int");
    assert!(matches!(
        &error.kind,
        SemanticErrorKind::NumericLiteralOutOfRange { ty, .. } if ty == "Int"
    ));
    analyze_source("verb main() { erg value: u64 = 3000000000; }")
        .expect("an expected type directs the literal");
}

#[test]
fn checks_a_bare_literal_for_the_byte_label_against_u8() {
    for source in ["verb main() { println(byte: 300); }", "verb main() { eprintln(byte: 256); }"] {
        let error = analyze_source(source).expect_err("byte literal above 255 must fail");
        assert!(matches!(
            &error.kind,
            SemanticErrorKind::NumericLiteralOutOfRange { ty, .. } if ty == "u8"
        ));
    }
    analyze_source("verb main() { println(byte: 255); eprintln(byte: 0); }")
        .expect("literals within 0..=255 should pass");
}

#[test]
fn rejects_mismatched_primitive_calls_and_assignments() {
    let call_error = analyze_source(
        "verb consume(erg sample: f32) { } verb main() { erg sample: f64 = 1.5; consume(sample: sample); }",
    )
    .expect_err("primitive call types must match");
    assert!(matches!(
        call_error.kind,
        SemanticErrorKind::TypeMismatch { expected, found, .. }
            if expected == "f32" && found == "f64"
    ));

    let assignment_error = analyze_source(
        "verb main() { erg sample: f32 = 1.5; erg other: f64 = 1.5; sample = other; }",
    )
    .expect_err("primitive assignment types must match");
    assert!(matches!(
        assignment_error.kind,
        SemanticErrorKind::BindingTypeMismatch { expected, found, .. }
            if expected == "f32" && found == "f64"
    ));

    let return_error =
        analyze_source("verb produce() -> f32 { erg sample: f64 = 1.5; return sample; }")
            .expect_err("primitive return types must match");
    assert!(matches!(
        return_error.kind,
        SemanticErrorKind::ReturnTypeMismatch { expected, found }
            if expected == "f32" && found == "f64"
    ));
}

/// REQ-OWN-0106, REQ-OWN-0107
#[test]
fn validates_void_as_a_result_that_hands_nothing_over() {
    analyze_source("verb main() -> Void { }").expect("a Void verb ends at the end of its body");
    let (tokens, errors) = scan("verb main() -> Void { return 0; }");
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let error = parse(tokens).expect_err("a Void verb has no `return`");
    assert!(matches!(
        error.kind,
        actus::parser::ParseErrorKind::Return(
            actus::parser::ReturnSyntaxFault::ReturnWithoutResult
        )
    ));
}

#[test]
fn registry_status_exposes_lifecycle_contract() {
    assert!(RegistryStatus::Active.is_active());
    assert!(!RegistryStatus::Deprecated.is_active());
}

#[test]
fn rejects_unknown_declared_types() {
    let error = analyze_source("verb main(erg buffer: Vector) { }")
        .expect_err("unsupported types must fail before code generation");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownType { name } if name == "Vector"));
}

#[test]
fn rejects_calls_to_unknown_verbs() {
    let error = analyze_source("verb main() { missing_verb(1); }")
        .expect_err("calls must resolve to a declared verb or intrinsic");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UnknownVerb { name } if name == "missing_verb"
    ));
}

#[test]
fn accepts_registered_collection_types() {
    analyze_source("verb main(erg items: Array[Int, 4], erg index: Map) { }")
        .expect("registered collection types should pass semantic analysis");
}

#[test]
fn validates_intrinsic_argument_types() {
    let handle_error = analyze_source("verb main() { erg value = 1; append(ins value, 2); }")
        .expect_err("append handle must be Buffer");
    assert!(matches!(
        handle_error.kind,
        SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. }
            if callee == "append" && parameter == "handle"
    ));
}

#[test]
fn infers_buffer_type_from_buffer_literal() {
    analyze_source("verb main() { erg buffer = Buffer[4]; append(ins buffer, 1); drop(buffer); }")
        .expect("Buffer literal should infer a Buffer owner");
}

#[test]
fn rejects_known_argument_type_mismatches() {
    let error = analyze_source(
        "verb consume(dat buffer: Buffer) { } verb main() { erg value = 1; consume(buffer: value); }",
    )
    .expect_err("known argument type mismatches must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::TypeMismatch { callee, parameter, expected, found }
            if callee == "consume"
                && parameter == "buffer"
                && expected == "Buffer"
                && found == "Int"
    ));
}

#[test]
fn rejects_known_return_type_mismatches() {
    let error = analyze_source("verb main() -> Int { return Buffer[4]; }")
        .expect_err("return type must match the verb declaration");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::ReturnTypeMismatch { expected, found }
            if expected == "Int" && found == "Buffer"
    ));
}

#[test]
fn rejects_typed_initializer_and_assignment_mismatches() {
    let initializer = analyze_source("verb main() { erg buffer: Buffer = 1; }")
        .expect_err("typed initializer must match its binding type");
    assert!(matches!(
        initializer.kind,
        SemanticErrorKind::BindingTypeMismatch { binding, expected, found }
            if binding == "buffer" && expected == "Buffer" && found == "Int"
    ));

    let assignment = analyze_source("verb main() { erg buffer: Buffer = Buffer[1]; buffer = 2; }")
        .expect_err("assignment must match its binding type");
    assert!(matches!(
        assignment.kind,
        SemanticErrorKind::BindingTypeMismatch { binding, expected, found }
            if binding == "buffer" && expected == "Buffer" && found == "Int"
    ));
}

#[test]
fn rejects_assignment_that_changes_an_inferred_primitive_type() {
    let error = analyze_source("verb main() { erg sample = 1.5; sample = 1; }")
        .expect_err("inferred primitive bindings must keep their type");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::BindingTypeMismatch { expected, found, .. }
            if expected == "f64" && found == "Int"
    ));
}

#[test]
fn enforces_return_value_contracts() {
    let missing = analyze_source("verb main() -> Int { erg value = 1; }")
        .expect_err("value-returning verbs must return a value");
    assert!(matches!(missing.kind, SemanticErrorKind::Return(ReturnFault::MissingValue)));
}

#[test]
fn rejects_return_paths_broken_by_loop_exit() {
    let error = analyze_source("verb main() -> Int { loop { break; return 42; } }")
        .expect_err("a loop break can bypass the return");
    assert!(matches!(error.kind, SemanticErrorKind::Return(ReturnFault::MissingValue)));
}

#[test]
fn accepts_non_terminating_loop_with_case_iteration() {
    analyze_source(
        "verb main() -> Int { loop { case true { true => { continue; }, _ => { continue; }, }; } }",
    )
    .expect("a loop without break cannot fall through to a missing return");
}

#[test]
fn keeps_type_and_function_namespaces_separate() {
    analyze_source(
        "verb Buffer() -> Buffer { return Buffer[1]; } verb main() -> Buffer { return Buffer(); }",
    )
    .expect("a type name and a function name may coexist in separate namespaces");
}

#[test]
fn rejects_duplicate_verbs_in_the_function_namespace() {
    let error = analyze_source("verb main() { } verb main() { }")
        .expect_err("duplicate verb declarations must fail");
    assert!(matches!(error.kind, SemanticErrorKind::DuplicateVerbName { name } if name == "main"));
}

#[test]
fn accepts_buffer_literal_length() {
    analyze_source("verb main() { erg buffer: Buffer = Buffer[4]; drop(buffer); }")
        .expect("Buffer literal lengths should be accepted");
}

#[test]
fn accepts_crc32_over_a_read_only_buffer_range() {
    analyze_source(
        "verb main() -> Int { erg buffer: Buffer = Buffer[4]; return crc32(buffer: abs buffer, start: 0, end: 4) as Int; }",
    )
    .expect("crc32 should accept a read-only buffer and integer range");
}

#[test]
fn accepts_crc32_match_validation_over_a_read_only_buffer_range() {
    analyze_source(
        "verb main() -> Int { erg buffer: Buffer = Buffer[4]; return crc32_matches(buffer: abs buffer, start: 0, end: 0, expected: 0); }",
    )
    .expect("crc32_matches should accept a read-only buffer and integer range");
}

#[test]
fn accepts_fixed_frame_validation_over_a_read_only_buffer() {
    analyze_source(
        "verb main() -> Int { erg buffer: Buffer = Buffer[9]; return validate_fixed_frame(buffer: abs buffer, little: 1, version_offset: 0, expected_version: 1, payload_offset: 2, payload_length: 3, checksum_start: 0, checksum_end: 5, checksum_offset: 5); }",
    )
    .expect("validate_fixed_frame should accept a read-only buffer and integer contract values");
}

#[test]
fn rejects_a_non_buffer_crc32_source() {
    let error = analyze_source(
        "verb main() -> Int { erg value: u32 = 1u32; return crc32(buffer: abs value, start: 0, end: 1); }",
    )
    .expect_err("crc32 should reject non-buffer sources");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidIntrinsicArgument { callee, parameter }
            if callee == "crc32" && parameter == "buffer"
    ));
}

#[test]
fn rejects_intrinsic_wrong_argument_count() {
    let error =
        analyze_source("verb main() { append(1); }").expect_err("append requires two arguments");
    assert!(
        matches!(error.kind, SemanticErrorKind::WrongArgumentCount { callee } if callee == "append")
    );
}

#[test]
fn rejects_non_integer_buffer_lengths() {
    let error = analyze_source("verb main() { erg buffer = Buffer[\"large\"]; }")
        .expect_err("Buffer length must be an integer");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidIntrinsicArgument { callee, parameter } if callee == "Buffer" && parameter == "length")
    );
}

#[test]
fn rejects_borrow_as_append_handle() {
    let error = analyze_source(
        "verb main() { erg buffer: Buffer = Buffer[4]; { abs view = ref buffer; append(ins view, 1); } }",
    )
    .expect_err("append must require an exclusive owner");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { callee, parameter, .. } if callee == "append" && parameter == "handle")
    );
}

#[test]
fn rejects_declarations_that_shadow_intrinsics() {
    let error =
        analyze_source("verb allocate() { }").expect_err("intrinsic names must be reserved");
    assert!(
        matches!(error.kind, SemanticErrorKind::ReservedIntrinsicName { name } if name == "allocate")
    );
}

#[test]
fn accepts_typed_float_literals_and_rejects_mismatched_suffixes() {
    analyze_source("verb main() { erg value: f32 = 1.5f32; erg other: f64 = 2.5; }")
        .expect("typed float literals should preserve their declared width");
    let error = analyze_source("verb main() { erg value: f32 = 1.5f64; }")
        .expect_err("a typed f64 literal must not silently narrow to f32");
    assert!(matches!(error.kind, SemanticErrorKind::BindingTypeMismatch { .. }));
}
