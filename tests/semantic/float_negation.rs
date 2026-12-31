//! Unary `-` acts on a number: it applies to floats and is IEEE negation; `-%` is an integer
//! wrapping operator and is rejected on floats.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

fn analyzed(statements: &str) -> Result<(), actus::semantic::SemanticError> {
    let source = format!("verb main() {{ {statements} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map(|_| ())
}

#[test]
fn negation_accepts_float_literals_and_bindings() {
    for statements in [
        "erg a: f64 = -1.5f64;",
        "erg a: f32 = -(1.5f32);",
        "erg a: f64 = -1.5; erg b: f64 = -a;",
        "erg a: f64 = -0.0f64;",
    ] {
        analyzed(statements).unwrap_or_else(|error| panic!("{statements}: {error:?}"));
    }
}

#[test]
fn wrapping_negation_rejects_floats() {
    for statements in [
        "erg a: f64 = -%1.5f64;",
        "erg a: f64 = -%(1.5f64);",
        "erg a: f32 = 1.5f32; erg b: f32 = -%a;",
    ] {
        let error = analyzed(statements).expect_err(statements);
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(diagnostic.code(), "E1025", "{statements}");
        assert!(
            diagnostic.message().contains("wrapping negation operator")
                && diagnostic.message().contains("expected `integer`"),
            "{statements}: {}",
            diagnostic.message()
        );
    }
}

/// GitHub issue #250.
/// REQ-TYPE-0075
#[test]
fn negation_takes_numbers_alone() {
    const TYPES: &str = "struct S { n: Int, } enum Color { Red, Blue, } role Num { verb num(abs self: Self) -> Int; }\n";
    let code = |verbs: &str| {
        let (tokens, errors) = scan(&format!("{TYPES}{verbs}"));
        assert!(errors.is_empty(), "{verbs}: {errors:?}");
        let error = analyze(&parse(tokens).expect(verbs)).err()?;
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        Some(format!("{} {}", diagnostic.code(), diagnostic.message()))
    };
    for (operand, found) in [
        ("erg v = true;", "Bool"),
        ("erg v = \"a\";", "String"),
        ("erg v = Color.Blue;", "Color"),
        ("erg v = Buffer[4];", "Buffer"),
        ("erg v = S { n: 1, };", "S"),
        ("erg s = S { n: 1, }; abs v = ref s;", "S"),
        ("erg v = Array[Int, 2]();", "Array[Int,2]"),
    ] {
        let message = code(&format!("verb main() {{ {operand} erg r = -v; }}")).expect(operand);
        assert!(
            message.starts_with("E1025") && message.contains("in `negation operator`"),
            "{operand}: {message}"
        );
        let types = format!("expected `numeric`, found `{found}`");
        assert!(message.contains(&types), "{operand}: {message}");
    }
    for (parameters, accepted) in [("[T: Numeric]", true), ("[T]", false), ("[T: Num]", false)] {
        let error = code(&format!("verb negated{parameters}(erg v: T) -> T {{ return -v; }}"));
        assert_eq!(error.is_none(), accepted, "{parameters}: {error:?}");
    }
    for operand in ["erg v = 3;", "erg v: Usize = 0;", "erg v = 4i64;", "erg v: f32 = 1.5;"] {
        let error = code(&format!("verb main() {{ {operand} erg r = -v; erg s = -(-v); }}"));
        assert_eq!(error, None, "{operand}");
    }
}
