//! A `for` over a range counts with an integer type of the language, and the type is taken by
//! the identity of what its name names (ADR-0061, REQ-TYPE-0053). A type that a program
//! declares and a type parameter are no numbers, also when they have the name of one: `Int` and
//! `Usize` are the two names of integer types that a declaration can take. The loop is rejected
//! at its binding, and the message names what it found by identity, so that it is not read as
//! the type of the language.

use actus::semantic::analyze;

/// Every form of integer type of the language: the two named ones, the common widths, the
/// narrowest, the widest and widths between them.
const INTEGER_TYPES: [&str; 16] = [
    "Int", "Usize", "u1", "u7", "u8", "u16", "u32", "u64", "u128", "i2", "i8", "i16", "i32", "i37",
    "i64", "i128",
];

/// The code and the message of the fault of `source`, and the text that the fault points at.
fn fault_and_place(source: &str) -> Option<(String, String)> {
    let program = actus::parser::parse(actus::lexer::scan(source).0).expect(source);
    analyze(&program).err().map(|error| {
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        let fault = format!("{} {}", diagnostic.code(), diagnostic.message());
        (fault, source[error.span.start..error.span.end].to_owned())
    })
}

/// The fault of a range binding `erg i` that found the type `found`.
fn range_fault(found: &str) -> Option<(String, String)> {
    let fault = format!(
        "E1025 type mismatch for `range binding` in `for`: expected `integer`, found `{found}`"
    );
    Some((fault, "erg i".to_owned()))
}

/// REQ-TYPE-0053
#[test]
fn a_range_binding_of_a_declared_type_named_like_an_integer_is_rejected() {
    for name in ["Usize", "Int"] {
        let found = format!("<standalone>::{name}");
        for declaration in
            [format!("struct {name} {{ n: u8, }}"), format!("enum {name} {{ A, B, }}")]
        {
            for body in [
                format!("for erg i: {name} in 0..3 {{ t = t + 1; }}"),
                format!("erg cells = Array[u8, 3](); for erg i: {name} in cells {{ t = t + 1; }}"),
            ] {
                let source = format!(
                    "{declaration} verb main() -> u8 {{ erg t: u8 = 0; {body} return t; }}"
                );
                assert_eq!(fault_and_place(&source), range_fault(&found), "{source}");
            }
        }
    }
}

/// REQ-TYPE-0053
#[test]
fn a_range_binding_of_a_type_parameter_named_like_an_integer_is_rejected() {
    for name in ["Usize", "Int"] {
        let found = format!("<standalone>::g::{name}");
        for bound in ["", ": Numeric"] {
            for header in [format!("for erg i: {name} in 0..3"), "for erg i in x..x".to_owned()] {
                let source = format!(
                    "verb g[{name}{bound}](dat x: {name}) -> {name} {{ {header} {{ }} return x; }} \
                     verb main() -> u8 {{ return g(x: 1u8); }}"
                );
                assert_eq!(fault_and_place(&source), range_fault(&found), "{source}");
            }
        }
    }
}

/// The start of the range is a participant of the declared type.
/// REQ-TYPE-0053
#[test]
fn a_range_that_starts_at_a_value_of_a_declared_type_named_like_an_integer_is_rejected() {
    for (name, value, declaration) in [
        ("Usize", "Usize { n: 1, }", "struct Usize { n: u8, }"),
        ("Int", "Int { n: 1, }", "struct Int { n: u8, }"),
        ("Usize", "Usize.A", "enum Usize { A, B, }"),
        ("Int", "Int.A", "enum Int { A, B, }"),
    ] {
        let source = format!(
            "{declaration} verb main() -> u8 {{ erg p = {value}; for erg i in p..3 {{ }} return 0; }}"
        );
        let found = format!("<standalone>::{name}");
        assert_eq!(fault_and_place(&source), range_fault(&found), "{source}");
    }
}

/// The loop is rejected, not the later use of its binding as a number.
/// REQ-TYPE-0053
#[test]
fn a_binding_of_a_declared_type_is_reported_at_the_loop_and_not_where_it_is_used() {
    let source = "struct Usize { n: Int, } verb look(abs value: Usize) -> Int { return value.n; } \
                  verb main() -> Int { erg s = 0; for erg i: Usize in 0..3 { s += look(value: abs i); } return s; }";
    assert_eq!(fault_and_place(source), range_fault("<standalone>::Usize"));
}

/// REQ-TYPE-0053
#[test]
fn a_range_of_every_integer_type_is_accepted_written_and_inferred() {
    for integer in INTEGER_TYPES {
        for body in [
            format!("for erg i: {integer} in 0..1 {{ t = t + 1; }}"),
            format!(
                "erg low: {integer} = 0; erg high: {integer} = 1; for erg i in low..high {{ t = t + 1; }}"
            ),
            format!("erg low: {integer} = 0; for erg i: {integer} in low..1 {{ t = t + 1; }}"),
        ] {
            let source = format!("verb main() -> u8 {{ erg t: u8 = 0; {body} return t; }}");
            assert_eq!(fault_and_place(&source), None, "{source}");
        }
    }
    for body in [
        "for erg i in 0..3 { t = t + 1; }",
        "for erg i in 0u16..3 { t = t + 1; }",
        "erg cells = Array[u8, 3](); for erg i: u32 in cells { t = t + 1; }",
        "erg cells = Array[u8, 3](); for erg i in cells { t = t + 1; }",
    ] {
        let source = format!("verb main() -> u8 {{ erg t: u8 = 0; {body} return t; }}");
        assert_eq!(fault_and_place(&source), None, "{source}");
    }
}

/// A declared type with the name of an integer type is a type like any other where it takes
/// part in an action, and the loops beside it count with numbers.
/// REQ-TYPE-0053
#[test]
fn a_declared_type_named_like_an_integer_stays_accepted_beside_a_range() {
    for (name, value, declaration) in [
        ("Usize", "Usize { n: 1, }", "struct Usize { n: u8, }"),
        ("Int", "Int { n: 1, }", "struct Int { n: u8, }"),
        ("Usize", "Usize.A", "enum Usize { A, B, }"),
        ("Int", "Int.A", "enum Int { A, B, }"),
    ] {
        for header in ["for erg i: u32 in 0..3", "for erg i in 0..3", "for erg i in 0u8..3"] {
            let source = format!(
                "{declaration} verb keep(dat v: {name}) -> {name} {{ return v; }} \
                 verb main() -> u8 {{ erg t: u8 = 0; erg held: {name} = {value}; \
                 {header} {{ t = t + 1; }} erg again = keep(v: dat held); return t; }}"
            );
            assert_eq!(fault_and_place(&source), None, "{source}");
        }
    }
    let generic = "verb g[Usize](dat x: Usize) -> Usize { for erg i: u8 in 0..3 { } return x; } \
                   verb main() -> u8 { return g(x: 1u8); }";
    assert_eq!(fault_and_place(generic), None);
}

/// A type that is no integer and has no name of one is named as the program spells it.
/// REQ-TYPE-0053
#[test]
fn a_range_binding_of_another_type_is_named_as_the_program_spells_it() {
    for (source, found) in [
        ("struct Point { n: u8, } verb main() { for erg i: Point in 0..3 { } }", "Point"),
        (
            "struct Point { n: u8, } verb main() { erg p = Point { n: 1, }; for erg i in p..3 { } }",
            "Point",
        ),
        ("verb g[T](dat x: T) -> T { for erg i: T in 0..3 { } return x; } verb main() { }", "T"),
        (
            "verb g[T: Numeric](dat x: T) -> T { for erg i in x..x { } return x; } verb main() { }",
            "T",
        ),
        ("verb main() { for erg i: Bool in 0..3 { } }", "Bool"),
        ("verb main() { erg f = 1.5; for erg i in f..3 { } }", "f64"),
        ("verb main() { for erg i: Missing in 0..3 { } }", "Missing"),
    ] {
        assert_eq!(fault_and_place(source), range_fault(found), "{source}");
    }
}
