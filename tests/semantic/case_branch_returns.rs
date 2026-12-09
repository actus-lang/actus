//! BUG-0258: a `case` branch that is a block ending in `return` gives the case
//! no value (ADR-0052). Its `return` checks its own value, under the bindings
//! of the branch, so a returned `case` whose branch returns a binding of that
//! branch is not a mismatch of the verb's `Result` type with itself. A
//! statement `case` covers every value of its subject, so when every branch
//! returns, the verb returns on every path.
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

/// A verb `pick` returning `Result[Int, Fault]` with `body`, and an entry point.
fn program(body: &str) -> String {
    format!(
        "enum Fault {{ Lost, }}\n\
         verb pick(erg flag: Bool) -> Result[Int, Fault] {{\n{body}\n}}\n\
         verb main() -> Int {{ erg picked = pick(flag: true); return case dat picked {{ \
         Result.Ok(value) => value, Result.Err(_) => 1, }}; }}\n"
    )
}

/// BUG-0258
#[test]
fn a_returned_case_branch_may_return_a_binding_of_the_branch() {
    let body = "return case flag { true => Err(Fault.Lost), false => { \
        erg result: Result[Int, Fault] = Ok(3); return result; }, };";
    assert_eq!(analyze_source(&program(body)), None);
}

/// BUG-0258
#[test]
fn a_returned_case_branch_that_returns_a_wrong_type_is_reported_at_its_return() {
    let body = "return case flag { true => Err(Fault.Lost), false => { \
        erg result: Bool = true; return result; }, };";
    assert_eq!(
        analyze_source(&program(body)),
        Some((
            "E1026".to_owned(),
            "return type mismatch: expected `Result[Int,Fault]`, found `Bool`".to_owned()
        ))
    );
}

/// BUG-0258
#[test]
fn a_statement_case_whose_every_branch_returns_returns_on_every_path() {
    let body = "case flag { true => { return Err(Fault.Lost); }, false => { \
        erg result: Result[Int, Fault] = Ok(3); return result; }, };";
    assert_eq!(analyze_source(&program(body)), None);
}

/// BUG-0258
#[test]
fn a_statement_case_with_a_branch_that_does_not_return_is_e1028() {
    let missing = ("E1028".to_owned(), "verb must return a value on every path".to_owned());
    for body in [
        "case flag { true => { return Err(Fault.Lost); }, false => { erg spare: Int = 3; }, };",
        "case flag { true => { return Err(Fault.Lost); }, false => 3, };",
    ] {
        assert_eq!(analyze_source(&program(body)), Some(missing.clone()), "{body}");
    }
}
