//! The argument of a const parameter (ADR-0072) and the capacity of an array (ADR-0042).

use crate::explicit_receiver_parity::assert_outcome;

/// GitHub issue #359
/// REQ-TYPE-0082
#[test]
fn the_argument_of_a_const_parameter_is_a_number_that_a_usize_holds() {
    for (argument, expected) in [
        ("0", "accepted"),
        ("1", "accepted"),
        ("4294967295", "accepted"),
        ("18446744073709551616", "E1054"),
        ("Int", "E1054"),
        ("Option[Int]", "E1054"),
    ] {
        for source in [
            format!(
                "verb at[N: Usize]() -> Int {{ return 1; }} verb main() -> Int {{ return at[{argument}](); }}"
            ),
            format!(
                "struct Box[N: Usize] {{ n: Int, }} verb f(abs b: Box[{argument}]) -> Int {{ return b.n; }}"
            ),
            format!(
                "enum Slot[N: Usize] {{ Full(Int), Empty, }} verb f(abs s: Slot[{argument}]) -> Int {{ return 1; }}"
            ),
        ] {
            assert_outcome(&source, &source, expected);
        }
    }
}

/// GitHub issue #359: 0 gives a type of its own.
/// REQ-TYPE-0082
#[test]
fn a_type_with_the_argument_0_is_not_the_one_with_the_argument_1() {
    for (given, expected) in [("0", "accepted"), ("1", "E1025")] {
        let source = format!(
            "struct Box[N: Usize] {{ n: Int, }} verb f(abs b: Box[0]) -> Int {{ return b.n; }} \
             verb main() -> Int {{ erg b = Box[{given}] {{ n: 1, }}; return f(b: abs b); }}"
        );
        assert_outcome(&source, &source, expected);
    }
}

/// GitHub issue #359: a capacity of 0 is rejected however it is written, and also when a const
/// parameter gives it.
/// REQ-TYPE-0083
#[test]
fn an_array_has_an_element_or_more() {
    const BOX: &str = "struct Box[N: Usize] { erg a: Array[Int, N], }";
    for (source, expected) in [
        ("verb f(abs a: Array[Int, 0]) -> Int { return 1; }".to_owned(), "E1083"),
        ("verb f() -> Int { erg a = Array[Int, 0](); return 1; }".to_owned(), "E1083"),
        ("struct S { erg a: Option[Array[Int, 0]], }".to_owned(), "E1083"),
        ("const NONE: Usize = 0; struct S { erg a: Array[Int, NONE], }".to_owned(), "E1083"),
        (format!("{BOX} verb f(abs b: Box[1]) -> Int {{ return b.a[0]; }}"), "accepted"),
        (format!("{BOX} verb f(abs b: Box[0]) -> Int {{ return 1; }}"), "E1083"),
        (format!("{BOX} struct Out[M: Usize] {{ erg b: Box[M], }} struct S {{ erg o: Out[0], }}"), "E1083"),
        ("enum Slot[N: Usize] { Full(Array[Int, N]), Empty, } verb f(abs s: Slot[0]) -> Int { return 1; }".to_owned(), "E1083"),
        ("verb made[N: Usize]() -> Int { erg a = Array[Int, N](); return 1; } verb f() -> Int { return made[0](); }".to_owned(), "E1083"),
        ("verb made[N: Usize]() -> Int { erg a = Array[Int, N](); return 1; } verb f() -> Int { return made[1](); }".to_owned(), "accepted"),
    ] {
        assert_outcome(&source, &source, expected);
    }
}
