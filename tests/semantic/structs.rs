use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

/// REQ-OWN-0005, REQ-OWN-0021
#[test]
fn validates_mutable_struct_field_assignment() {
    analyze_source(
        "struct Point { x: Int, } verb main() { erg point = Point { x: 1, }; point.x = 2; }",
    )
    .expect("erg struct fields should be assignable");

    let error = analyze_source(
        "struct Point { x: Int, } verb broken() { erg source = Point { x: 1, }; abs point = ref source; point.x = 2; }",
    )
    .expect_err("abs struct bindings must not be assigned");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidFieldAssignmentTarget { field } if field == "x"
    ));
}

/// REQ-VIEW-0002, REQ-VIEW-0010
#[test]
fn rejects_mutation_through_abs_struct_fields() {
    let direct = analyze_source(
        "struct Inner { value: Int, } struct Holder { abs view: Inner, } verb main() { erg holder = Holder { view: Inner { value: 1, }, }; holder.view = Inner { value: 2, }; }",
    )
    .expect_err("an abs field itself must remain read-only");
    assert!(matches!(
        direct.kind,
        SemanticErrorKind::FrozenStructField { struct_name, field }
            if struct_name == "Holder" && field == "view"
    ));

    let nested = analyze_source(
        "struct Inner { value: Int, } struct Holder { abs view: Inner, } verb main() { erg holder = Holder { view: Inner { value: 1, }, }; holder.view.value = 2; }",
    )
    .expect_err("nested mutation through an abs field must remain read-only");
    assert!(matches!(
        nested.kind,
        SemanticErrorKind::FrozenStructField { struct_name, field }
            if struct_name == "Holder" && field == "view"
    ));
}

/// REQ-OWN-0026
#[test]
fn rejects_assignment_between_inferred_struct_types() {
    let error = analyze_source(
        "struct Left { value: Int, } struct Right { value: Int, } verb main() { erg left = Left { value: 1, }; erg right = Right { value: 2, }; left = right; }",
    )
    .expect_err("inferred struct assignments must preserve the concrete type");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::BindingTypeMismatch { expected, found, .. }
            if expected == "Left" && found == "Right"
    ));
}

/// REQ-OWN-0026
#[test]
fn transfers_ownership_for_compatible_whole_struct_assignment() {
    let model = analyze_source(
        "struct Point { value: Int, } verb main() { erg destination = Point { value: 0, }; erg source = Point { value: 7, }; destination = source; inspect(source.value); }",
    )
    .expect_err("the source aggregate must be moved by whole-struct assignment");
    assert!(matches!(
        model.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "source"
    ));
}

#[test]
fn rejects_aggregate_self_assignment() {
    let error = analyze_source(
        "struct Point { value: Int, } verb main() { erg point = Point { value: 1, }; point = point; }",
    )
    .expect_err("self-assignment would invalidate and overwrite the same owner");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::SelfAssignment { name } if name == "point"
    ));
}

#[test]
fn registers_structs_and_validates_owned_literals() {
    let model = analyze_source(
        "struct Point { x: Int, y: Int, } verb main() { erg point = Point { x: 1, y: 2, }; point.x; }",
    )
    .expect("valid struct declaration and literal should pass");

    assert_eq!(model.bindings.len(), 1);
}

#[test]
fn rejects_duplicate_struct_names_and_fields() {
    let duplicate_struct = analyze_source("struct Point { x: Int, } struct Point { y: Int, }")
        .expect_err("duplicate struct names must fail");
    assert!(matches!(
        duplicate_struct.kind,
        SemanticErrorKind::DuplicateStructName { name } if name == "Point"
    ));

    let duplicate_field = analyze_source("struct Point { x: Int, x: Int, }")
        .expect_err("duplicate struct fields must fail");
    assert!(matches!(
        duplicate_field.kind,
        SemanticErrorKind::DuplicateStructField { struct_name, field }
            if struct_name == "Point" && field == "x"
    ));
}

/// A second declaration is a second struct, also when it writes the same fields, and it is the
/// fault; so are a third one, a struct without fields and an open one.
///
/// REQ-TYPE-0099
/// GitHub issue #404
#[test]
fn an_equal_second_declaration_of_a_struct_is_rejected() {
    for declaration in [
        "struct Page { n: Int, }",
        "struct Page { erg text: Buffer, n: Int, }",
        "struct Page[T] { value: T, }",
        "open struct Page { n: Int, }",
        "meta copy struct Page { n: Int, }",
    ] {
        for repeated in [1, 2] {
            let source =
                format!("{declaration} {} verb main() {{ }}", declaration.repeat(repeated));
            let error = analyze_source(&source).expect_err("a struct is declared once");
            let duplicate = SemanticErrorKind::DuplicateStructName { name: "Page".to_owned() };
            assert_eq!(error.kind, duplicate, "{source}");
            assert!(error.span.start >= declaration.len(), "the second declaration: {source}");
        }
        analyze_source(&format!("{declaration} verb main() {{ }}")).expect("one declaration");
    }
}

/// GitHub issue #352: the two declarations were accepted, and every use of the name meant one of
/// them.
/// REQ-TYPE-0080
#[test]
fn two_types_of_a_different_kind_do_not_have_one_name() {
    let pack = "pack Mark { erg storage: u8; layout little; fields { erg on: u8 at 0; } }";
    let types = [
        ("a struct", "struct Mark { n: Int, }"),
        ("an enum", "enum Mark { On, Off, }"),
        ("a pack", pack),
    ];
    for (first_kind, first) in types {
        for (second_kind, second) in types.into_iter().filter(|(kind, _)| *kind != first_kind) {
            let error = analyze_source(&format!("{first} {second} verb main() {{ }}"))
                .expect_err("two types of one name must fail");
            let kinds = [first_kind, second_kind];
            assert_eq!(error.kind, SemanticErrorKind::TypesOfOneName("Mark".to_owned(), kinds));
            assert_eq!(error.span.start, first.len() + 1, "the second declaration is the fault");
        }
    }

    let renamed = pack.replace("Mark", "Bits");
    analyze_source(&format!(
        "struct Mark {{ n: Int, }} enum Sign {{ On, Off, }} {renamed} verb main() {{ }}"
    ))
    .expect("three types with three names should be accepted");
}

/// REQ-TYPE-0099
/// GitHub issue #404
#[test]
fn rejects_identical_struct_definitions_of_one_file() {
    let error = analyze_source("struct Point { x: Int, } struct Point { x: Int, }")
        .expect_err("the second of two identical struct definitions is a second declaration");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::DuplicateStructName { name } if name == "Point"
    ));
}

/// REQ-VIEW-0028
#[test]
fn rejects_persistent_instrumental_struct_fields() {
    let error = analyze_source("struct Session { ins scratch: Buffer, }")
        .expect_err("ins fields cannot outlive their call scope");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidStructFieldRole { struct_name, field, role }
            if struct_name == "Session" && field == "scratch" && role == "ins"
    ));
}

#[test]
fn validates_struct_field_types_and_known_field_types() {
    let unknown_type =
        analyze_source("struct Point { x: Missing, }").expect_err("unknown field types must fail");
    assert!(matches!(
        unknown_type.kind,
        SemanticErrorKind::UnknownType { name } if name == "Missing"
    ));

    let mismatch = analyze_source(
        "struct Point { x: Int, } verb main() { erg point = Point { x: \"wrong\", }; }",
    )
    .expect_err("field type mismatches must fail");
    assert!(matches!(
        mismatch.kind,
        SemanticErrorKind::StructFieldTypeMismatch { struct_name, field, expected, found }
            if struct_name == "Point" && field == "x" && expected == "Int" && found == "String"
    ));
}

#[test]
fn accepts_typed_constants_in_primitive_struct_fields() {
    analyze_source(
        "const DISABLED: Int = 0; struct Options { read: Int, } verb main() { erg options = Options { read: DISABLED, }; }",
    )
    .expect("typed constants should match primitive struct fields");
}

#[test]
fn rejects_missing_unknown_and_invalid_field_access() {
    let missing = analyze_source(
        "struct Point { x: Int, y: Int, } verb main() { erg point = Point { x: 1, }; }",
    )
    .expect_err("missing fields must fail");
    assert!(matches!(
        missing.kind,
        SemanticErrorKind::MissingStructField { struct_name, field }
            if struct_name == "Point" && field == "y"
    ));

    let unknown = analyze_source(
        "struct Point { x: Int, } verb main() { erg point = Point { x: 1, z: 2, }; }",
    )
    .expect_err("unknown initialized fields must fail");
    assert!(matches!(
        unknown.kind,
        SemanticErrorKind::UnknownStructField { struct_name, field }
            if struct_name == "Point" && field == "z"
    ));

    let access = analyze_source(
        "struct Point { x: Int, } verb main() { erg point = Point { x: 1, }; inspect(point.y); }",
    )
    .expect_err("unknown accessed fields must fail");
    assert!(matches!(
        access.kind,
        SemanticErrorKind::UnknownStructField { struct_name, field }
            if struct_name == "Point" && field == "y"
    ));
}

/// REQ-OWN-0006, REQ-OWN-0019, REQ-OWN-0025
#[test]
fn rejects_whole_struct_use_after_dat_transfer() {
    let error = analyze_source(
        "struct Point { x: Int, } verb consume(dat point: Point) { } verb broken() { erg point = Point { x: 1, }; consume(point: dat point); inspect(point.x); }",
    )
    .expect_err("moved structs must not be reused");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "point"
    ));
}

#[test]
fn rejects_partial_struct_use_after_field_move() {
    let error = analyze_source(
        "struct Holder { erg payload: Buffer, value: Int, } verb consume(dat payload: Buffer) { drop(payload); } verb broken() { erg holder = Holder { payload: Buffer[4], value: 1, }; consume(payload: dat holder.payload); inspect(holder.payload); }",
    )
    .expect_err("partially moved structs must not be reused");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "holder"
    ));
}

/// REQ-OWN-0008
#[test]
fn tracks_nested_partial_moves_as_paths_for_lifo_cleanup() {
    let model = analyze_source(
        "struct Inner { erg first: Buffer, erg second: Buffer, } struct Outer { erg inner: Inner, } verb consume(dat item: Buffer) { drop(item); } verb main() { erg outer = Outer { inner: Inner { first: Buffer[1], second: Buffer[2], }, }; consume(item: dat outer.inner.first); consume(item: dat outer.inner.second); }",
    )
    .expect("nested field moves should remain valid and deterministic");

    let outer = model
        .bindings
        .iter()
        .find(|binding| binding.name == "outer")
        .expect("outer binding should exist");
    assert!(matches!(
        &outer.ownership,
        actus::semantic::OwnershipState::PartiallyMoved { fields }
            if fields == &["inner.first".to_owned(), "inner.second".to_owned()]
    ));

    let native_plans = actus::codegen::lower_cleanup_plans(&model);
    let partial_drop = native_plans
        .iter()
        .flat_map(|plan| plan.instructions.iter())
        .find_map(|instruction| match instruction {
            actus::codegen::LoweredCleanupInstruction::DropBindingFields {
                moved_fields, ..
            } => Some(moved_fields),
            _ => None,
        })
        .expect("nested partial moves should reach native cleanup");
    assert_eq!(partial_drop, &["inner.first", "inner.second"]);
}

/// REQ-OWN-0009
#[test]
fn rejects_nested_move_that_overlaps_an_existing_partial_move() {
    let error = analyze_source(
        "struct Inner { erg first: Buffer, } struct Outer { erg inner: Inner, } verb consume(dat item: Inner) { } verb consume_buffer(dat item: Buffer) { drop(item); } verb main() { erg outer = Outer { inner: Inner { first: Buffer[1], }, }; consume(item: dat outer.inner); consume_buffer(item: outer.inner.first); }",
    )
    .expect_err("a nested field cannot be moved after its parent was moved");

    assert!(matches!(
        error.kind,
        SemanticErrorKind::UseAfterMove { name } if name == "outer"
    ));
}

/// REQ-VIEW-0001, REQ-VIEW-0004, REQ-VIEW-0010, REQ-OWN-0021
#[test]
fn freezes_struct_owner_for_field_borrow_and_restores_it() {
    let model = analyze_source(
        "struct Holder { payload: Buffer, value: Int, } verb main() { erg holder = Holder { payload: Buffer[4], value: 1, }; { abs view = ref holder.payload; view; } holder.value = 2; }",
    )
    .expect("field borrow should end with its lexical scope");
    assert_eq!(model.borrows[0].field.as_deref(), Some("payload"));

    let error = analyze_source(
        "struct Holder { payload: Buffer, value: Int, } verb broken() { erg holder = Holder { payload: Buffer[4], value: 1, }; { abs view = ref holder.payload; holder.value = 2; } }",
    )
    .expect_err("a frozen struct must reject field mutation");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::FieldBorrowConflict { owner, field, .. }
            if owner == "holder" && field == "value"
    ));
}

/// REQ-VIEW-0010, REQ-OWN-0023
#[test]
fn rejects_dat_move_of_a_frozen_struct_field() {
    let error = analyze_source(
        "struct Holder { erg payload: Buffer, value: Int, } verb consume(dat payload: Buffer) { drop(payload); } verb broken() { erg holder = Holder { payload: Buffer[4], value: 1, }; { abs view = ref holder.value; consume(payload: holder.payload); } }",
    )
    .expect_err("a frozen field owner must reject dat transfer");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::FieldBorrowConflict { owner, field, .. }
            if owner == "holder" && field == "payload"
    ));
}

#[test]
fn validates_method_receiver_roles_and_types() {
    analyze_source(
        "struct Point { x: Int, } verb read(abs self: Point) -> Int { return self.x; } verb main() -> Int { erg source = Point { x: 7, }; abs point = ref source; return read(self: abs point); }",
    )
    .expect("an abs struct receiver should be valid");

    let error = analyze_source(
        "struct Point { x: Int, } verb read(erg self: Point) -> Int { return self.x; } verb main() -> Int { abs point = ref Point { x: 7, }; return read(self: erg point); }",
    )
    .expect_err("an erg receiver must not be called through an abs binding");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidArgumentRole { .. }));
}

#[test]
fn resolves_owned_dat_method_receivers_and_moves_the_receiver() {
    let model = analyze_source(
        "struct File { value: Int, } verb consume(dat self: File) { } verb main() { erg file = File { value: 1, }; consume(self: dat file); }",
    )
    .expect("dat method receivers should resolve");
    assert!(matches!(
        model
            .bindings
            .iter()
            .find(|binding| binding.name == "file")
            .map(|binding| &binding.ownership),
        Some(actus::semantic::OwnershipState::Moved)
    ));
}

/// REQ-VIEW-0067
#[test]
fn rejects_abs_receiver_for_dat_method() {
    let error = analyze_source(
        "struct File { value: Int, } verb consume(dat self: File) { } verb main() { erg source = File { value: 1, }; abs file = ref source; consume(self: dat file); }",
    )
    .expect_err("a dat method must not consume an abs receiver");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidDatArgument { .. }));
}

#[test]
fn rejects_invalid_method_receivers() {
    let error = analyze_source(
        "verb read(abs self: Int) -> Int { return 1; } verb main() -> Int { return 1; }",
    )
    .expect_err("scalar types are not valid method receiver types");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::InvalidReceiver { method } if method == "read"
    ));
}
