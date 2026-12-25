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

/// Each bound is a number of the type that the loop counts with, written or taken from the
/// start: every other value is reported at the bound with both types.
/// REQ-TYPE-0070
#[test]
fn a_bound_of_another_type_than_the_loop_counts_with_is_rejected_at_the_bound() {
    let locals = "erg n = 3u8; erg m: Usize = 3; erg b = Buffer[4]; erg s = S { n: 3, };";
    for (range, bound, side, expected, found) in [
        ("i in 0..n", "n", "end", "Int", "u8"),
        ("i in n..9u16", "9u16", "end", "u8", "u16"),
        ("i in 0..m", "m", "end", "Int", "Usize"),
        ("i in 0..LIMIT", "LIMIT", "end", "Int", "u8"),
        ("i in 0..3i32", "3i32", "end", "Int", "i32"),
        ("i: u8 in 0u8..256u16", "256u16", "end", "u8", "u16"),
        ("i: u8 in 1u16..3u8", "1u16", "start", "u8", "u16"),
        ("i: u8 in 0..1 + 2", "1 + 2", "end", "u8", "Int"),
        ("i in 0..1.5", "1.5", "end", "Int", "f64"),
        ("i: u8 in 1.5..3", "1.5", "start", "u8", "f64"),
        ("i in 0..true", "true", "end", "Int", "Bool"),
        ("i in 0..b", "b", "end", "Int", "Buffer"),
        ("i in 0..\"abc\"", "\"abc\"", "end", "Int", "String"),
        ("i in 0..s", "s", "end", "Int", "S"),
    ] {
        let source = format!(
            "struct S {{ n: u8, }} const LIMIT: u8 = 200; \
verb main() {{ {locals} for erg {range} {{ }} }}"
        );
        let fault = format!(
            "E1025 type mismatch for `range {side}` in `for`: expected `{expected}`, found `{found}`"
        );
        assert_eq!(fault_and_place(&source), Some((fault, bound.to_owned())), "{source}");
    }
}

/// A literal without a suffix takes the type that the loop counts with, also as the arm of a
/// conditional, and a bound whose every arm leaves has no value.
/// REQ-TYPE-0070
#[test]
fn a_bound_of_the_counted_type_and_a_plain_literal_are_accepted() {
    let locals = "erg n = 3u8; erg m: Usize = 3; erg s = S { n: 3, };";
    for range in [
        "i: u8 in 0..n",
        "i in 0u8..n",
        "i: u8 in 0..s.n",
        "i: Usize in 0..m",
        "i: u8 in 0..LIMIT",
        "i in 0..(n as Int)",
        "i: i8 in -1..(3)",
        "i: u8 in 0..if n == 3 { 3 } else { 4 }",
        "i in 0..if n == 3 { return 1; } else { return 2; }",
    ] {
        let source = format!(
            "struct S {{ n: u8, }} const LIMIT: u8 = 200; \
verb main() -> Int {{ {locals} for erg {range} {{ }} return 0; }}"
        );
        assert_eq!(fault_and_place(&source), None, "{source}");
    }
}

/// GitHub issue #241.
/// REQ-TYPE-0074
#[test]
fn the_type_of_the_index_of_a_loop_over_an_array_holds_every_index() {
    let program = |integer: &str, capacity: &str| {
        format!(
            "verb main() -> Int {{ erg cells = Array[u8, {capacity}](); erg t = 0; for erg i: {integer} in cells {{ t += 1; }} return t; }}"
        )
    };
    for (integer, capacity) in
        [("u1", "2"), ("u8", "256"), ("i8", "128"), ("u16", "65536"), ("Int", "3"), ("Usize", "3")]
    {
        let source = program(integer, capacity);
        assert_eq!(fault_and_place(&source), None, "{source}");
    }
    let fault = |integer: &str, last: &str| {
        let fault = format!(
            "E1025 type mismatch for `range binding` in `for`: expected `an integer type that holds the index {last}`, found `{integer}`"
        );
        Some((fault, "erg i".to_owned()))
    };
    for (integer, capacity, last) in
        [("u1", "3", "2"), ("u8", "257", "256"), ("i8", "129", "128"), ("i4", "9", "8")]
    {
        let source = program(integer, capacity);
        assert_eq!(fault_and_place(&source), fault(integer, last), "{source}");
    }
    let generic = |integer: &str| {
        format!(
            "verb count[N: Usize](abs cells: Array[Int, N]) -> Int {{ erg t = 0; for erg i: {integer} in cells {{ t += 1; }} return t; }} \
             verb main() -> Int {{ erg cells = Array[Int, 3](); return count[3](cells: abs cells); }}"
        )
    };
    assert_eq!(fault_and_place(&generic("Usize")), None);
    assert_eq!(fault_and_place(&generic("u8")), fault("u8", "2147483646"));
}

/// The start of a range hands an owner over, and the loop does so once: the owner is moved after
/// it, and no start hands it over again.
/// REQ-TYPE-0053
#[test]
fn an_owner_that_the_start_of_a_range_took_is_moved() {
    let fault = |binding: &str, body: &str| {
        let source = format!(
            "struct Ticket {{ n: Int, }} verb take(dat t: Ticket) -> Int {{ return t.n; }} \
             verb main() -> Int {{ erg t = Ticket {{ n: 1, }}; \
             for {binding} in take(t: dat t)..4 {{ }} {body} return 0; }}"
        );
        fault_and_place(&source).map(|(fault, place)| (fault[..5].to_owned(), place))
    };
    for binding in ["erg i", "erg i: Int"] {
        assert_eq!(fault(binding, ""), None, "{binding}");
        let again = Some(("E1005".to_owned(), "t".to_owned()));
        assert_eq!(fault(binding, "take(t: dat t);"), again, "{binding}");
    }
}
