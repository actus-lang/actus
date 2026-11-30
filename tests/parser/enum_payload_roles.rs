//! An enum payload may be a value or an `abs` view. `ins`, `erg` and `dat`
//! payloads are rejected by the parser (ADR-0046 2.3).
use actus::ast::{EnumPayload, Role, TopLevelDecl};
use actus::lexer::{TokenKind, scan};
use actus::parser::{ParseErrorKind, parse};

fn parse_source(source: &str) -> Result<actus::ast::Program, actus::parser::ParseError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens)
}

#[test]
fn an_abs_tuple_payload_is_parsed_with_its_role() {
    let program = parse_source("enum Slot { Held(abs Buffer), Empty, }").expect("abs payload");
    let TopLevelDecl::Enum(definition) = &program.declarations[0] else { panic!("expected enum") };
    let EnumPayload::Tuple(types) = &definition.variants[0].payload else {
        panic!("expected a tuple payload")
    };
    assert_eq!(types[0].name, "Buffer");
    assert_eq!(types[0].reference_role, Some(Role::Abs));
}

#[test]
fn an_abs_named_payload_field_is_parsed_with_its_role() {
    let program =
        parse_source("enum Slot { Held { view: abs Buffer, }, }").expect("abs named payload");
    let TopLevelDecl::Enum(definition) = &program.declarations[0] else { panic!("expected enum") };
    let EnumPayload::Struct(fields) = &definition.variants[0].payload else {
        panic!("expected a named payload")
    };
    assert_eq!(fields[0].ty.reference_role, Some(Role::Abs));
}

#[test]
fn a_value_payload_has_no_role() {
    let program = parse_source("enum Slot { Held(Buffer), }").expect("value payload");
    let TopLevelDecl::Enum(definition) = &program.declarations[0] else { panic!("expected enum") };
    let EnumPayload::Tuple(types) = &definition.variants[0].payload else {
        panic!("expected a tuple payload")
    };
    assert_eq!(types[0].reference_role, None);
}

/// REQ-PARSE-0002, REQ-VIEW-0030
#[test]
fn ins_erg_and_dat_payloads_are_rejected() {
    for (role, token) in [("ins", TokenKind::Ins), ("erg", TokenKind::Erg), ("dat", TokenKind::Dat)]
    {
        for source in [
            format!("enum Slot {{ Held({role} Buffer), }}"),
            format!("enum Slot {{ Held {{ view: {role} Buffer, }}, }}"),
        ] {
            let error = parse_source(&source).expect_err("a role other than abs is not a payload");
            let ParseErrorKind::UnexpectedToken { expected, found } = error.kind else {
                panic!("{source}: expected an unexpected-token error, found {:?}", error.kind)
            };
            assert_eq!(found, token, "{source}");
            assert!(expected.contains("`ins` payloads are not allowed"), "{source}: {expected}");
        }
    }
}
