//! The declaration of a verb that the language performs, `meta
//! intrinsic("<name>")` (ADR-0134): who may write it.

use actus::ast::Program;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

fn parsed(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    parse(tokens).unwrap_or_else(|error| panic!("{error:?}\n{source}"))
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
