use actus::formatter::{format_program, format_program_with_comments, source_comments};
use actus::lexer::scan;
use actus::parser::parse;

fn format_source(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    format_program(&program)
}

/// Wrapping and saturating operators keep their spelling, precedence and
/// compound forms through formatting (ADR-0115).
#[test]
fn formats_wrapping_and_saturating_operators_idempotently() {
    let source = "verb mix(erg a: u8, erg b: u8) -> u8 { erg c = a+%b*|b; c-|=a; c*%=b; return -%c +| a -% b; }";
    let formatted = format_source(source);
    assert!(formatted.contains("erg c = a +% b *| b;"), "{formatted}");
    assert!(formatted.contains("c -|= a;"), "{formatted}");
    assert!(formatted.contains("c *%= b;"), "{formatted}");
    assert!(formatted.contains("return -%c +| a -% b;"), "{formatted}");
    assert_eq!(format_source(&formatted), formatted);
}

/// REQ-TYPE-0072
#[test]
fn keeps_the_suffix_of_a_literal_pattern() {
    let formatted = format_source(
        "verb sign(erg x: i8) -> Int { return case x { -3i8=>7, -4=>8, 5=>9, 6i8=>2, _=>1, }; }",
    );
    for arm in ["-3i8 => 7,", "-4 => 8,", "5 => 9,", "6i8 => 2,"] {
        assert!(formatted.contains(arm), "{arm}: {formatted}");
    }
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_a_block_value_without_a_semicolon() {
    let source = "verb pick(erg t: Int) -> Int { erg warm: Bool = if t > 15 { true } else { false }; if warm { report(t); } return 0; }";
    let expected = "verb pick(erg t: Int) -> Int {\n    erg warm: Bool = if t > 15 {\n        true\n    } else {\n        false\n    };\n    if warm {\n        report(t);\n    }\n    return 0;\n}\n";

    assert_eq!(format_source(source), expected);
    assert_eq!(format_source(expected), expected);
}

#[test]
fn formats_nested_blocks_and_calls() {
    let source =
        "verb process(){erg buffer=Buffer[10];{abs view=ref buffer;inspect(view,source:view);}}";
    let expected = "verb process() {\n    erg buffer = Buffer[10];\n    {\n        abs view = ref buffer;\n        inspect(view, source: view);\n    }\n}\n";

    assert_eq!(format_source(source), expected);
}

#[test]
fn preserves_metadata_on_external_verbs_idempotently() {
    let formatted =
        format_source("meta target(\"unix\") extern \"C\" verb native_boundary() -> Int;");
    assert!(formatted.contains("meta target(\"unix\")"));
    assert!(formatted.contains("extern \"C\" verb native_boundary()"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_must_use_metadata_idempotently() {
    let formatted = format_source(
        "meta must_use(\"check the result before continuing\") verb status() -> Int { return 0; }",
    );
    assert!(formatted.contains("meta must_use(\"check the result before continuing\")"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_effect_metadata_idempotently() {
    let formatted =
        format_source("meta effect(\"filesystem\", \"blocking\") verb load() -> Int { return 0; }");
    assert!(formatted.contains("meta effect(\"filesystem\", \"blocking\")"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_capability_metadata_idempotently() {
    let formatted = format_source(
        "meta capability(\"windows.file_identity\", \"windows.replace_file\") extern \"C\" verb native_boundary() -> Int;",
    );
    assert!(
        formatted.contains("meta capability(\"windows.file_identity\", \"windows.replace_file\")")
    );
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_repr_metadata_on_value_types_idempotently() {
    let formatted = format_source(
        "meta repr(C) struct Point { x: i32, y: i32, } meta repr(C) enum Axis { X, Y, } meta repr(transparent) struct UserId { value: u64, } meta repr(C, align(8u32)) struct Aligned { value: u8, }",
    );
    assert!(formatted.contains("meta repr(C)"));
    assert!(formatted.contains("meta repr(transparent)"));
    assert!(formatted.contains("meta repr(C, align(8u32))"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_zero_on_drop_metadata_on_value_types_idempotently() {
    let formatted = format_source("meta repr(C) meta zero_on_drop struct Secret { key: u64, }");
    assert!(formatted.contains("meta repr(C)"));
    assert!(formatted.contains("meta zero_on_drop"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_copy_metadata_on_structs_and_enums_idempotently() {
    let formatted = format_source(
        "meta copy struct Header { kind: u8, } meta copy enum Mode { Idle, Run(u8), }",
    );
    assert_eq!(formatted.matches("meta copy").count(), 2);
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_copy_metadata_on_packs_idempotently() {
    let formatted = format_source(
        "meta copy pack Cell { erg storage: u8; layout little; fields { erg kind: u8 at 0; } } meta copy open pack Line { erg storage: Array[u8, 2]; layout big; fields { erg word: u16 at 0; } }",
    );
    assert_eq!(formatted.matches("meta copy").count(), 2);
    assert!(formatted.contains("meta copy\nopen pack Line"), "{formatted}");
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_deterministic_metadata_idempotently() {
    let formatted = format_source("meta deterministic verb stable() -> Int { return 0; }");
    assert!(formatted.contains("meta deterministic"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_realtime_metadata_idempotently() {
    let formatted = format_source("meta realtime verb tick() -> Int { return 0; }");
    assert!(formatted.contains("meta realtime"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_bounded_metadata_idempotently() {
    let formatted = format_source(
        "meta bounded(max_iterations: 1024u32, max_call_depth: 16u32, max_stack_bytes: 4096u64) verb process() -> Int { return 0; }",
    );
    assert!(formatted.contains(
        "meta bounded(max_iterations: 1024u32, max_call_depth: 16u32, max_stack_bytes: 4096u64)"
    ));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_stack_limit_metadata_idempotently() {
    let formatted =
        format_source("meta stack_limit(bytes: 2048u32) verb control() -> Int { return 0; }");
    assert!(formatted.contains("meta stack_limit(bytes: 2048u32)"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_role_method_effect_metadata_idempotently() {
    let formatted =
        format_source("role Writer { meta effect(\"filesystem\") verb write(abs self: Self); }");
    assert!(formatted.contains("meta effect(\"filesystem\")"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_bounded_for_ranges_idempotently() {
    let formatted = format_source(
        "verb main(){for erg index:u32 in 0u32..4u32 { if index == 2u32 { break; } }}",
    );
    assert!(formatted.contains("for erg index: u32 in 0u32..4u32"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn canonicalizes_repeat_to_bounded_for_idempotently() {
    let formatted =
        format_source("verb main(){repeat erg index:u32 in 0u32..4u32 { total += index; }}");
    assert!(formatted.contains("for erg index: u32 in 0u32..4u32"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_named_pack_offsets_idempotently() {
    let formatted = format_source(
        "const OFFSET:u16=8u16;pack Frame{erg storage:Array[u8,2];layout little;fields{erg marker:u8 at OFFSET;}}",
    );
    assert!(formatted.contains("marker: u8 at OFFSET;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_indexed_pack_fields_idempotently() {
    let formatted = format_source(
        "pack Example{erg storage:Array[u8,32];layout little;fields{erg links:Array[u32,8] at 192;}}",
    );
    assert!(formatted.contains("links: Array[u32, 8] at 192;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_serialization_contracts_idempotently() {
    let formatted = format_source(
        "serialize Frame from FramePack{layout little;version u16 at 0;payload bytes at 2 length 16;checksum crc32 over 0..18 at 18;}",
    );
    assert!(formatted.contains("payload bytes at 2 length 16;"));
    assert!(formatted.contains("checksum crc32 over 0 .. 18 at 18;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_scalar_reuse_and_indexed_selection_idempotently() {
    let formatted = format_source(
        "verb main(){erg values:Array[u32,2]=Array[u32,2]();erg value:u32=copy(value:abs values[1]);}",
    );
    assert!(formatted.contains("copy(value: abs values[1])"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_generic_local_binding_types_with_argument_spacing() {
    let formatted =
        format_source("verb main() -> Int { erg result: Result[Int,IoError] = Ok(0); return 0; }");

    assert!(formatted.contains("result: Result[Int, IoError]"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_omitted_inferred_roles_without_inventing_source_text() {
    let formatted = format_source(
        "verb read(abs value: Int) -> Int { return 0; } verb main() -> Int { erg source = 1; abs view = ref source; return read(value: view); }",
    );
    assert!(formatted.contains("read(value: view)"));
    assert!(!formatted.contains("read(value: abs view)"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formatting_is_idempotent() {
    let source = "verb process() -> Buffer { erg buffer = Buffer[10]; return buffer; }";
    let formatted = format_source(source);

    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_if_else_without_collapsing_branch_boundaries() {
    let source = "verb choose(erg ready: Bool) -> Int { if ready { return 1; } else if ready { return 2; } else { return 3; } }";
    let formatted = format_source(source);

    assert!(formatted.contains("if ready {\n"));
    assert!(formatted.contains("} else if ready {\n"));
    assert!(formatted.contains("} else {\n"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_statement_if_without_a_trailing_semicolon() {
    let formatted = format_source("verb main() { if 1 == 1 { println(int: 1); } }");
    assert!(formatted.contains("if 1 == 1 {\n"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_typed_float_literal_suffixes() {
    let formatted = format_source("verb main() { erg value: f32 = 1.5f32; }");
    assert!(formatted.contains("1.5f32"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_boolean_literals_without_rewriting_their_values() {
    let formatted = format_source("verb main() -> Bool { erg linked: Bool = false; return true; }");
    assert!(formatted.contains("linked: Bool = false;"));
    assert!(formatted.contains("return true;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_adjacent_constants_on_consecutive_lines() {
    let formatted = format_source(
        "open const FIRST: u8 = 1u8; open const SECOND: u8 = 2u8; verb main() -> Int { return 0; }",
    );
    assert!(formatted.contains("open const FIRST: u8 = 1u8;\nopen const SECOND: u8 = 2u8;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_one_blank_line_between_top_level_declarations() {
    let formatted = format_source(
        "open const FRAME_BYTES: u8 = 12u8; open pack Frame { erg storage: Array[u8, 1]; layout little; fields { erg value: u8 at 0; } }",
    );
    assert!(formatted.contains("12u8;\n\nopen pack Frame"));
    assert!(!formatted.contains("12u8;\n\n\nopen pack Frame"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_one_blank_line_after_braced_top_level_declarations() {
    let formatted = format_source(
        "enum Error { Invalid, } verb complete() -> Void { } verb main() -> Int { return 0; }",
    );
    assert!(formatted.contains("}\n\nverb complete"));
    assert!(formatted.contains("verb complete() -> Void {}\n\nverb main"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn places_role_closing_brace_on_its_own_line() {
    let formatted = format_source("open role Writer { verb write(abs self: Int); }");
    assert!(formatted.contains("    verb write(abs self: Int);\n}"));
    assert!(!formatted.contains("\n verb write(abs self: Int);"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_the_complete_monotonic_time_surface_idempotently() {
    let source = concat!(
        "import std::time;\n",
        "verb main() -> Int {\n",
        "erg started: Instant = now();\n",
        "erg budget: Duration = duration_nanos(nanos: erg 1000u64);\n",
        "erg deadline = deadline_after(start: abs started, duration: abs budget);\n",
        "erg timer = timer_one_shot();\n",
        "erg delayed = delay(duration: abs budget);\n",
        "return 0;\n",
        "}\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("import std::time;"));
    assert!(formatted.contains("deadline_after(start: abs started"));
    assert!(formatted.contains("timer_one_shot()"));
    assert!(formatted.contains("delay(duration: abs budget)"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_the_public_utf8_boundary_idempotently() {
    let source = concat!(
        "import std::string;\n",
        "verb copy_text(dat storage: Buffer, abs source: String) -> Result[Utf8Buffer, StringError] {\n",
        "erg result = utf8_from_string(text: abs source, storage: dat storage);\n",
        "return result;\n",
        "}\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("import std::string;"));
    assert!(formatted.contains("utf8_from_string(text: abs source, storage: dat storage)"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_the_public_wire_checksum_surface_idempotently() {
    let source = concat!(
        "import std::wire;\n",
        "verb checksum() -> Int {\n",
        "erg input: Buffer = Buffer[0];\n",
        "erg start: u32 = 0u32;\n",
        "erg end: u32 = 0u32;\n",
        "erg result = wire_crc16_ccitt(input: abs input, start: erg start, end: erg end);\n",
        "return 0;\n",
        "}\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("import std::wire;"));
    assert!(formatted.contains("wire_crc16_ccitt("));
    assert!(formatted.contains("start:"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_the_public_region_surface_idempotently() {
    let source = concat!(
        "import std::region;\n",
        "verb main() -> Int {\n",
        "erg backing: Buffer = Buffer[4];\n",
        "erg length: u64 = 1u64;\n",
        "erg start: u64 = 0u64;\n",
        "erg count: u64 = 1u64;\n",
        "erg opened = region_open[u32](backing: dat backing, logical_length: erg length, window_start: erg start, window_count: erg count);\n",
        "return 0;\n",
        "}\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("import std::region;"));
    assert!(formatted.contains("region_open[u32]("));
    assert!(formatted.contains("backing: dat backing"));
    assert!(formatted.contains("window_count: erg count"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_const_generic_declarations_without_changing_meaning() {
    let formatted = format_source(
        "struct Fabric[N: Usize] { cells: Array[Int, N], } verb main() -> Bool { return false; }",
    );
    assert!(formatted.contains("struct Fabric[N: Usize] {"));
    assert!(formatted.contains("cells: Array[Int, N]"));
    assert!(formatted.contains("return false;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_qualified_import_paths_and_uses_idempotently() {
    let source = concat!(
        "import { driver::{i2c, uart}, telemetry::uart as telem_uart, open sensors::imu };\n",
        "verb main() -> Int { return 0; }\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("telemetry::uart as telem_uart"));
    assert!(formatted.contains("import {"));
    assert!(formatted.contains("driver::i2c,"));
    assert!(formatted.contains("driver::i2c"));
    assert!(formatted.contains("open sensors::imu"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn groups_contiguous_imports_without_opening_their_namespaces() {
    let source = "import std::io; import std::wire; verb main() -> Int { return 0; }";
    let formatted = format_source(source);

    assert!(formatted.contains("import {\n    std::io,\n    std::wire,\n};"));
    assert!(!formatted.contains("import std::io;"));
    assert!(!formatted.contains("import std::wire;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn groups_all_file_imports_even_when_source_separates_them() {
    let source = "import std::io; verb helper() -> Int { return 0; } import std::wire; verb main() -> Int { return helper(); }";
    let formatted = format_source(source);

    assert_eq!(formatted.matches("import {").count(), 1);
    assert!(formatted.contains("std::io,"));
    assert!(formatted.contains("std::wire,"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_array_backed_packs_idempotently_with_layout_metadata() {
    let source = "pack Frame { erg storage: Array[u8, 4]; layout big; fields { erg marker: u8 at 0; abs tail: u8 at 24 = 0; } }";
    let formatted = format_source(source);

    assert!(formatted.contains("erg storage: Array[u8, 4];"));
    assert!(formatted.contains("layout big;"));
    assert!(formatted.contains("erg marker: u8 at 0;"));
    assert!(formatted.contains("abs tail: u8 at 24 = 0;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_pack_array_element_types_idempotently() {
    let source = "pack Cell { erg storage: u8; layout little; fields { erg marker: u8 at 0; } } struct Fabric { cells: Array[Cell, 2], }";
    let formatted = format_source(source);

    assert!(formatted.contains("cells: Array[Cell, 2]"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_pack_storage_and_field_documentation_in_place() {
    let source = concat!(
        "\"\"\"Frame layout.\"\"\"\n",
        "pack Frame {\n",
        "\"\"\"Raw storage bytes.\"\"\"\n",
        "erg storage: Array[u8, 2];\n",
        "layout little; fields {\n",
        "\"\"\"Message marker.\"\"\"\n",
        "erg marker: u8 at 0;\n",
        "abs tail: u8 at 8 = 0;\n",
        "}\n}\n",
    );
    let formatted = format_source(source);

    assert!(formatted.contains("\"\"\"Raw storage bytes.\"\"\"\n    erg storage"));
    assert!(formatted.contains("\"\"\"Message marker.\"\"\"\n        erg marker"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_nested_places_without_collapsing_selectors() {
    let formatted = format_source(
        "verb main() { erg values: Array[Int, 2] = Array[Int, 2](); values[1].field = 7; values[1].field += 1; }",
    );
    assert!(formatted.contains("values[1].field = 7;"));
    assert!(formatted.contains("values[1].field += 1;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formats_typed_constants_and_keeps_their_documentation() {
    let formatted = format_source(
        "\"\"\"Frame size.\"\"\" open const FRAME_SIZE: u16 = 32u16; verb main() { }",
    );
    assert!(formatted.contains("\"\"\"Frame size.\"\"\"\nopen const FRAME_SIZE: u16 = 32u16;"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn formatter_idempotence_holds_for_the_source_corpus() {
    let sources = [
        "verb main() -> Int { return 42; }",
        "verb process() { erg buffer = Buffer[10]; { abs view = ref buffer; inspect(view); } }",
        "verb looped() -> Int { erg value = 0; loop { value = 1; break; } return value; }",
    ];

    for source in sources {
        let formatted = format_source(source);
        assert_eq!(format_source(&formatted), formatted, "formatter changed {source:?}");
    }
}

#[test]
fn parser_round_trip_holds_for_valid_source_corpus() {
    let sources = [
        include_str!("../fixtures/parser/valid/transfer.act"),
        include_str!("../fixtures/parser/valid/drop.act"),
        include_str!("../fixtures/formatter/valid/nested_blocks.act"),
    ];

    for source in sources {
        let formatted = format_source(source);
        let reparsed = format_source(&formatted);
        assert_eq!(reparsed, formatted, "formatted source did not round-trip");
    }
}

#[test]
fn matches_nested_block_formatter_snapshot() {
    let source =
        "verb process(){erg buffer=Buffer[10];{abs view=ref buffer;inspect(view,source:view);}}";
    let actual = format_source(source);
    let expected = include_str!("../fixtures/formatter/snapshots/nested_blocks.format.snap");

    assert_eq!(actual, expected);
}

#[test]
fn preserves_docstrings_and_module_declarations() {
    let source = "\"\"\"Keep this module documentation.\"\"\"\nimport io;\nopen stdout;\n\"\"\"Keep this verb documentation.\"\"\"\nverb main() -> Int { return 0; }\n";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    let formatted = format_program_with_comments(&program, &comments);

    assert!(formatted.contains("\"\"\"Keep this module documentation.\"\"\""));
    assert!(formatted.contains("\"\"\"Keep this verb documentation.\"\"\""));
    assert!(formatted.contains("import io;"));
    assert!(formatted.contains("open stdout;"));
}

#[test]
fn preserves_docstrings_before_declarations() {
    let source = "\"\"\"Keeps this public documentation.\"\"\"\nopen struct Reader { erg buffer: Buffer, }\n";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    let formatted = format_program_with_comments(&program, &comments);

    assert!(formatted.contains("\"\"\"Keeps this public documentation.\"\"\""));
    assert!(formatted.contains("open struct Reader"));
}

#[test]
fn does_not_duplicate_open_sibling_docstrings() {
    let source = "\"\"\"Re-export the time implementation.\"\"\"\nopen timer;\n";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    let formatted = format_program_with_comments(&program, &comments);

    assert_eq!(formatted.matches("Re-export the time implementation.").count(), 1);
    assert_eq!(format_program_with_comments(&program, &comments), formatted);
}

#[test]
fn collapses_adjacent_identical_docstrings() {
    let source = concat!(
        "\"\"\"Facade documentation.\"\"\"\n",
        "\"\"\"Facade documentation.\"\"\"\n",
        "open io;\n",
    );
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    let formatted = format_program_with_comments(&program, &comments);

    assert_eq!(formatted.matches("Facade documentation.").count(), 1);
}

#[test]
fn round_trips_structured_verb_contracts() {
    let source = r###"
"""
contract:
ownership:
    The caller keeps ownership.
purpose:
    Read one frame.
"""
verb read_frame(abs source: Buffer) -> Int { return 0; }
"###;
    let formatted = format_source(source);
    assert!(formatted.contains("contract:"));
    assert!(formatted.contains("purpose:"));
    assert!(formatted.contains("The caller keeps ownership."));
    assert!(formatted.find("purpose:") < formatted.find("ownership:"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn preserves_roles_in_wrapped_external_parameters() {
    let source = r#"unsafe extern "C" verb append_range(
        ins target: Buffer,
        abs source: Buffer,
        erg offset: Int,
        erg length: Int
    ) -> Int;"#;
    let formatted = format_source(source);

    assert!(formatted.contains("ins target: Buffer"));
    assert!(formatted.contains("abs source: Buffer"));
    assert!(formatted.contains("erg offset: Int"));
    assert!(formatted.contains("erg length: Int"));
    assert_eq!(format_source(&formatted), formatted);
}

#[test]
fn keeps_spaces_in_generic_call_types() {
    let source = "verb main() -> Result[Int, IoError] { return Result[Int, IoError].Ok(1); }";
    let formatted = format_source(source);

    assert!(formatted.contains("Result[Int, IoError].Ok(1)"), "formatted: {formatted}");
    assert_eq!(format_source(&formatted), formatted);
}

/// A signature whose line, with its ` {`, reaches 100 columns stays on one
/// line; one column more places one parameter per line, even for a single
/// parameter.
#[test]
fn wraps_signatures_past_the_target_line_width() {
    let fitting = "verb fits(dat sample: Result[SensorMeasurement, SensorFault]) -> Result[CalibratedReading, Errors] {";
    assert_eq!(fitting.len(), 100);
    let source = format!("{fitting}\n    return sample;\n}}\n");
    assert_eq!(format_source(&source), source);

    let source = "verb fits(dat sample: Result[SensorMeasurement, SensorFault]) -> Result[CalibratedReading, Errorss] { return sample; }";
    let expected = "verb fits(\n    dat sample: Result[SensorMeasurement, SensorFault]\n) -> Result[CalibratedReading, Errorss] {\n    return sample;\n}\n";
    let formatted = format_source(source);
    assert_eq!(formatted, expected);
    assert_eq!(format_source(&formatted), formatted);
}

/// A call whose line, with the `;` after it, reaches 100 columns stays on one
/// line; one column more places one argument per line.
#[test]
fn wraps_calls_past_the_target_line_width() {
    let fitting = "    erg filtered = apply_low_pass_filter(samples: ins capture.window, cutoff_hertz: erg cutoff_hzs);";
    assert_eq!(fitting.len(), 100);
    let source = format!("verb run() {{\n{fitting}\n}}\n");
    assert_eq!(format_source(&source), source);

    let source = "verb run() { erg filtered = apply_low_pass_filter(samples: ins capture.window, cutoff_hertz: erg cutoff_hzss); }";
    let expected = "verb run() {\n    erg filtered = apply_low_pass_filter(\n        samples: ins capture.window,\n        cutoff_hertz: erg cutoff_hzss\n    );\n}\n";
    let formatted = format_source(source);
    assert_eq!(formatted, expected);
    assert_eq!(format_source(&formatted), formatted);
}

fn format_with_comments(source: &str) -> String {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let comments = source_comments(source, &tokens);
    let program = parse(tokens).expect("source should parse");
    format_program_with_comments(&program, &comments)
}

/// `#` comments on their own line and after code survive formatting in
/// place, inside nested blocks and at the end of a block, and a repeated
/// comment line is not collapsed.
#[test]
fn keeps_line_comments_in_verb_bodies() {
    let source = concat!(
        "# File comment.\n",
        "verb main() -> Int {\n",
        "    # Leading comment.\n",
        "    erg peak: u8 = 200u8 +| 100u8; # saturates at 255\n",
        "    #\n",
        "    #\n",
        "    if peak == 255u8 {\n",
        "        # Nested comment.\n",
        "        return 1; # nested trailing\n",
        "    }\n",
        "    # End of block.\n",
        "    return 0;\n",
        "}\n",
        "# Last comment.\n",
    );

    let formatted = format_with_comments(source);

    assert_eq!(formatted, source);
}

/// A trailing comment stays on the line of its field, variant or role
/// method, including the last one before the closing brace.
#[test]
fn keeps_trailing_comments_on_fields_variants_and_methods() {
    let source = concat!(
        "struct Point {\n",
        "    erg x: Int, # horizontal\n",
        "    erg y: Int, # vertical\n",
        "}\n",
        "\n",
        "enum Mode {\n",
        "    Off, # off\n",
        "    On, # on\n",
        "}\n",
        "\n",
        "role Reader {\n",
        "    verb read(abs reader: Self) -> Int; # bytes read\n",
        "}\n",
    );

    let formatted = format_with_comments(source);

    assert_eq!(formatted, source);
}

/// Unformatted code keeps every comment, and formatting the result again
/// changes nothing.
#[test]
fn keeps_comments_when_reformatting() {
    let source = concat!(
        "verb main() -> Int {\n",
        "  # misindented\n",
        "    erg total: Int = 1 +  2;   # spaced trailing\n",
        "    return total;\n",
        "}\n",
    );
    let expected = concat!(
        "verb main() -> Int {\n",
        "    # misindented\n",
        "    erg total: Int = 1 + 2; # spaced trailing\n",
        "    return total;\n",
        "}\n",
    );

    let formatted = format_with_comments(source);

    assert_eq!(formatted, expected);
    assert_eq!(format_with_comments(&formatted), formatted);
}

/// A `#` inside a string literal is text, not a comment.
#[test]
fn does_not_read_comments_inside_string_literals() {
    let source = "verb main() -> Int {\n    print(\"a # b\"); # real\n    return 0;\n}\n";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");

    let comments = source_comments(source, &tokens);

    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "# real");
    assert!(comments[0].trailing);
}

/// Prefix operators bind tighter than `as`, so formatting must keep an explicit grouping that
/// changes the meaning (`-(1 as u8)`) and stays stable on the unparenthesized forms.
#[test]
fn formatting_keeps_the_meaning_of_prefix_operators_and_casts() {
    let source = "verb main(erg x: i32, erg a: u8) { erg p = -(1 as u8); erg q = (-1) as i8; erg r = -128 as i8; erg s = -x as i64; erg t = a - 1 as u8; erg u = -(x as i64); }";
    let formatted = format_source(source);
    for expected in [
        "erg p = -(1 as u8);",
        "erg q = (-1) as i8;",
        "erg r = -128 as i8;",
        "erg s = -x as i64;",
        "erg t = a - 1 as u8;",
        "erg u = -(x as i64);",
    ] {
        assert!(formatted.contains(expected), "{expected}\n{formatted}");
    }
    assert_eq!(format_source(&formatted), formatted);
}
