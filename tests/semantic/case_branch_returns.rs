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

/// The arms of a returned `case` agree on one type, whatever an arm is written as, and the `return`
/// judges that type. An arm that leaves hands nothing over.
///
/// REQ-TYPE-0059
#[test]
fn a_returned_case_of_a_result_has_the_type_that_its_arms_agree_on() {
    let verb = |arm: &str| {
        format!(
            "enum Fault {{ Lost, }} enum Slot {{ Held(Result[Int, Fault]), Bare(Int), Empty, }} \
             verb pick(erg flag: Bool, dat slot: Slot) -> Result[Int, Fault] {{ loop {{ \
             return case dat slot {{ Slot.Held(kept) => {arm}, Slot.Bare(bare) => Ok(bare), \
             Slot.Empty => {{ return Err(Fault.Lost); }}, }}; }} return Ok(1); }}"
        )
    };
    for arm in [
        "kept",
        "{ kept; }",
        "{ erg result: Result[Int, Fault] = Ok(3); result; }",
        "{ if flag { kept; } else { Ok(4); } }",
        "case flag { true => { kept; }, false => Err(Fault.Lost), }",
        "{ break; }",
        "{ loop { return Ok(7); } }",
        "{ { return kept; } }",
    ] {
        assert_eq!(analyze_source(&verb(arm)), None, "{arm}");
    }
    let source = "enum Fault { Lost, } enum Slot { Held(Result[Bool, Fault]), Empty(Result[Bool, Fault]), } \
                  verb pick(dat slot: Slot) -> Result[Int, Fault] { \
                  return case dat slot { Slot.Held(kept) => kept, Slot.Empty(other) => { other; }, }; }";
    let message = "return type mismatch: expected `Result[Int,Fault]`, found `Result[Bool,Fault]`";
    assert_eq!(analyze_source(source), Some(("E1026".to_owned(), message.to_owned())));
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

/// REQ-OWN-0097
#[test]
fn a_path_that_ends_without_a_return_is_rejected() {
    for body in [
        "if flag { return Ok(1); } else if flag { return Ok(2); }",
        "if flag { return Ok(1); } else if flag { } else { return Ok(2); }",
        "loop { case flag { true => { break; }, false => { return Ok(3); }, }; }",
        "loop { if flag { return Ok(3); } else if flag { break; } }",
        "loop { erg x = if flag { break; } else { 4 }; erg y = x; }",
        "case flag { true => { return Ok(3); }, false => { }, };",
    ] {
        let code = analyze_source(&program(body)).map(|(code, _)| code);
        assert_eq!(code.as_deref(), Some("E1028"), "{body}");
    }
    let plain = "struct Pair { left: Int, right: Int, } verb pair(erg flag: Bool) -> Pair { \
        if flag { return Pair { left: 1, right: 2, }; } } verb main() { }";
    assert_eq!(analyze_source(plain).map(|(code, _)| code).as_deref(), Some("E1028"));
}

/// REQ-OWN-0097
#[test]
fn an_arm_that_goes_on_hands_a_value_to_a_conditional_that_is_used() {
    for value in [
        "if flag { return Ok(1); }",
        "if flag { return Ok(1); } else if flag { return Ok(2); }",
        "if flag { return Ok(1); } else { drop(held); }",
        "if flag { drop(held); } else { return Ok(1); }",
        "if flag { return Ok(1); } else { }",
        "case flag { true => { return Ok(1); }, false => { drop(held); }, }",
    ] {
        let body = format!("erg held = Buffer[1]; erg x = {value}; return Ok(3);");
        let code = analyze_source(&program(&body)).map(|(code, _)| code);
        assert_eq!(code.as_deref(), Some("E1025"), "{value}");
    }
    for body in [
        "erg x = if flag { return Ok(1); } else { 4 }; return Ok(x);",
        "erg x = if flag { 4 } else { return Ok(1); }; return Ok(x);",
        "if flag { return Ok(1); } else { println(int: 3); } return Ok(2);",
        "if flag { return Ok(1); } return Ok(2);",
    ] {
        assert_eq!(analyze_source(&program(body)), None, "{body}");
    }
}

/// Every part of an expression is asked once whether it leaves.
///
/// REQ-OWN-0097
#[test]
fn a_deep_expression_is_checked_at_once() {
    let deep = (0..64).fold("x".to_owned(), |inner, n| format!("{n} + x * ({inner})"));
    let body = format!("erg x = 1; erg y = {deep}; return Ok(y);");
    assert_eq!(analyze_source(&program(&body)), None);
}

/// The declarations that `RESULT_TYPES` names.
const DECLARATIONS: &str = "struct Pair { left: Int, right: Int, } enum Fault { Lost, } \
    struct Holder[T] { item: T, } meta repr(C) meta volatile struct Registers { status: u32, } ";

/// A result type of every family: scalars, types of the language, declared types, type
/// applications, and results that the caller only observes.
const RESULT_TYPES: [&str; 28] = [
    "Int",
    "Bool",
    "String",
    "Buffer",
    "u7",
    "u32",
    "i64",
    "i128",
    "Usize",
    "f32",
    "f64",
    "Array[Int, 4]",
    "Array[Pair, 2]",
    "Map",
    "Region[u8]",
    "SerializationError",
    "VolatileAddress[Registers]",
    "VolatileWriteAddress[Registers]",
    "Pair",
    "Fault",
    "Holder[Int]",
    "Boxed[Pair]",
    "Result[Int, Fault]",
    "Result[Void, Fault]",
    "Option[Int]",
    "abs Buffer",
    "abs Pair",
    "abs u32",
];

/// `verb` among `DECLARATIONS`, with an entry point that returns nothing.
fn with_declarations(verb: &str) -> String {
    format!("{DECLARATIONS}{verb} verb main() {{ }}")
}

fn missing_value() -> Option<(String, String)> {
    Some(("E1028".to_owned(), "verb must return a value on every path".to_owned()))
}

/// The text that the first error of `source` points at.
fn fault_place(source: &str) -> String {
    let (tokens, _) = scan(source);
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err(source);
    source[error.span.start..error.span.end].to_owned()
}

/// Whether a verb returns a value is one question with one answer, read from its signature: a
/// body that ends without a `return` is rejected for every result other than `Void`, and the
/// fault points at the body. A verb that declares no result, or `Void`, ends at the end of its
/// body.
///
/// REQ-OWN-0097, REQ-OWN-0106
#[test]
fn a_body_that_ends_without_a_return_is_e1028_whatever_the_type_of_the_result() {
    for result in RESULT_TYPES {
        let verb = format!("verb pick() -> {result} {{ }}");
        assert_eq!(analyze_source(&with_declarations(&verb)), missing_value(), "{result}");
    }
    for result in ["Int", "u32", "Pair", "Map"] {
        let missing = format!("verb pick(erg flag: Bool) -> {result} {{ if flag {{ }} }}");
        let source = with_declarations(&missing);
        assert_eq!(analyze_source(&source), missing_value(), "{result}");
        assert_eq!(fault_place(&source), "{ if flag { } }", "{result}");
    }
    for verb in ["verb pick() { }", "verb pick() -> Void { }"] {
        assert_eq!(analyze_source(&with_declarations(verb)), None, "{verb}");
    }
}

/// A verb that returns nothing has no `return`: it ends at the end of its body, on every path.
/// The author chooses what runs with `if` and `else`, and leaves a loop with `break` and
/// `continue`, in every kind of verb.
///
/// REQ-OWN-0106, REQ-OWN-0107
#[test]
fn a_verb_that_returns_nothing_ends_at_the_end_of_its_body() {
    for body in [
        "",
        "if flag { note(); }",
        "if flag { note(); } else { note(); note(); }",
        "if flag { } else if flag { note(); } else { note(); }",
        "erg held = Buffer[2]; if flag { drop(held); } else { note(); drop(held); }",
        "loop { if flag { break; } note(); }",
        "for erg i in 0..3 { if flag { continue; } note(); }",
        "case flag { true => { note(); }, false => { }, };",
        "{ erg held = Buffer[2]; if flag { note(); } }",
    ] {
        for verb in [
            "verb pick(erg flag: Bool){R} { {B} }",
            "verb pick[T](abs t: T, erg flag: Bool){R} { {B} }",
            "meta test verb pick(){R} { erg flag = true; {B} }",
            "role Maker { verb make(abs self: Self, erg flag: Bool){R}; } \
             perform Maker for Pair { verb make(abs self: Pair, erg flag: Bool){R} { {B} } }",
        ] {
            for result in ["", " -> Void"] {
                let verb = verb.replace("{R}", result).replace("{B}", body);
                let source = with_declarations(&format!("verb note() {{ }} {verb}"));
                assert_eq!(analyze_source(&source), None, "{source}");
            }
        }
        for result in ["", " -> Void"] {
            let entry =
                format!("verb note() {{ }} verb main(){result} {{ erg flag = true; {body} }}");
            assert_eq!(analyze_source(&entry), None, "{entry}");
        }
    }
}

/// The parser reports a `return` in a verb that returns nothing for every program that is
/// written. A program that reaches the analysis another way, here a verb whose declared result
/// is taken away after it was parsed, gets the same fault at the same place, before the value
/// is analysed.
///
/// REQ-OWN-0107
#[test]
fn a_return_that_reaches_the_analysis_in_a_verb_that_returns_nothing_is_e1172() {
    for (value, result) in
        [("3", None), ("missing", None), ("note()", None), ("3", Some("Void")), ("flag", None)]
    {
        let source = format!(
            "verb note() {{ }} verb pick(erg flag: Bool) -> Int {{ if flag {{ return {value}; }} \
             return 1; }} verb main() {{ }}"
        );
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let mut program = parse(tokens).expect("source should parse");
        let actus::ast::TopLevelDecl::Verb(pick) = &mut program.declarations[1] else {
            panic!("expected the verb `pick`")
        };
        match result {
            Some(name) => {
                pick.return_type.as_mut().expect("a declared result").ty.name = name.to_owned()
            }
            None => pick.return_type = None,
        }
        let error = analyze(&program).expect_err(&source);
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(rendered.code(), "E1172", "{source}");
        assert!(
            rendered.message().starts_with(
                "this verb hands nothing to its caller, so it has no `return`; it ends at the \
                 end of its body"
            ),
            "{}",
            rendered.message()
        );
        let place = &source[error.span.start..error.span.end];
        assert_eq!(place, "return", "{source}");
        assert_eq!(error.span.start, source.find("return").expect("a return"), "{source}");
    }
}
