use actus::ast::{TopLevelDecl, VerbContractSectionKind};
use actus::lexer::scan;
use actus::parser::{ParseErrorCode, ParseErrorKind, parse};

fn parse_contract_source(source: &str) -> Result<actus::ast::Program, actus::parser::ParseError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens)
}

#[test]
fn an_indented_line_ending_with_a_colon_is_body_text() {
    let program = parse_contract_source(
        "\"\"\"\ncontract:\npurpose:\n    Reads the header. The fields, in order:\n    magic, version and length.\n\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect("an indented colon line is not a section");
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    let contract = verb.contract.as_ref().expect("contract should be parsed");
    assert_eq!(contract.sections.len(), 1);
    assert_eq!(contract.sections[0].kind, VerbContractSectionKind::Purpose);
    assert!(contract.sections[0].text.contains("in order:\n    magic, version"));
}

#[test]
fn an_indented_line_may_be_named_like_a_section() {
    let program = parse_contract_source(
        "\"\"\"\ncontract:\npurpose:\n    Starts.\ninputs:\n    purpose:\n    none.\n\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect("an indented section name is body text");
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    assert_eq!(verb.contract.as_ref().expect("contract").sections.len(), 2);
}

#[test]
fn a_colon_in_the_middle_of_a_line_is_body_text() {
    let program = parse_contract_source(
        "\"\"\"\ncontract:\npurpose:\n    Reads the header: magic, version and length.\n\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect("a mid-line colon is not a section");
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected verb") };
    assert_eq!(verb.contract.as_ref().expect("contract").sections.len(), 1);
}

#[test]
fn a_non_indented_line_ending_with_a_colon_is_still_a_section() {
    let error = parse_contract_source(
        "\"\"\"\ncontract:\npurpose:\n    Read.\nlatency:\n    Fast.\n\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect_err("an unknown non-indented section must be rejected");
    assert_eq!(error.code, ParseErrorCode::MalformedVerbContract);
    assert!(matches!(
        error.kind,
        ParseErrorKind::MalformedVerbContract { reason } if reason.contains("latency")
    ));
}

#[test]
fn a_repeated_non_indented_section_is_still_rejected() {
    let error = parse_contract_source(
        "\"\"\"\ncontract:\npurpose:\n    Read.\npurpose:\n    Again.\n\"\"\"\nverb main() -> Int { return 0; }",
    )
    .expect_err("a duplicate section must be rejected");
    assert_eq!(error.code, ParseErrorCode::MalformedVerbContract);
}
