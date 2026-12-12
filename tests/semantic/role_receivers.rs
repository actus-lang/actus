//! BUG-0262: the receiver of a role declaration is any type that performs the
//! role, so it is written `self: Self`. A type written there is rejected with
//! `E1163`; a `perform` writes the type it is for.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the first error of `source`, or `None` if it is
/// accepted.
fn analyze_source(source: &str) -> Option<(String, String)> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

/// A struct `File`, the role `Writer` with `methods`, a performance with
/// `performed`, and an entry point.
fn program(methods: &str, performed: &str) -> String {
    format!(
        "struct File {{ value: Int, }}\n\
         role Writer {{ {methods} }}\n\
         perform Writer for File {{ {performed} }}\n\
         verb main() -> Int {{ return 0; }}\n"
    )
}

const PERFORMED: &str = "verb write(abs self: File) -> Int { return self.value; } \
    verb fill(ins self: File) { self.value = 1; }";

fn concrete(method: &str, found: &str) -> Option<(String, String)> {
    Some((
        "E1163".to_owned(),
        format!(
            "the receiver of method `{method}` in role `Writer` is written `self: {found}`; in a \
             role declaration the receiver is any type that performs the role: write `self: Self`"
        ),
    ))
}

/// REQ-TYPE-0032, BUG-0262
#[test]
fn a_role_receiver_written_self_is_accepted_and_the_perform_writes_its_type() {
    let methods = "verb write(abs self: Self) -> Int; verb fill(ins self: Self);";
    assert_eq!(analyze_source(&program(methods, PERFORMED)), None);
}

/// REQ-TYPE-0032, BUG-0262
#[test]
fn a_role_receiver_written_with_the_performing_type_is_e1163() {
    let methods = "verb write(abs self: File) -> Int; verb fill(ins self: Self);";
    assert_eq!(analyze_source(&program(methods, PERFORMED)), concrete("write", "File"));
}

/// REQ-TYPE-0032, BUG-0262
#[test]
fn a_role_receiver_written_with_any_other_type_is_e1163() {
    let methods = "verb write(abs self: Self) -> Int; verb fill(ins self: Int);";
    assert_eq!(analyze_source(&program(methods, PERFORMED)), concrete("fill", "Int"));
}

/// REQ-TYPE-0032, BUG-0262
#[test]
fn a_role_without_a_performance_is_checked_too() {
    let source = "struct File { value: Int, }\nrole Writer { verb write(abs self: File) -> Int; }\n\
        verb main() -> Int { return 0; }\n";
    assert_eq!(analyze_source(source), concrete("write", "File"));
}

/// Of two declarations with a mistake, the first one of the source is reported, in every run:
/// two roles, two structs and two enums, each pair in another order than that of their names.
///
/// REQ-DIAG-0029, BUG-0269
#[test]
fn the_first_declaration_with_a_mistake_is_reported() {
    let role = |name: &str| format!("role {name} {{ verb write(abs it: Self) -> Int; }}\n");
    let structure = |name: &str| format!("struct {name} {{ twin: Int, twin: Int, }}\n");
    let empty = |name: &str| format!("enum {name} {{ }}\n");
    let declarations: [&dyn Fn(&str) -> String; 3] = [&role, &structure, &empty];
    for declaration in declarations {
        let main = "verb main() -> Int { return 0; }\n";
        let source = format!("{}{}{main}", declaration("Zinc"), declaration("Alum"));
        for _ in 0..12 {
            let (_, message) = analyze_source(&source).expect("the mistake should be reported");
            assert!(message.contains("Zinc"), "{message}");
        }
    }
}
