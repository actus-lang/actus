//! `meta intrinsic("<name>")`, the declaration of a verb that the language
//! performs (ADR-0134).

use super::{parse_error, parse_source};
use actus::ast::{IntrinsicVerb, MetaAttribute, TopLevelDecl};
use actus::parser::ParseErrorCode;

const BOX: &str = "meta effect(\"allocation\") meta intrinsic(\"box\") \
    open verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];";

/// REQ-TYPE-0043, REQ-TYPE-0044
#[test]
fn an_intrinsic_verb_carries_its_action_and_has_no_body() {
    let program = parse_source(BOX);
    let TopLevelDecl::ExternalVerb(verb) = &program.declarations[0] else {
        panic!("a verb declared without a body: {:?}", program.declarations[0])
    };
    assert_eq!(verb.intrinsic(), Some(IntrinsicVerb::Box));
    assert_eq!(verb.abi, None);
    assert!(verb.is_open && !verb.unsafe_boundary && !verb.module_import);
    assert!(verb.metadata.contains(&MetaAttribute::Intrinsic(IntrinsicVerb::Box)));
    assert_eq!(verb.params.len(), 1);
    assert_eq!(verb.generic_parameters.len(), 1);
}

/// REQ-TYPE-0043
#[test]
fn a_c_function_is_no_intrinsic() {
    let program = parse_source("unsafe extern \"C\" verb f() -> Int;");
    let TopLevelDecl::ExternalVerb(verb) = &program.declarations[0] else { panic!("extern") };
    assert_eq!(verb.intrinsic(), None);
    assert!(verb.abi.is_some());
}

/// REQ-TYPE-0043
#[test]
fn an_unknown_intrinsic_is_rejected_at_its_name() {
    let source = "meta intrinsic(\"fly\") verb fly() -> Int;";
    let error = parse_error(source);
    assert_eq!(error.code, ParseErrorCode::UnknownIntrinsic);
    assert_eq!(&source[error.span.start..error.span.end], "\"fly\"");
}

/// REQ-TYPE-0044
#[test]
fn an_intrinsic_verb_with_a_body_is_rejected_at_the_body() {
    let source = "meta intrinsic(\"box\") verb box() -> Int { return 1; }";
    let error = parse_error(source);
    assert_eq!(error.code, ParseErrorCode::IntrinsicVerbBody);
    assert_eq!(&source[error.span.start..error.span.end], "{");
}

/// Only an intrinsic verb has no body.
///
/// REQ-TYPE-0044
#[test]
fn a_verb_without_a_body_needs_the_attribute() {
    for source in ["verb f() -> Int;", "open verb f();", "meta effect(\"allocation\") verb f();"] {
        assert_eq!(parse_error(source).code, ParseErrorCode::UnexpectedToken, "{source}");
    }
}

/// The attribute belongs to a verb of a module.
///
/// REQ-TYPE-0043
#[test]
fn the_attribute_is_rejected_on_any_other_declaration() {
    for source in [
        "meta intrinsic(\"box\") struct S { n: Int, }",
        "meta intrinsic(\"box\") enum E { A, }",
        "meta intrinsic(\"box\") pack P: u8 { a: 0..7, }",
        "meta intrinsic(\"box\") unsafe extern \"C\" verb f() -> Int;",
        "role R { meta intrinsic(\"box\") verb f(abs self: Self) -> Int; }",
        "perform R for S { meta intrinsic(\"box\") verb f(abs self: S) -> Int { return 1; } }",
    ] {
        assert_eq!(parse_error(source).code, ParseErrorCode::MetadataTargetNotAllowed, "{source}");
    }
}

/// REQ-TYPE-0043
#[test]
fn the_attribute_is_written_once_and_never_on_a_test() {
    let twice = "meta intrinsic(\"box\") meta intrinsic(\"box\") verb box() -> Int;";
    assert_eq!(parse_error(twice).code, ParseErrorCode::DuplicateMetadata);
    let test = "meta test meta intrinsic(\"box\") verb box() -> Int;";
    assert_eq!(parse_error(test).code, ParseErrorCode::TestMetadataRequiresVerb);
}

/// REQ-TYPE-0043
#[test]
fn the_attribute_takes_one_string() {
    for source in ["meta intrinsic verb f();", "meta intrinsic(box) verb f();"] {
        assert_eq!(parse_error(source).code, ParseErrorCode::UnexpectedToken, "{source}");
    }
}
