use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

#[test]
fn resolves_generic_parameters_and_applied_types_in_declarations() {
    analyze_source(
        "struct Box[T] { item: T, } enum Option[T] { Some(T), None, } verb consume[T](erg item: Box[T]) -> Box[T] { loop { } }",
    )
        .expect("generic parameters and applications should resolve");
}

#[test]
fn accepts_region_with_fixed_size_elements() {
    analyze_source("struct Point { x: u32, y: u32, } verb inspect(abs values: Region[Point]) { }")
        .expect("Region should accept a fully sized struct element");
    analyze_source("verb inspect(abs values: Region[Array[u64, 4]]) { }")
        .expect("Region should accept a fully sized array element");
    analyze_source(
        "pack Frame { erg storage: Array[u8, 16]; layout little; fields { erg marker: u8 at 0; abs _reserved: u120 at 8 = 0; } } verb inspect(abs values: Region[Frame]) { }",
    )
    .expect("Region should accept a fully sized packed element");
    analyze_source("verb inspect(abs values: Region[u32]) { }")
        .expect("Region should accept a fixed-width primitive element");
}

#[test]
fn rejects_region_with_dynamic_or_unsized_elements() {
    for element in ["Buffer", "String", "Map", "Region[u32]"] {
        let source = format!("verb inspect(abs values: Region[{element}]) {{ }}");
        let error = analyze_source(&source).expect_err("invalid Region element must fail");
        assert!(matches!(error.kind, SemanticErrorKind::InvalidRegionElementType { .. }));
    }
}

#[test]
fn accepts_generic_region_declarations_for_fixed_size_specializations() {
    analyze_source("verb inspect[T](abs values: Region[T]) { }")
        .expect("generic Region declarations must defer element validation");
}

#[test]
fn rejects_region_arity_errors_before_element_validation() {
    for source in
        ["verb inspect(abs values: Region) { }", "verb inspect(abs values: Region[u32, u64]) { }"]
    {
        let error = analyze_source(source).expect_err("Region arity must be checked");
        assert!(matches!(
            error.kind,
            SemanticErrorKind::GenericArityMismatch { name, expected: 1, .. }
                if name == "Region"
        ));
    }
}

#[test]
fn resolves_generic_enum_payloads_and_verb_return_types() {
    analyze_source(
        "struct Box[T] { item: T, } enum Result[T, E] { Ok(T), Err(E), } verb wrap[T, E](erg item: T) -> Result[Box[T], E] { loop { } }",
    )
    .expect("generic payloads and return applications should resolve");
}

#[test]
fn rejects_too_few_and_too_many_type_arguments() {
    for source in [
        "struct Box[T] { item: T, } verb main(erg item: Box) { }",
        "struct Box[T] { item: T, } verb main(erg item: Box[Int, Bool]) { }",
    ] {
        let error = analyze_source(source).expect_err("invalid generic arity must fail");
        assert!(
            matches!(error.kind, SemanticErrorKind::GenericArityMismatch { name, .. } if name == "Box")
        );
    }
}

#[test]
fn accepts_usize_const_generic_arguments_and_rejects_invalid_values() {
    analyze_source(
        "struct Table[N: Usize] { cells: Array[Int, N], } verb main(erg table: Table[4]) { }",
    )
    .expect("positive Usize const arguments should resolve");

    for argument in ["0", "runtime_size"] {
        let source = format!(
            "struct Table[N: Usize] {{ cells: Array[Int, N], }} verb main(erg table: Table[{argument}]) {{ }}"
        );
        let error = analyze_source(&source).expect_err("invalid const arguments must fail");
        assert!(matches!(
            error.kind,
            SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, .. }
                if parameter == "N" && constraint == "Usize"
        ));
    }
}

#[test]
fn rejects_invalid_const_generic_aggregate_parameters() {
    for argument in ["0", "runtime_size"] {
        let source = format!(
            "struct Fabric[N: Usize] {{ cells: Array[Int, N], }} verb main(abs fabric: Fabric[{argument}]) {{ }}"
        );
        let error = analyze_source(&source).expect_err("invalid aggregate parameter must fail");
        assert!(matches!(
            error.kind,
            SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, .. }
                if parameter == "N" && constraint == "Usize"
        ));
    }
}

#[test]
fn resolves_const_generic_identifiers_in_generic_verb_expressions() {
    analyze_source(
        "verb capacity[N: Usize]() -> u32 { if 0u32 < (N as u32) { return N as u32; } return 0u32; } verb main() -> Int { return capacity[4]() as Int; }",
    )
    .expect("const generic identifiers and explicit verb arguments should resolve");
}

#[test]
fn rejects_invalid_explicit_const_generic_verb_arguments() {
    for argument in ["0", "runtime_size"] {
        let source = format!(
            "verb capacity[N: Usize]() -> u32 {{ return N as u32; }} verb main() -> Int {{ return capacity[{argument}]() as Int; }}"
        );
        let error = analyze_source(&source).expect_err("invalid const verb argument must fail");
        assert!(matches!(
            error.kind,
            SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, .. }
                if parameter == "N" && constraint == "Usize"
        ));
    }
}

#[test]
fn rejects_undeclared_generic_parameters_inside_a_declaration() {
    let error = analyze_source("verb wrap[T](erg item: U) { }")
        .expect_err("undeclared generic parameter must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UnknownTypeParameter { name } if name == "U"
    ));
}

#[test]
fn generic_parameter_scope_does_not_escape_its_verb() {
    let error = analyze_source("verb first[T](erg item: T) { } verb second(erg item: T) { }")
        .expect_err("generic parameters must not escape their declaration");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownType { name } if name == "T"));
}

#[test]
fn rejects_unknown_role_bounds() {
    let error = analyze_source("verb write[T: Writer](erg item: T) { }")
        .expect_err("unknown role bounds must fail");
    assert!(matches!(error.kind, SemanticErrorKind::UnknownRole { name } if name == "Writer"));
}

#[test]
fn rejects_applied_role_bounds() {
    let error = analyze_source("verb write[T: Writer[Int]](erg item: T) { }")
        .expect_err("role bounds must be simple role names");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GenericArityMismatch { name, expected: 0, found: 1 } if name == "Writer"
    ));
}

#[test]
fn accepts_multiple_symbolic_bounds() {
    analyze_source("role Writer { verb write(abs self: Self); } role Serializable { verb encode(abs self: Self); } verb write[T: Writer + Serializable](erg item: T) { }")
        .expect("declared role bounds should resolve");
}

#[test]
fn accepts_generic_role_bound_for_a_performed_type() {
    analyze_source("struct File { value: Int, } role Writer { verb write(abs self: Self); } perform Writer for File { verb write(abs self: File) { } } struct Box[T: Writer] { item: T, } verb main(erg item: Box[File]) { }")
        .expect("a performed type should satisfy a role bound");
}

#[test]
fn resolves_static_reader_method_calls_through_a_generic_bound() {
    analyze_source(
        "enum IoError { Failed, } struct Input { state: Int, } role Reader { verb read(abs self: Self, ins buffer: Buffer) -> Result[Int, IoError]; } perform Reader for Input { verb read(abs self: Input, ins buffer: Buffer) -> Result[Int, IoError] { return Result[Int, IoError].Ok(0); } } struct Adapter[Source: Reader] { erg source: Source, erg buffer: Buffer, } verb refill[Source: Reader](ins adapter: Adapter[Source]) -> Result[Int, IoError] { return read(self: abs adapter.source, buffer: ins adapter.buffer); }",
    )
    .expect("generic Reader calls should resolve to a static role contract");
}

#[test]
fn generic_role_bound_calls_preserve_effects() {
    let source = "struct Input { state: Int, } role Reader { meta effect(\"filesystem\") verb read(abs self: Self); } perform Reader for Input { meta effect(\"filesystem\") verb read(abs self: Input) { } } struct Adapter[Source: Reader] { erg source: Source, } verb refill[Source: Reader](ins adapter: Adapter[Source]) { read(self: abs adapter.source); }";
    let error = analyze_source(source).expect_err("generic callers must declare role effects");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::UndeclaredEffect { ref callee, effect }
            if callee == "read" && effect == actus::ast::Effect::Filesystem
    ));

    let declared = source.replace(
        "verb refill[Source: Reader]",
        "meta effect(\"filesystem\") verb refill[Source: Reader]",
    );
    analyze_source(&declared).expect("declared generic role effect should pass");
}

#[test]
fn rejects_non_reader_type_in_generic_stream_adapter() {
    let error = analyze_source(
        "struct Input { state: Int, } struct Other { state: Int, } role Reader { verb read(abs self: Self, ins buffer: Buffer); } struct Adapter[Source: Reader] { erg source: Source, erg buffer: Buffer, } verb main(erg adapter: Adapter[Other]) { }",
    )
    .expect_err("an adapter must reject a type without the required Reader performance");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument }
            if parameter == "Source" && constraint == "Reader" && argument == "Other"
    ));
}

#[test]
fn rejects_non_writer_type_in_generic_stream_adapter() {
    let error = analyze_source(
        "struct Output { state: Int, } struct Other { state: Int, } role Writer { verb write(abs self: Self, abs buffer: Buffer) -> Int; verb flush(abs self: Self) -> Int; } struct Adapter[Target: Writer] { erg target: Target, erg buffer: Buffer, } verb main(erg adapter: Adapter[Other]) { }",
    )
    .expect_err("an adapter must reject a type without the required Writer performance");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument }
            if parameter == "Target" && constraint == "Writer" && argument == "Other"
    ));
}

#[test]
fn rejects_generic_role_bound_without_a_performance() {
    let error = analyze_source("struct File { value: Int, } role Writer { verb write(abs self: Self); } struct Box[T: Writer] { item: T, } verb main(erg item: Box[File]) { }")
        .expect_err("a type without a performance must fail its role bound");
    assert!(
        matches!(error.kind, SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument } if parameter == "T" && constraint == "Writer" && argument == "File")
    );
}

#[test]
fn rejects_known_constraint_mismatch() {
    let error =
        analyze_source("struct Box[T: Numeric] { item: T, } verb main(erg item: Box[String]) { }")
            .expect_err("String must not satisfy Numeric");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument }
            if parameter == "T" && constraint == "Numeric" && argument == "String"
    ));
}

#[test]
fn discovers_sorted_concrete_generic_instances_with_canonical_keys() {
    let model = analyze_source(
        "struct Box[T] { item: T, } struct Pair[T] { item: T, } verb main(erg left: Pair[Box[Int]], erg right: Box[Int]) { }",
    )
    .expect("concrete generic applications should be accepted");
    let keys = model
        .generic_instances
        .iter()
        .map(|instance| instance.canonical_key.as_str())
        .collect::<Vec<_>>();
    assert_eq!(keys, ["Box[Int]", "Box[Int]", "Pair[Box[Int]]"]);
}

#[test]
fn rejects_different_generic_arguments_as_distinct_types() {
    let error = analyze_source(
        "struct Box[T] { item: T, } verb take(abs item: Box[Int]) { } verb main(abs value: Box[u32]) { take(item: abs value); }",
    )
    .expect_err("Box[Int] and Box[u32] must not unify");
    assert!(
        matches!(error.kind, SemanticErrorKind::TypeMismatch { callee, .. } if callee == "take")
    );
}

/// REQ-OWN-0028, REQ-TYPE-0003
#[test]
fn rejects_direct_recursive_generic_layouts() {
    let error = analyze_source("struct Node[T] { next: Node[T], }")
        .expect_err("recursive generic layouts require indirection");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RecursiveType { name } if name == "Node"
    ));
}

#[test]
fn rejects_surplus_explicit_type_arguments_on_a_generic_verb() {
    let error = analyze_source(
        "verb identity[T](dat item: T) -> T { return item; } verb main() -> Int { erg v: Int = 1; return identity[Int, Int](item: v); }",
    )
    .expect_err("a surplus type argument must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::GenericArityMismatch { name, expected: 1, found: 2 } if name == "identity"
    ));
}

#[test]
fn accepts_the_exact_explicit_type_argument_count_on_a_generic_verb() {
    analyze_source(
        "verb identity[T](dat item: T) -> T { return item; } verb main() -> Int { erg v: Int = 1; return identity[Int](item: v); }",
    )
    .expect("one type argument for one parameter should resolve");
}

#[test]
fn rejects_missing_explicit_type_arguments_on_a_two_parameter_generic_verb() {
    analyze_source(
        "verb pick[A, B](dat first: A, dat second: B) -> A { return first; } verb main() -> Int { erg v: Int = 1; erg w: Int = 2; return pick[Int](first: v, second: w); }",
    )
    .expect_err("a missing type argument must fail");
}

#[test]
fn rejects_surplus_type_arguments_on_a_generic_struct_and_enum() {
    for source in [
        "struct Box[T] { item: T, } verb main() -> Int { erg b: Box[Int, Int] = Box[Int] { item: 1, }; return 0; }",
        "enum Maybe[T] { Some(T), None, } verb main() -> Int { erg m: Maybe[Int, Int] = Maybe[Int].None; return 0; }",
    ] {
        let error = analyze_source(source).expect_err("surplus type argument must fail");
        assert!(matches!(error.kind, SemanticErrorKind::GenericArityMismatch { .. }), "{source}");
    }
}

const PULL: &str = "struct File { value: Int, } role Reader { verb read(abs self: Self) -> Int; } \
     perform Reader for File { verb read(abs self: File) -> Int { return self.value; } } \
     verb pull[T: Reader](abs source: T) -> Int { return read(self: abs source); } \
     verb count[T: Numeric](abs number: T) -> Int { return 1; } ";

fn constraint_mismatch(body: &str) -> Option<(String, String, String)> {
    match analyze_source(&format!("{PULL}{body}")).err()?.kind {
        SemanticErrorKind::GenericConstraintMismatch { parameter, constraint, argument } => {
            Some((parameter, constraint, argument))
        }
        other => panic!("{body}: {other:?}"),
    }
}

/// REQ-TYPE-0042
#[test]
fn a_type_that_an_argument_gives_performs_the_roles_of_the_bound() {
    let mismatch = |constraint: &str, argument: &str| {
        Some(("T".to_owned(), constraint.to_owned(), argument.to_owned()))
    };
    for (body, argument) in [
        ("verb main() -> Int { return pull(source: abs 7); }", "Int"),
        (
            "struct Other { value: Int, } verb main() -> Int { erg o = Other { value: 1, }; return pull(source: abs o); }",
            "Other",
        ),
        ("verb pass[U](abs source: U) -> Int { return pull(source: abs source); }", "U"),
        ("verb pass[U](abs source: U) -> Int { return pull[U](source: abs source); }", "U"),
        ("verb pass[U: Numeric](abs source: U) -> Int { return pull(source: abs source); }", "U"),
    ] {
        assert_eq!(constraint_mismatch(body), mismatch("Reader", argument), "{body}");
    }
    let text = "verb main() -> Int { erg text = \"a\"; return count(number: abs text); }";
    assert_eq!(constraint_mismatch(text), mismatch("Numeric", "String"));
    for body in [
        "verb main() -> Int { erg f = File { value: 1, }; return pull(source: abs f); }",
        "verb pass[U: Reader](abs source: U) -> Int { return pull(source: abs source) + pull[U](source: abs source); } verb main() -> Int { erg f = File { value: 1, }; return pass(source: abs f); }",
        "verb main() -> Int { return count(number: abs 7) + count[u8](number: abs 7u8) + count(number: abs 2.5); }",
    ] {
        assert_eq!(constraint_mismatch(body), None, "{body}");
    }
}

/// REQ-TYPE-0048
#[test]
fn a_call_gives_a_type_whose_size_the_verb_can_ask_for() {
    const VERBS: &str = "struct Row[X] { erg x: X, n: Int, } struct Plain { n: Int, u: u8, } \
        struct Named { erg b: Buffer, } enum E { A, B, } \
        verb size[T](abs t: T) -> Int { return size_of[T]() as Int; } \
        verb align[T](abs t: T) -> Int { return align_of[Row[T]]() as Int; } \
        verb through[U](abs u: U) -> Int { return size(t: abs u); } \
        verb row[U](abs u: Row[U]) -> Int { return size(t: abs u); } \
        verb other[T](abs t: T) -> Int { return 1; } ";
    let code = |body: &str| {
        let source = format!("{VERBS} verb main() {{ {body} }}");
        analyze_source(&source).err().map(|error| match error.kind {
            SemanticErrorKind::InvalidRegionElementType { element } => element,
            other => panic!("{body}: {other:?}"),
        })
    };
    for body in [
        "erg s = size_of[Int]() + size_of[Row[Int]]() + align_of[Plain]() + size_of[Array[Bool, 3]]();",
        "erg n = 3; erg s = size(t: abs n) + align(t: abs n) + through(u: abs n);",
        "erg r = Row[Plain] { x: Plain { n: 1, u: 1u8, }, n: 1, }; erg s = size(t: abs r) + row(u: abs r);",
        "erg b = Buffer[2]; erg s = other(t: abs b);",
    ] {
        assert_eq!(code(body), None, "{body}");
    }
    for (body, element) in [
        ("erg s = size_of[Buffer]();", "Buffer"),
        ("erg s = size_of[Row[Named]]();", "Row[Named]"),
        ("erg s = size_of[E]();", "E"),
        ("erg b = Buffer[2]; erg s = size(t: abs b);", "Buffer"),
        ("erg b = Buffer[2]; erg s = align(t: abs b);", "Row[Buffer]"),
        ("erg b = Named { b: Buffer[2], }; erg s = through(u: abs b);", "Named"),
        ("erg r = Row[Buffer] { x: Buffer[2], n: 1, }; erg s = row(u: abs r);", "Row[Buffer]"),
    ] {
        assert_eq!(code(body).as_deref(), Some(element), "{body}");
    }
}

/// The code and message of the one error of `source`.
fn fault(source: &str) -> (String, String) {
    let error = analyze_source(source).expect_err("the type must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// The fault of a program that writes `written` where a fixed size is needed.
fn sized_place_faults(written: &str) -> Vec<(String, String)> {
    const TYPES: &str = "struct Registers { status: u32, } struct Row[X] { erg x: X, n: Int, } ";
    [
        format!("verb main() {{ erg s = size_of[{written}](); }}"),
        format!("verb main() {{ erg s = align_of[{written}](); }}"),
        format!("verb inspect(abs values: Region[{written}]) {{ }} verb main() {{ }}"),
        format!("struct Holder {{ erg values: Region[{written}], }} verb main() {{ }}"),
        format!("verb main() {{ erg s = size_of[Row[Region[{written}]]](); }}"),
    ]
    .iter()
    .map(|place| fault(&format!("{TYPES}{place}")))
    .collect()
}

/// A type that is not well formed is reported with its own fault before its size is asked, for
/// a type of the language by every name. `Map[Int, Int]`, `Region`, `VolatileWriteAddress`,
/// `SerializationError[Int]`, `f64[Int]` and a volatile address of a target that is not
/// `meta volatile` are what release 0.8.0 reported this way; the names after them were `E1088`
/// there.
///
/// REQ-TYPE-0052
#[test]
fn a_type_that_is_not_well_formed_is_reported_before_its_size_is_asked() {
    let arity = |name: &str, expected: usize, found: usize| {
        let text = "wrong number of type arguments for";
        ("E1053".to_owned(), format!("{text} `{name}`: expected {expected}, found {found}"))
    };
    let target = |address: &str| {
        let text = format!("`Registers` cannot be the target of `{address}`");
        ("E1134".to_owned(), format!("{text}; declare it `meta volatile`"))
    };
    let capacity = "arena capacity `missing` must be a positive compile-time byte count";
    for (written, expected) in [
        ("Map[Int, Int]", arity("Map", 0, 2)),
        ("Region", arity("Region", 1, 0)),
        ("VolatileWriteAddress", arity("VolatileAddress", 1, 0)),
        ("SerializationError[Int]", arity("SerializationError", 0, 1)),
        ("f64[Int]", arity("f64", 0, 1)),
        ("VolatileAddress[Registers]", target("VolatileAddress")),
        ("VolatileWriteAddress[Registers]", target("VolatileWriteAddress")),
        ("Option", arity("Option", 1, 0)),
        ("Result[Int]", arity("Result", 2, 1)),
        ("Boxed", arity("Boxed", 1, 0)),
        ("Buffer[8]", arity("Buffer", 0, 1)),
        ("String[Int]", arity("String", 0, 1)),
        ("Arena", ("E1076".to_owned(), capacity.to_owned())),
        ("Box[Int]", ("E1023".to_owned(), "unknown type `Box`".to_owned())),
        ("Row[Map[Int, Int]]", arity("Map", 0, 2)),
        ("Missing", ("E1023".to_owned(), "unknown type `Missing`".to_owned())),
    ] {
        for found in sized_place_faults(written) {
            assert_eq!(found, expected, "{written}");
        }
    }
}

/// A written type is checked as a type, whole, before the size of any element in it is asked: a
/// region of an element without a fixed size that stands before a part that is not well formed
/// does not hide the fault of that part. With every part well formed, the region is `E1088`.
///
/// REQ-TYPE-0052, REQ-TYPE-0048
#[test]
fn a_fault_in_any_part_of_a_written_type_is_reported_before_the_size_of_a_region_in_it() {
    const TYPES: &str = "struct Registers { status: u32, } struct Pair[A, B] { erg a: A, erg b: B, } \
         verb take[T](abs count: Int) { } ";
    let arity = |name: &str, expected: usize, found: usize| {
        let text = "wrong number of type arguments for";
        ("E1053".to_owned(), format!("{text} `{name}`: expected {expected}, found {found}"))
    };
    let target =
        "`Registers` cannot be the target of `VolatileAddress`; declare it `meta volatile`";
    let unsized_buffer = "type `Buffer` has no fixed size, which `Region` and `size_of` need";
    for (written, expected) in [
        ("Pair[Region[Buffer], Map[Int, Int]]", arity("Map", 0, 2)),
        ("Result[Region[Buffer], Option]", arity("Option", 1, 0)),
        (
            "Pair[Region[Buffer], VolatileAddress[Registers]]",
            ("E1134".to_owned(), target.to_owned()),
        ),
        (
            "Region[Pair[Region[Buffer], Missing]]",
            ("E1023".to_owned(), "unknown type `Missing`".to_owned()),
        ),
        ("Boxed[Pair[Region[Buffer], Region]]", arity("Region", 1, 0)),
        ("Pair[Region[Buffer], Int]", ("E1088".to_owned(), unsized_buffer.to_owned())),
    ] {
        for place in [
            format!("verb main() {{ erg s = size_of[{written}](); }}"),
            format!("verb inspect(abs values: {written}) {{ }} verb main() {{ }}"),
            format!("struct Holder {{ erg values: {written}, }} verb main() {{ }}"),
            format!("verb main() {{ take[{written}](count: 0); }}"),
        ] {
            assert_eq!(fault(&format!("{TYPES}{place}")), expected, "{place}");
        }
    }
}

/// A well-formed type of the language whose size is not fixed is still `E1088`, and the fault
/// names the type.
///
/// REQ-TYPE-0048, REQ-TYPE-0052
#[test]
fn a_well_formed_type_without_a_fixed_size_is_still_reported_for_its_size() {
    for (written, named) in [
        ("Buffer", "Buffer"),
        ("String", "String"),
        ("Map", "Map"),
        ("Region[u32]", "Region[u32]"),
        ("Option[Int]", "Option[Int]"),
        ("Result[Int, Bool]", "Result[Int,Bool]"),
        ("Arena[64]", "Arena[64]"),
        ("Boxed[Registers]", "Boxed[Registers]"),
        ("SerializationError", "SerializationError"),
        ("Void", "Void"),
    ] {
        let message =
            format!("type `{named}` has no fixed size, which `Region` and `size_of` need");
        for found in sized_place_faults(written).into_iter().take(4) {
            assert_eq!(found, ("E1088".to_owned(), message.clone()), "{written}");
        }
    }
}

/// A dynamic object is of no type that performs the role.
/// REQ-TYPE-0042
#[test]
fn a_dynamic_object_is_named_as_one() {
    let body = "verb pass(abs source: dynamic Reader) -> Int { return pull(source: abs source); }";
    let found = constraint_mismatch(body).map(|(_, constraint, argument)| (constraint, argument));
    assert_eq!(found, Some(("Reader".to_owned(), "dynamic Reader".to_owned())));
}
