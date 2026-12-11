//! The declaration of a verb that the language performs, `meta
//! intrinsic("<name>")` (ADR-0134): what it must say, and who may write it.

use actus::ast::{Program, TopLevelDecl, decode_type_key};
use actus::lexer::{SourceSpan, scan};
use actus::parser::parse;
use actus::semantic::analyze;

/// The declaration of `box` as the standard library writes it.
const BOX: &str = "enum BoxedError { AllocationFailure, } \
    meta effect(\"allocation\") meta intrinsic(\"box\") \
    verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];";

fn parsed(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    parse(tokens).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
}

/// `source` as a module of the standard library: its intrinsic carries the
/// identity that a verb of `std::boxed` has.
fn in_the_standard_library(source: &str) -> Program {
    let mut program = parsed(source);
    let identity = decode_type_key("T-D3:std10:std::boxed3:box3:boxA0:", SourceSpan::new(0, 0))
        .and_then(|type_name| type_name.resolved)
        .expect("the identity of std::boxed::box");
    for declaration in &mut program.declarations {
        if let TopLevelDecl::ExternalVerb(verb) = declaration {
            verb.identity = Some(identity);
        }
    }
    program
}

/// The code and the message of the first error of `program`.
fn error_of(program: &Program) -> Option<(String, String)> {
    let error = analyze(program).err()?;
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    Some((diagnostic.code().to_owned(), diagnostic.message().to_owned()))
}

/// Whatever the declaration says, and whatever the name of the verb is.
///
/// REQ-TYPE-0045
#[test]
fn a_program_does_not_declare_an_intrinsic() {
    for (name, rest) in [("box", "(dat value: Int) -> Int;"), ("build", "[T](abs value: T);")] {
        let source = format!("meta intrinsic(\"box\") verb {name}{rest}");
        let (code, message) = error_of(&parsed(&source)).expect("the declaration is rejected");
        assert_eq!(code, "E1167");
        assert!(message.contains(&format!("`{name}` is declared as an intrinsic")), "{message}");
        assert!(message.contains("only the standard library"), "{message}");
    }
}

/// The verb may have another name; the attribute says what it is.
///
/// REQ-TYPE-0045, REQ-TYPE-0046
#[test]
fn the_standard_library_declares_the_intrinsic() {
    for source in [BOX.to_owned(), BOX.replace("verb box[T]", "verb build[T]")] {
        assert_eq!(error_of(&in_the_standard_library(&source)), None, "{source}");
    }
}

/// REQ-TYPE-0046
#[test]
fn a_declaration_that_is_not_the_action_is_rejected() {
    let type_parameters = "the type parameters";
    let (parameters, results, attributes) = ("the parameters", "the results", "the attributes");
    for (part, written, changed) in [
        (
            type_parameters,
            "box[T](dat value: T) -> Result[Boxed[T], BoxedError]",
            "box(dat value: Int) -> Result[Boxed[Int], BoxedError]",
        ),
        (type_parameters, "box[T]", "box[T, U]"),
        (type_parameters, "box[T]", "box[T: Numeric]"),
        (type_parameters, "box[T]", "box[T: Usize]"),
        (parameters, "dat value: T", "abs value: T"),
        (parameters, "dat value: T", "erg value: T"),
        (parameters, "dat value: T", "dat contents: T"),
        (parameters, "dat value: T", "dat value: Int"),
        (parameters, "dat value: T", "dat value: T, erg size: Int"),
        (parameters, "dat value: T", ""),
        (results, " -> Result[Boxed[T], BoxedError]", ""),
        (results, "Result[Boxed[T], BoxedError]", "Boxed[T]"),
        (results, "Result[Boxed[T], BoxedError]", "Result[T, BoxedError]"),
        (results, "Result[Boxed[T], BoxedError]", "Result[Boxed[Int], BoxedError]"),
        (results, "Result[Boxed[T], BoxedError]", "Result[Boxed[T], Int]"),
        (results, "AllocationFailure,", "AllocationFailure, Other,"),
        (results, "AllocationFailure,", "AllocationFailure(Int),"),
        (results, "AllocationFailure,", "NoBlock,"),
        (attributes, "meta effect(\"allocation\")", ""),
        (attributes, "meta effect(\"allocation\")", "meta effect(\"blocking\")"),
        (attributes, "meta effect", "meta effect(\"clock\") meta effect"),
        (attributes, "meta effect", "meta realtime meta effect"),
        (attributes, "meta effect", "meta deterministic meta effect"),
    ] {
        assert!(BOX.contains(written), "{written}");
        let source = BOX.replace(written, changed);
        let found = error_of(&in_the_standard_library(&source));
        let (code, message) = found.unwrap_or_else(|| panic!("accepted: {source}"));
        assert_eq!(code, "E1168", "{source}: {message}");
        assert!(message.contains(&format!("; {part} of this")), "{source}: {message}");
        assert!(message.contains("`verb box[T](dat value: T)"), "{message}");
    }
}
