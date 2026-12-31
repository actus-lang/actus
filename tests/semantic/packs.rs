use crate::explicit_receiver_parity::assert_outcome;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{PackLayoutError, SemanticErrorKind, analyze};

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

#[test]
fn accepts_fully_covered_u8_u16_and_u32_packs() {
    for source in [
        "pack Byte { erg storage: u8; layout little; fields { erg low: u4 at 0; abs high: u4 at 4; } }",
        "pack Word { erg storage: u16; layout big; fields { erg low: u8 at 0; abs high: u8 at 8; } }",
        "pack Register { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs mode: u3 at 1; erg channel: u5 at 4; abs _reserved: u23 at 9 = 0; } }",
    ] {
        analyze_source(source).expect("fully covered pack should validate");
    }
}

#[test]
fn accepts_a_fixed_serialization_contract() {
    let model = analyze_source(
        "pack FramePack { erg storage: Array[u8, 32]; layout little; fields { erg word_0: u64 at 0; erg word_1: u64 at 64; erg word_2: u64 at 128; erg word_3: u64 at 192; } } serialize Frame from FramePack { layout little; version u16 at 0; payload bytes at 2 length 16; checksum crc32 over 0 .. 18 at 18; }",
    )
    .expect("fixed serialization contract should validate");
    let contract = &model.serialization_contracts[0];
    assert_eq!(contract.name, "Frame");
    assert_eq!(contract.validate_name, "frame_validate");
    assert_eq!(contract.payload_length, 16);
    assert_eq!(contract.checksum_offset, 18);
}

#[test]
fn rejects_pointer_bearing_or_dynamic_pack_fields_from_serialized_state() {
    for field_type in ["Buffer", "String", "Region[u8]"] {
        let source = format!(
            "pack State {{ erg storage: Array[u8, 8]; layout little; fields {{ erg value: {field_type} at 0; }} }}"
        );
        let error = analyze_source(&source)
            .expect_err("serialized pack fields must not contain pointers or dynamic state");
        assert!(
            matches!(
                error,
                SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackFieldType { .. })
            ),
            "unexpected diagnostic for {field_type}: {error:?}"
        );
    }
}

#[test]
fn rejects_overlapping_serialization_sections() {
    let error = analyze_source(
        "pack FramePack { erg storage: Array[u8, 32]; layout little; fields { erg word_0: u64 at 0; erg word_1: u64 at 64; erg word_2: u64 at 128; erg word_3: u64 at 192; } } serialize Frame from FramePack { layout little; version u16 at 0; payload bytes at 1 length 16; checksum crc32 over 0 .. 17 at 17; }",
    )
    .expect_err("overlapping serialization sections must be rejected");
    assert!(matches!(error, SemanticErrorKind::InvalidSerializationContract { .. }));
}

#[test]
fn rejects_generated_serialization_api_name_collisions() {
    let error = analyze_source(
        "pack FramePack { erg storage: Array[u8, 32]; layout little; fields { erg word_0: u64 at 0; erg word_1: u64 at 64; erg word_2: u64 at 128; erg word_3: u64 at 192; } } serialize Frame from FramePack { layout little; version u16 at 0; payload bytes at 2 length 16; checksum crc32 over 0 .. 18 at 18; } verb frame_validate() { }",
    )
    .expect_err("generated serialization API names must not collide");
    assert!(matches!(error, SemanticErrorKind::InvalidSerializationContract { .. }));
}

#[test]
fn accepts_a_bounded_u8_array_as_multi_word_pack_storage() {
    analyze_source(
        "pack CacheLine { erg storage: Array[u8, 64]; layout little; fields { erg word_0: u128 at 0; erg word_1: u128 at 128; erg word_2: u128 at 256; erg word_3: u128 at 384; } }",
    )
    .expect("a 64-byte array-backed pack should validate its frontend layout");
}

#[test]
fn records_multi_word_pack_layout_identity_and_field_metadata() {
    let model = analyze_source(
        "pack CacheLine { erg storage: Array[u8, 64]; layout little; fields { erg word_0: u128 at 0; erg word_1: u128 at 128; erg word_2: u128 at 256; erg word_3: u128 at 384; } }",
    )
    .expect("multi-word pack metadata should be semantic data");
    let layout = &model.pack_layouts[0];
    assert_eq!(layout.storage, "Array[u8,64]");
    assert_eq!(layout.storage_bytes, 64);
    assert_eq!(layout.storage_bits, 512);
    assert_eq!(layout.alignment_bytes, 1);
    assert_eq!(layout.endianness, "little");
    assert_eq!(layout.fields[2].name, "word_2");
    assert_eq!(layout.fields[2].offset, 256);
    assert!(!layout.fields[2].has_default);
    assert!(layout.identity.contains("Array[u8,64]"));
}

#[test]
fn records_pack_field_defaults_in_the_layout_contract() {
    let model = analyze_source(
        "pack Flags { erg storage: u8; layout little; fields { abs enabled: u1 at 0 = 0; abs _reserved: u7 at 1 = 0; } }",
    )
    .expect("defaulted pack fields should be represented in semantic metadata");
    let fields = &model.pack_layouts[0].fields;
    assert!(fields[0].has_default);
    assert!(fields[1].has_default);
}

#[test]
fn accepts_indexed_pack_storage_reads_writes_and_nested_control_flow() {
    analyze_source(
        "pack CacheLine { erg storage: Array[u8, 4]; layout little; fields { erg byte_0: u8 at 0; erg byte_1: u8 at 8; erg byte_2: u8 at 16; erg byte_3: u8 at 24; } } verb mutate(ins slot: u8) { slot += 1; } verb update(erg column: CacheLine, abs index: Int) { if true { column.storage[index] = 7; column.storage[index] += 1; mutate(slot: ins column.storage[index]); } } verb read(abs column: CacheLine, abs index: Int) -> u8 { return column.storage[index]; }",
    )
    .expect("pack storage indexing should follow ordinary array place rules");
}

#[test]
fn accepts_indexed_pack_field_reads_and_writes() {
    analyze_source(
        "pack Example { erg storage: Array[u8, 8]; layout little; fields { erg links: Array[u32, 2] at 0; } } verb main() -> Int { erg example = Example { storage: Array[u8, 8](), }; erg index: u32 = 1u32; example.links[index] = 41u32; return example.links[index] as Int; }",
    )
    .expect("array-valued pack fields should support indexed reads and writes");
}

#[test]
fn accepts_nested_indexed_pack_field_access() {
    analyze_source(
        "pack Example { erg storage: Array[u8, 8]; layout little; fields { erg links: Array[u32, 2] at 0; } } struct Fabric { erg cells: Array[Example, 2], } verb main() -> Int { erg fabric: Fabric = Fabric { cells: Array[Example, 2](), }; fabric.cells[1u32].links[0u32] = 41u32; return fabric.cells[1u32].links[0u32] as Int; }",
    )
    .expect("indexed pack fields should compose with arrays of pack values");
}

#[test]
fn records_indexed_pack_field_width_without_truncation() {
    let model = analyze_source(
        "pack Example { erg storage: Array[u8, 32]; layout little; fields { erg links: Array[u32, 8] at 0; } }",
    )
    .expect("a 32-byte indexed field should validate");
    let field = &model.pack_layouts[0].fields[0];
    assert_eq!(field.width, 256);
    assert_eq!(field.indexed_count, Some(8));
}

#[test]
fn rejects_constant_index_outside_pack_field_capacity() {
    let error = analyze_source(
        "pack Example { erg storage: Array[u8, 8]; layout little; fields { erg links: Array[u32, 2] at 0; } } verb main(abs example: Example) -> u32 { return example.links[2u32]; }",
    )
    .expect_err("pack field indexing must use the declared array capacity");
    assert!(matches!(error, SemanticErrorKind::IndexOutOfBounds { .. }));
}

#[test]
fn rejects_indexed_writes_to_read_only_pack_fields() {
    let error = analyze_source(
        "pack Example { erg storage: Array[u8, 8]; layout little; fields { abs links: Array[u32, 2] at 0; } } verb main(erg example: Example) { example.links[0u32] = 41u32; }",
    )
    .expect_err("read-only indexed pack fields must reject writes");
    assert!(matches!(
        error,
        SemanticErrorKind::InvalidFieldAssignmentTarget { field } if field == "links"
    ));
}

#[test]
fn accepts_pack_types_as_bounded_array_elements() {
    analyze_source(
        "pack Cell { erg storage: Array[u8, 2]; layout little; fields { erg marker: u8 at 0; erg tail: u8 at 8; } } struct Fabric { erg cells: Array[Cell, 64], }",
    )
    .expect("declared packs should be valid array element types");
}

#[test]
fn rejects_unknown_pack_types_as_array_elements() {
    let error = analyze_source("struct Fabric { erg cells: Array[MissingPack, 2], }")
        .expect_err("unknown array pack elements must be rejected");
    assert!(matches!(error, SemanticErrorKind::UnknownType { name } if name == "MissingPack"));
}

#[test]
fn rejects_a_constant_index_outside_pack_storage_capacity() {
    let error = analyze_source(
        "pack CacheLine { erg storage: Array[u8, 2]; layout little; fields { erg byte_0: u8 at 0; erg byte_1: u8 at 8; } } verb read(abs column: CacheLine) -> u8 { return column.storage[2]; }",
    )
    .expect_err("pack storage indexing must use its declared byte capacity");
    assert!(matches!(
        error,
        SemanticErrorKind::IndexOutOfBounds { index, capacity } if index == "2" && capacity == "2"
    ));
}

#[test]
fn rejects_indexed_mutation_through_an_abs_pack_storage_owner() {
    let error = analyze_source(
        "pack CacheLine { erg storage: Array[u8, 2]; layout little; fields { erg byte_0: u8 at 0; erg byte_1: u8 at 8; } } verb update(abs column: CacheLine) { column.storage[0] = 7; }",
    )
    .expect_err("an abs pack must not expose mutable indexed storage");
    assert!(matches!(
        error,
        SemanticErrorKind::InvalidMutation { name } if name == "column"
    ));
}

#[test]
fn rejects_invalid_multi_word_pack_storage_contracts() {
    for source in [
        "pack WrongElement { erg storage: Array[u16, 64]; layout little; fields { erg word_0: u128 at 0; erg word_1: u128 at 128; erg word_2: u128 at 256; erg word_3: u128 at 384; } }",
        "pack Empty { erg storage: Array[u8, 0]; layout little; fields { } }",
        "struct Config { erg capacity: Usize, } pack Runtime { erg storage: Array[u8, N]; layout little; fields { } }",
    ] {
        assert!(matches!(
            analyze_source(source),
            Err(SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage { .. }))
        ));
    }
}

#[test]
fn rejects_unsupported_pack_storage_types() {
    for source in [
        "pack Signed { erg storage: i32; layout little; fields { erg all: u32 at 0; } }",
        "pack Float { erg storage: f32; layout little; fields { erg all: u32 at 0; } }",
    ] {
        assert!(matches!(
            analyze_source(source),
            Err(SemanticErrorKind::PackLayout(PackLayoutError::InvalidPackStorage { .. }))
        ));
    }
}

#[test]
fn rejects_duplicate_pack_names() {
    let error = analyze_source(
        "pack Control { erg storage: u8; layout little; fields { erg all: u8 at 0; } } pack Control { erg storage: u8; layout little; fields { erg all: u8 at 0; } }",
    )
    .expect_err("duplicate pack names must fail");
    assert!(matches!(
        error,
        SemanticErrorKind::DuplicatePackName { name } if name == "Control"
    ));
}

#[test]
fn rejects_pack_field_overlaps_with_bit_details() {
    let error = analyze_source(
        "pack Control { erg storage: u8; layout little; fields { erg first: u4 at 0; abs second: u4 at 3; } }",
    )
    .expect_err("overlapping fields must be rejected");
    assert!(matches!(
        error,
        SemanticErrorKind::PackLayout(PackLayoutError::PackFieldOverlap { field, other, start: 3, end: 4, .. })
            if field == "second" && other == "first"
    ));
}

#[test]
fn rejects_pack_fields_beyond_storage_capacity() {
    let error = analyze_source(
        "pack Control { erg storage: u8; layout little; fields { erg first: u4 at 0; abs second: u5 at 4; } }",
    )
    .expect_err("out-of-bounds fields must be rejected");
    assert!(matches!(
        error,
        SemanticErrorKind::PackLayout(PackLayoutError::PackFieldOutOfBounds { field, offset: 4, width: 5, capacity: 8, .. })
            if field == "second"
    ));
}

#[test]
fn rejects_uncovered_bits_without_reserved_field() {
    let error = analyze_source(
        "pack Control { erg storage: u8; layout little; fields { erg first: u3 at 0; abs second: u4 at 4; } }",
    )
    .expect_err("gaps must require an explicit reserved field");
    assert!(matches!(
        error,
        SemanticErrorKind::PackLayout(PackLayoutError::PackUncoveredBits { start: 3, end: 4, .. })
    ));
}

#[test]
fn accepts_pack_literals_and_erg_field_assignment() {
    analyze_source(
        "pack Control { erg storage: u8; layout little; fields { erg enabled: u1 at 0; abs _reserved: u7 at 1; } } verb main() -> Int { erg control = Control { storage: 0, }; control.enabled = 1; return control.enabled as Int; }",
    )
    .expect("pack storage and erg fields should be usable");
}

#[test]
fn rejects_writes_to_abs_pack_fields() {
    let error = analyze_source(
        "pack Control { erg storage: u8; layout little; fields { abs mode: u1 at 0; abs _reserved: u7 at 1; } } verb main() -> Int { erg control = Control { storage: 0, }; control.mode = 1; return 0; }",
    )
    .expect_err("abs pack fields must remain read-only");
    assert!(
        matches!(error, SemanticErrorKind::InvalidFieldAssignmentTarget { field } if field == "mode")
    );
}

const TWO_PACKS: &str = "enum Color { Red, Blue, }
pack Bits { erg storage: u32; layout little; fields { erg a: u3 at 0; erg s: i5 at 3; erg b: u8 at 8; erg d: Array[u8, 2] at 16; } }
pack Bytes { erg storage: Array[u8, 2]; layout little; fields { erg n: u16 at 0; } }
";

/// A write to a pack, or the `storage` it starts with, that hands over something other than a
/// number, or an array of another type.
///
/// GitHub issue #269.
/// REQ-TYPE-0076
#[test]
fn a_pack_takes_numbers_and_arrays_of_its_own_type() {
    for (write, field, expected, found) in [
        ("p.a = true;", "a", "u3", "Bool"),
        ("p.a = 1.5;", "a", "u3", "f64"),
        ("p.b = \"x\";", "b", "u8", "String"),
        ("p.b = Buffer[2];", "b", "u8", "Buffer"),
        ("p.b = Color.Blue;", "b", "u8", "Color"),
        ("p.b = if on { true } else { false };", "b", "u8", "Bool"),
        ("p.a = n;", "a", "u3", "Int"),
        ("p.b = 5u16;", "b", "u8", "u16"),
        ("erg q = Bits { storage: n, };", "storage", "u32", "Int"),
        ("p.d = 7;", "d", "Array[u8,2]", "Int"),
        ("p.d = Array[u8, 3]();", "d", "Array[u8,2]", "Array[u8,3]"),
        ("p.d = Array[u16, 2]();", "d", "Array[u8,2]", "Array[u16,2]"),
        ("erg q = Bits { storage: true, };", "storage", "u32", "Bool"),
        ("erg q = Bits { storage: Buffer[2], };", "storage", "u32", "Buffer"),
        ("erg q = Bytes { storage: 5, };", "storage", "Array[u8,2]", "Int"),
        ("erg q = Bytes { storage: Array[u8, 3](), };", "storage", "Array[u8,2]", "Array[u8,3]"),
    ] {
        let source = format!(
            "{TWO_PACKS}verb main() {{ erg on = true; erg n = 2; erg p = Bits {{ storage: 0, }}; {write} }}"
        );
        match analyze_source(&source) {
            Err(SemanticErrorKind::StructFieldTypeMismatch {
                field: at,
                expected: takes,
                found: given,
                ..
            }) => {
                assert_eq!((&*at, &*takes, &*given), (field, expected, found), "{write}");
            }
            other => panic!("{write}: {other:?}"),
        }
    }
}

/// GitHub issue #269.
/// REQ-TYPE-0076
#[test]
fn a_pack_takes_a_number_and_an_array_of_its_own_type() {
    for write in [
        "p.a = 5;",
        "p.s = -16;",
        "p.a = n as u3;",
        "p.b = if on { 1 } else { 2 };",
        "p.b = if on { n as u8 } else { return 0; };",
        "p.d = Array[u8, 2]();",
        "p.d[1] = 3;",
        "erg q = Bits { storage: 7u32, };",
        "erg q = Bytes { storage: Array[u8, 2](), };",
    ] {
        let source = format!(
            "{TWO_PACKS}verb main() -> Int {{ erg on = true; erg n = 2; erg p = Bits {{ storage: 0, }}; {write} return 0; }}"
        );
        if let Err(error) = analyze_source(&source) {
            panic!("{write}: {error:?}");
        }
    }
}

/// A field of a pack, its `storage` and a field of a struct judge a value alike: by the type that
/// the value has, or by the one that a literal takes from the place.
///
/// GitHub issue #269.
/// REQ-TYPE-0076, REQ-TYPE-0002
#[test]
fn a_pack_judges_a_value_as_a_struct_does() {
    let places = ["b.low = VALUE;", "erg w = Bits { storage: VALUE, };", "s.low = VALUE;"];
    for (value, expected) in [
        ("5", "accepted"),
        ("u", "accepted"),
        ("SMALL", "accepted"),
        ("n as u8", "accepted"),
        ("if on { 1 } else { 2 }", "accepted"),
        ("if on { 1 } else if n == 2 { 2 } else { 3 }", "accepted"),
        ("if on { u } else { 2 }", "accepted"),
        ("if on { 3 } else { return 0; }", "accepted"),
        ("case n { 1 => 1, _ => 2, }", "accepted"),
        ("case n { 1 => u, _ => { 2; }, }", "accepted"),
        ("n", "E1033"),
        ("WIDE", "E1033"),
        ("2 + 3", "E1033"),
        ("5u16", "E1033"),
        ("true", "E1033"),
        ("1.5", "E1033"),
        ("if on { n } else { return 0; }", "E1033"),
        ("if on { n } else { 2 }", "E1025"),
        ("300", "E1068"),
        ("-5", "E1068"),
        ("if on { 1 } else { 300 }", "E1068"),
    ] {
        for place in places {
            let write = place.replace("VALUE", value);
            let source = format!(
                "pack Bits {{ erg storage: u8; layout little; fields {{ erg low: u8 at 0; }} }} \
                 struct Plain {{ low: u8, }} const SMALL: u8 = 6; const WIDE: Int = 5; \
                 verb main() -> Int {{ erg on = true; erg n = 2; erg u = 7u8; \
                 erg b = Bits {{ storage: 0, }}; erg s = Plain {{ low: 0, }}; {write} return 0; }}"
            );
            assert_outcome(&write, &source, expected);
        }
    }
}

/// A generic verb does not know that a value of its type parameter is a number of the field.
///
/// GitHub issue #269.
/// REQ-TYPE-0076
#[test]
fn a_default_and_a_value_of_a_type_parameter_are_no_numbers_of_a_field() {
    for (source, expected, found) in [
        (
            "pack P { erg storage: u8; layout little; fields { erg a: u8 at 0 = true; } }",
            "u8",
            "Bool",
        ),
        (
            "pack P { erg storage: u8; layout little; fields { erg a: u8 at 0; } } verb put[T](erg v: T) { erg p = P { storage: 0, }; p.a = v; }",
            "u8",
            "T",
        ),
    ] {
        match analyze_source(source) {
            Err(SemanticErrorKind::StructFieldTypeMismatch {
                expected: takes,
                found: given,
                ..
            }) => {
                assert_eq!((&*takes, &*given), (expected, found), "{source}");
            }
            other => panic!("{source}: {other:?}"),
        }
    }
}

/// GitHub issue #342: a default is judged as a value that the field receives, at the default. A
/// default that calls a verb is only told from what is no number.
///
/// REQ-TYPE-0076
#[test]
fn a_default_is_a_value_that_the_field_receives() {
    let code = |ty: &str, rest: &str, default: &str| {
        let source = format!(
            "const K: u8 = 3; const W: Int = 3; verb five() -> u8 {{ return 5u8; }} \
             pack P {{ erg storage: u16; layout little; \
             fields {{ erg a: {ty} at 0 = {default}; abs _reserved: {rest} = 0; }} }}"
        );
        let (tokens, errors) = actus::lexer::scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let program = actus::parser::parse(tokens).expect("the pack parses");
        actus::semantic::analyze(&program).err().map(|error| {
            assert_eq!(error.span.start, source.find(&format!("= {default};")).unwrap() + 2);
            actus::diagnostics::semantic_diagnostic(&error).code().to_owned()
        })
    };
    let byte = |default: &str| code("u8", "u8 at 8", default);
    for default in
        ["9", "255", "9u8", "K", "K + 1", "W as u8", "five()", "if true { 1 } else { K }"]
    {
        assert_eq!(byte(default), None, "{default}");
    }
    for (default, expected) in
        [("300", "E1068"), ("-1", "E1068"), ("missing", "E1003"), ("9u16", "E1033"), ("W", "E1033")]
    {
        assert_eq!(byte(default).as_deref(), Some(expected), "{default}");
    }
    assert_eq!(code("u4", "u12 at 4", "15"), None);
    assert_eq!(code("u4", "u12 at 4", "16").as_deref(), Some("E1068"));
    assert_eq!(code("i8", "u8 at 8", "-128"), None);
    assert_eq!(code("Array[u4, 2]", "u8 at 8", "0").as_deref(), Some("E1033"));
}
