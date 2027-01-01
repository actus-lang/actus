//! A participant writes its role at every call, and a value does not
//! (ADR-0151). A participant is a binding, or a field or element place of one,
//! whose type is not a scalar: the action can observe it, lend it or take it,
//! so the call names which. A scalar is a value (ADR-0126): a call reads it
//! and leaves the caller's binding as it was, so it needs no role. These tests
//! check one rule each through the analyzer.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    ArgumentRoleSource, SemanticError, SemanticErrorKind, SemanticModel, analyze,
};

const PRELUDE: &str = "struct Packet { size: Int, } \
verb observe_int(abs value: Int) -> Int { return 0; } \
verb own_int(erg value: Int) -> Int { return 0; } \
verb take_int(dat value: Int) -> Int { return 0; } \
verb bump(ins value: Int) { value += 1; } \
verb observe_buffer(abs bytes: Buffer) -> Int { return 0; } \
verb observe_packet(abs packet: Packet) -> Int { return 0; } \
verb observe_text(abs text: String) -> Int { return 0; } \
verb own_text(erg text: String) -> Int { return 0; } \
verb take_text(dat text: String) -> Int { return 0; } \
verb observe_any[T](abs item: T) -> Int { return 0; } \
unsafe extern \"C\" verb inspect(abs view: Buffer); \
verb make() -> Int { return 4; } ";

fn analyze_source(source: &str) -> Result<SemanticModel, SemanticError> {
    let source = format!("{PRELUDE}{source}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

fn analyze_main(body: &str) -> Result<SemanticModel, SemanticError> {
    analyze_source(&format!("verb main() {{ {body} }}"))
}

fn accepted(body: &str) {
    if let Err(error) = analyze_main(body) {
        panic!("`{body}` must be accepted, found {:?}", error.kind);
    }
}

fn rejected_role(body: &str, callee: &str, parameter: &str) {
    rejected_role_in(&format!("verb main() {{ {body} }}"), callee, parameter);
}

fn rejected_role_in(source: &str, callee: &str, parameter: &str) {
    let error = analyze_source(source).expect_err(&format!("`{source}` must be rejected"));
    assert!(
        matches!(
            &error.kind,
            SemanticErrorKind::InvalidArgumentRole { callee: found, parameter: name, .. }
                if found == callee && name == parameter
        ),
        "`{source}`: expected E1016 for `{parameter}` of `{callee}`, found {:?}",
        error.kind
    );
}

/// REQ-OWN-0089
#[test]
fn a_participant_given_to_an_abs_parameter_writes_its_role() {
    let setup = "erg data: Buffer = Buffer[4];";
    rejected_role(&format!("{setup} observe_buffer(bytes: data);"), "observe_buffer", "bytes");
    accepted(&format!("{setup} observe_buffer(bytes: abs data);"));
}

/// REQ-OWN-0089
#[test]
fn an_element_place_of_a_participant_writes_its_role() {
    let setup = "erg packets: Array[Packet, 2] = Array[Packet, 2](); \
                 packets[0] = Packet { size: 1, }; packets[1] = Packet { size: 2, };";
    rejected_role(
        &format!("{setup} observe_packet(packet: packets[0]);"),
        "observe_packet",
        "packet",
    );
    accepted(&format!("{setup} observe_packet(packet: abs packets[0]);"));
}

/// REQ-OWN-0089, REQ-VIEW-0083
#[test]
fn a_view_of_a_participant_passed_on_writes_its_role() {
    rejected_role_in(
        "verb relay(abs data: Buffer) -> Int { return observe_buffer(bytes: data); }",
        "observe_buffer",
        "bytes",
    );
    rejected_role_in("verb relay(abs data: Buffer) { inspect(data); }", "inspect", "view");
    analyze_source(
        "verb relay(abs data: Buffer) -> Int { return observe_buffer(bytes: abs data); }",
    )
    .expect("a view passed on with its role is accepted");
}

/// REQ-VIEW-0083
#[test]
fn only_a_view_of_a_scalar_is_inferred() {
    let model =
        analyze_source("verb relay(abs value: Int) -> Int { return observe_int(value: value); }")
            .expect("a scalar view is a value");
    let fact = model.argument_roles.last().expect("call role fact");
    assert_eq!(fact.source, ArgumentRoleSource::Inferred);
}

/// REQ-OWN-0090
#[test]
fn a_buffer_given_to_an_intrinsic_writes_its_role() {
    let setup = "erg data: Buffer = Buffer[8];";
    for (call, callee, parameter) in [
        ("erg n = buffer_length(buffer: data);", "buffer_length", "buffer"),
        ("erg n = crc32(buffer: data, start: 0, end: 4);", "crc32", "buffer"),
        (
            "erg n = crc32_matches(buffer: data, start: 0, end: 4, expected: 0);",
            "crc32_matches",
            "buffer",
        ),
        ("append(handle: data, byte: 1u8);", "append", "handle"),
        ("append(data, 1u8);", "append", "handle"),
    ] {
        rejected_role(&format!("{setup} {call}"), callee, parameter);
    }
    accepted(&format!(
        "{setup} erg n = buffer_length(buffer: abs data); erg c = crc32(buffer: abs data, start: 0, end: 4); \
         append(handle: ins data, byte: 1u8); append(ins data, 2u8);"
    ));
}

/// REQ-OWN-0090
#[test]
fn a_buffer_binding_written_by_a_console_call_writes_its_role() {
    let setup = "erg text: String = \"t\"; erg data: Buffer = Buffer[1];";
    for (call, callee, parameter) in [
        ("print(buffer: data);", "print", "buffer"),
        ("eprint(buffer: data);", "eprint", "buffer"),
        ("println(value: data);", "println", "value"),
    ] {
        rejected_role(&format!("{setup} {call}"), callee, parameter);
    }
    accepted(&format!(
        "{setup} println(string: abs text); print(buffer: abs data); println(string: \"lit\"); \
         println(format: abs text, int: 1); println(string: text); eprintln(string: text); \
         println(value: text); println(format: text, int: 1);"
    ));
}

/// REQ-OWN-0090
#[test]
fn an_error_of_the_participant_itself_comes_before_its_missing_role() {
    let error = analyze_main("erg data: Buffer = Buffer[4]; drop(data); append(data, 1u8);")
        .expect_err("the buffer is dropped");
    assert!(matches!(error.kind, SemanticErrorKind::UseAfterDrop { .. }), "{:?}", error.kind);
}

/// REQ-OWN-0091
#[test]
fn the_type_of_the_argument_decides_for_a_generic_parameter() {
    accepted("erg n = 3; erg a = observe_any[Int](item: n); erg b = observe_any[Int](item: 4);");
    rejected_role(
        "erg data: Buffer = Buffer[1]; erg a = observe_any[Buffer](item: data);",
        "observe_any",
        "item",
    );
    rejected_role_in(
        "verb relay[T](abs item: T) -> Int { return observe_any[T](item: item); }",
        "observe_any",
        "item",
    );
    analyze_source("verb relay[T](abs item: T) -> Int { return observe_any[T](item: abs item); }")
        .expect("a value of a type parameter is a participant with its role");
}

/// REQ-COPY-0028
#[test]
fn a_scalar_needs_no_role_and_reads_with_any_role_but_ins() {
    for callee in ["observe_int", "own_int", "take_int"] {
        for written in ["", "abs ", "erg ", "dat "] {
            accepted(&format!(
                "erg n = 3; erg a = {callee}(value: {written}n); erg b = {callee}(value: {written}5); \
                 erg c = {callee}(value: {written}make()); erg d = n + 1;"
            ));
        }
        accepted(&format!(
            "erg n = 3; erg a = {callee}(value: n + 1); erg b = {callee}(value: (n));"
        ));
    }
    accepted("erg p = Packet { size: 2, }; erg a = observe_int(value: p.size);");
}

/// REQ-COPY-0028
#[test]
fn a_scalar_view_or_loan_is_read_as_a_value() {
    analyze_source(
        "verb relay(abs value: Int) -> Int { return own_int(value: value); } \
         verb lent(ins value: Int) -> Int { return observe_int(value: value); }",
    )
    .expect("a scalar view and a scalar loan are read as values");
}

/// REQ-COPY-0028
#[test]
fn a_scalar_is_copied_without_a_role() {
    accepted(
        "erg n: u32 = 4u32; erg a: u32 = copy(value: n); erg b: u32 = copy(value: erg n); \
         erg c: u32 = copy(value: n + 1u32); erg d = n;",
    );
}

/// REQ-COPY-0029
#[test]
fn ins_stays_written_for_a_scalar() {
    rejected_role("erg n = 3; bump(value: n);", "bump", "value");
    rejected_role("erg n = 3; erg a = observe_int(value: ins n);", "observe_int", "value");
    rejected_role("erg a = observe_int(value: ins 5);", "observe_int", "value");
    accepted("erg n = 3; bump(value: ins n);");
}

/// REQ-COPY-0030, REQ-COPY-0034
#[test]
fn a_string_is_given_without_a_role() {
    for text in ["\"lit\"", "t"] {
        for callee in ["observe_text", "own_text", "take_text"] {
            for role in ["", "abs ", "erg ", "dat "] {
                accepted(&format!("erg t = \"t\"; erg a = {callee}(text: {role}{text}); drop(t);"));
            }
            rejected_role(
                &format!("erg t = \"t\"; erg a = {callee}(text: ins {text});"),
                callee,
                "text",
            );
        }
    }
}
