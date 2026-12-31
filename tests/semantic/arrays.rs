use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ArrayCopyError, SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

/// REQ-TYPE-0004
#[test]
fn accepts_array_reads_and_in_place_writes() {
    analyze_source(
        "verb read(abs values: Array[Int, 4], abs index: Int) -> Int { return values[index]; }",
    )
    .expect("dynamic array reads should be semantically valid");
    analyze_source("verb write(erg values: Array[Int, 4]) { values[3] = 7; }")
        .expect("in-place array writes should be semantically valid");
}

/// REQ-TYPE-0004, REQ-TYPE-0005
#[test]
fn accepts_direct_and_computed_fixed_slot_reads_with_the_same_element_contract() {
    analyze_source(
        "verb read(abs values: Array[u32, 4], abs index: u32) -> u32 { erg direct: u32 = values[1]; erg computed: u32 = values[index]; return direct + computed; }",
    )
    .expect("direct and computed fixed-slot reads should preserve element type and capacity");
}

#[test]
fn accepts_nested_array_struct_place_assignment() {
    analyze_source(
        "struct Point { x: Int, y: Int, } verb write(erg points: Array[Point, 2]) { points[1].x = 7; points[1].x += 1; }",
    )
    .expect("nested array struct places should remain writable");
}

#[test]
fn preserves_fixed_width_types_through_case_and_if_indexed_writes() {
    analyze_source(
        "verb write(erg values: Array[u32, 2], abs selected: u32, abs enabled: Bool) { values[0] = case enabled { true => selected, _ => 0u32, }; values[1] = if enabled { selected } else { 0u32 }; }",
    )
    .expect("nested case and if expressions must preserve their fixed-width result type");
}

#[test]
fn preserves_nested_array_types_through_call_results() {
    let source = r#"
        open verb make() -> Array[u8, 64] {
            return Array[u8, 64]();
        }

        open verb main() -> Void {
            erg values: Array[Array[u8, 64], 2] = Array[Array[u8, 64], 2]();
            values[0] = make();
        }
    "#;
    analyze_source(source).expect("nested array call result should retain its full type");
}

#[test]
fn preserves_pattern_payload_types_through_case_results() {
    let source = r#"
        open verb select() -> u32 {
            erg candidate: Option[u32] = Option[u32].Some(7u32);
            erg selected: u32 = case dat candidate {
                Option.Some(value) => value,
                Option.None => 0u32,
            };
            return selected;
        }
    "#;
    analyze_source(source).expect("case payload should retain its declared primitive type");
}

/// REQ-VIEW-0036, REQ-OWN-0058, REQ-VIEW-0081
#[test]
fn rejects_nested_mutation_through_an_abs_array_place() {
    let error = analyze_source(
        "struct Point { x: Int, } verb write(abs points: Array[Point, 2]) { points[1].x = 7; }",
    )
    .expect_err("nested places must preserve the array owner's read-only role");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidFieldAssignmentTarget { field } if field == "x"
    ));
}

#[test]
fn accepts_dynamic_buffer_reads_as_u8() {
    analyze_source("verb read(abs bytes: Buffer, abs index: Int) -> u8 { return bytes[index]; }")
        .expect("buffer indexing should produce a u8 view");
}

#[test]
fn rejects_non_integer_buffer_indices() {
    let error = analyze_source(
        "verb main(abs bytes: Buffer, abs flag: Bool) { println(int: bytes[flag]); }",
    )
    .expect_err("boolean buffer indices must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidIndexType { found } if found == "Bool"));
}

#[test]
fn rejects_invalid_array_capacity() {
    let error = analyze_source("verb main(abs values: Array[Int, 0]) { }")
        .expect_err("zero-sized arrays must be rejected");
    assert!(
        matches!(error.kind, SemanticErrorKind::InvalidArrayCapacity { capacity } if capacity == "0")
    );
}

#[test]
fn rejects_negative_array_capacity_during_parsing() {
    let (tokens, errors) = scan("verb main(abs values: Array[Int, -1]) { }");
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    assert!(parse(tokens).is_err(), "negative array capacities must be rejected");
}

#[test]
fn rejects_array_capacity_that_exceeds_native_extent() {
    let error = analyze_source("verb main(abs values: Array[Int, 4294967296]) { }")
        .expect_err("array capacities outside the native extent must be rejected");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidArrayCapacity { capacity } if capacity == "4294967296"
    ));
}

/// The message says what is wrong with the number: 0 is not positive, and a larger number than an
/// array has elements is above the limit, whatever writes it.
/// REQ-TYPE-0083
#[test]
fn a_capacity_above_the_limit_is_named_with_the_limit() {
    for (declarations, capacity, fault) in [
        ("", "0", "must be a positive compile-time integer"),
        ("", "4294967296", "is above the limit: an array holds 4294967295 elements or fewer"),
        (
            "",
            "18446744073709551615",
            "is above the limit: an array holds 4294967295 elements or fewer",
        ),
        (
            "",
            "18446744073709551616",
            "is above the limit: an array holds 4294967295 elements or fewer",
        ),
        (
            "const MANY: Usize = 4294967297; ",
            "MANY",
            "is above the limit: an array holds 4294967295 elements or fewer",
        ),
    ] {
        let source = format!("{declarations}verb main(abs values: Array[Int, {capacity}]) {{ }}");
        let error = analyze_source(&source).expect_err("no array has the capacity");
        let message = semantic_diagnostic(&error).message().to_owned();
        assert!(message.starts_with("array capacity `") && message.ends_with(fault), "{message}");
    }
}

#[test]
fn rejects_non_const_generic_array_capacity() {
    let error = analyze_source(
        "struct Table[N: Reader] { cells: Array[Int, N], } role Reader { verb read(); } verb main() { }",
    )
    .expect_err("role type parameters must not be used as array capacities");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidArrayCapacity { capacity } if capacity == "N"
    ));
}

#[test]
fn accepts_named_usize_constant_array_capacity() {
    analyze_source(
        "const CAPACITY: Usize = 4u64 as Usize; struct Storage { values: Array[Int, CAPACITY], } verb main() { }",
    )
    .expect("named Usize constants should resolve as array capacities");
}

#[test]
fn accepts_named_array_capacity_in_struct_literals() {
    analyze_source(
        "const CAPACITY: Usize = 4u64 as Usize; struct Storage { values: Array[Int, CAPACITY], } verb main() { erg values: Array[Int, CAPACITY] = Array[Int, CAPACITY](); erg storage: Storage = Storage { values: values, }; }",
    )
    .expect("struct fields should use the normalized named capacity");
}

/// REQ-TYPE-0006
#[test]
fn rejects_constant_array_index_out_of_bounds() {
    let error = analyze_source("verb main(abs values: Array[Int, 4]) { println(int: values[4]); }")
        .expect_err("a constant index at capacity must be rejected");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::IndexOutOfBounds { index, capacity }
            if index == "4" && capacity == "4"
    ));
}

#[test]
fn rejects_non_integer_and_non_array_indices() {
    let error = analyze_source(
        "verb main(abs values: Array[Int, 4], abs flag: Bool) { println(int: values[flag]); }",
    )
    .expect_err("boolean indices must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidIndexType { found } if found == "Bool"));

    let error = analyze_source("verb main() { erg number = 1; println(int: number[0]); }")
        .expect_err("scalar values must not be indexable");
    assert!(
        matches!(error.kind, SemanticErrorKind::NonIndexableTarget { found } if found == "Int")
    );
}

#[test]
fn rejects_indexed_element_type_mismatch() {
    let error = analyze_source("verb main(erg values: Array[Int, 4]) { values[0] = \"text\"; }")
        .expect_err("indexed writes must match the element type");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::IndexedElementTypeMismatch { expected, found }
            if expected == "Int" && found == "String"
    ));
}

#[test]
fn rejects_returning_an_arena_derived_indexed_element() {
    let error = analyze_source(
        "struct Point { x: Int, } verb leak() -> Point { erg arena: Arena[128] = Arena[128](); erg points: Array[Point, 2] = place(arena: ins arena, value: Array[Point, 2]()); return points[0]; }",
    )
    .expect_err("arena-derived indexed values must not escape their arena");
    assert!(matches!(error.kind, SemanticErrorKind::ArenaReferenceEscape { .. }));
}

/// REQ-OWN-0057
#[test]
fn a_dat_argument_moves_the_whole_array_out_of_the_caller() {
    let verbs = "verb take(dat xs: Array[Buffer, 2]) { drop(xs); } \
                 verb take_ints(dat xs: Array[Int, 2]) -> Int { return xs[0]; } ";
    let model = analyze_source(&format!(
        "{verbs}verb main() {{ erg xs: Array[Buffer, 2] = Array[Buffer, 2](); take(xs: dat xs); }}"
    ))
    .expect("an array can be handed over");
    let caller = model
        .bindings
        .iter()
        .position(|binding| binding.name == "xs" && binding.role == actus::ast::Role::Erg)
        .expect("the caller's array");
    assert_eq!(model.bindings[caller].ownership, actus::semantic::OwnershipState::Moved);
    assert!(
        model.cleanup_plans.iter().flat_map(|plan| &plan.actions).all(|action| !matches!(
            action,
            actus::semantic::CleanupAction::DropBinding { binding_index } if *binding_index == caller
        )),
        "the caller no longer releases the array"
    );
    let buffers = "erg xs: Array[Buffer, 2] = Array[Buffer, 2](); take(xs: dat xs);";
    let ints = "erg xs: Array[Int, 2] = Array[Int, 2](); erg first: Int = take_ints(xs: dat xs);";
    for (label, handed_over, after) in [
        ("read an element", buffers, "erg n: Int = buffer_length(buffer: abs xs[0]);"),
        ("drop the array", buffers, "drop(xs);"),
        ("hand it over again", buffers, "take(xs: dat xs);"),
        ("read a scalar element", ints, "erg n: Int = xs[1];"),
    ] {
        let error = analyze_source(&format!("{verbs}verb main() {{ {handed_over} {after} }}"))
            .expect_err(label);
        let moved = match &error.kind {
            SemanticErrorKind::UseAfterMove { name } => Some(name.as_str()),
            SemanticErrorKind::ArrayCopy(copy) => match &**copy {
                ArrayCopyError::UseAfterMove { name, .. } => Some(name.as_str()),
                ArrayCopyError::Elements { .. } => None,
            },
            _ => None,
        };
        assert_eq!(moved, Some("xs"), "{label}: {error:?}");
    }
}
