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

/// A const argument is a number however its digits are written, so `00` and `0` are one, and so are
/// `016` and `16`.
/// REQ-TYPE-0081
#[test]
fn a_const_argument_with_leading_zeros_is_the_same_number() {
    for (made, declared, expected) in [
        ("00", "0", "accepted"),
        ("0", "000", "accepted"),
        ("016", "16", "accepted"),
        ("16", "016", "accepted"),
        ("00", "1", "E1027"),
        ("10", "1", "E1027"),
    ] {
        let source = format!(
            "struct Box[N: Usize] {{ n: Int, }} verb main() -> Int {{ \
                 erg a = Box[{made}] {{ n: 1, }}; erg b: Box[{declared}] = a; return b.n; }}"
        );
        assert_outcome(&source, &source, expected);
    }
}

/// The parameter `M` of a verb that is the argument of a type stays that parameter in the fields and
/// the payloads of the type, so what they hold goes where a `Kept[M]` goes, and what a `Kept[M]`
/// goes into takes no other one.
/// REQ-TYPE-0081, REQ-TYPE-0082
#[test]
fn a_const_parameter_stays_the_parameter_of_its_verb_inside_a_type() {
    const TYPES: &str = "struct Kept[N: Usize] { erg bytes: Buffer, n: Int, } \
        struct Out[N: Usize] { erg k: Kept[N], } \
        enum Slot[N: Usize] { Full(Kept[N]), Empty, } \
        verb kept[N: Usize]() -> Kept[N] { return Kept[N] { bytes: Buffer[8], n: 1, }; } \
        verb eat[N: Usize](dat k: Kept[N]) -> Int { return k.n; }";
    for (parameters, result, body, expected) in [
        ("dat o: Out[M]", "Kept[M]", "return o.k;", "accepted"),
        ("dat o: Out[M]", "Kept[8]", "return o.k;", "E1026"),
        ("dat o: Out[M]", "Int", "return eat[M](k: dat o.k);", "accepted"),
        ("dat o: Out[M]", "Int", "return eat[8](k: dat o.k);", "E1025"),
        ("dat k: Kept[M]", "Out[M]", "return Out[M] { k: k, };", "accepted"),
        ("dat k: Kept[8]", "Out[M]", "return Out[M] { k: k, };", "E1033"),
        ("dat k: Kept[M]", "Slot[M]", "return Slot[M].Full(k);", "accepted"),
        ("dat k: Kept[8]", "Slot[M]", "return Slot[M].Full(k);", "E1043"),
        (
            "dat s: Slot[M]",
            "Kept[M]",
            "return case dat s { Slot.Full(k) => k, Slot.Empty => kept[M](), };",
            "accepted",
        ),
        (
            "dat s: Slot[M]",
            "Int",
            "return case dat s { Slot.Full(k) => eat[M](k: dat k), Slot.Empty => 0, };",
            "accepted",
        ),
    ] {
        let source = format!("{TYPES} verb f[M: Usize]({parameters}) -> {result} {{ {body} }}");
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

/// A type takes the same numbers as a verb, and each number gives a type of its own.
/// REQ-TYPE-0082
#[test]
fn a_type_takes_every_number_that_a_usize_holds() {
    const BOX: &str = "struct Box[N: Usize] { erg kept: Buffer, }";
    for number in ["4294967296", "18446744073709551615"] {
        for (given, expected) in [(number, "accepted"), ("0", "E1027"), ("4294967297", "E1027")] {
            let source = format!(
                "{BOX} struct Out {{ erg o: Option[Box[{number}]], }} \
                 verb main() -> Int {{ erg b: Box[{number}] = Box[{given}] {{ kept: Buffer[1], }}; return 0; }}"
            );
            assert_outcome(&source, &source, expected);
        }
    }
}

/// The storage of an arena is a value, so its limit is the one of a value.
/// REQ-TYPE-0038, REQ-TYPE-0082
#[test]
fn an_arena_whose_capacity_takes_more_than_32_bits_is_a_value_that_is_too_large() {
    for (capacity, expected) in [
        ("1024", "accepted"),
        ("4294967295", "E1170"),
        ("4294967296", "E1170"),
        ("18446744073709551616", "E1076"),
    ] {
        let source = format!("verb main() -> Int {{ erg a = Arena[{capacity}](); return 1; }}");
        assert_outcome(&source, &source, expected);
    }
}

/// A capacity that is larger than any array has is rejected however it is written, and also when a
/// const parameter gives it to elements that take no bytes.
/// REQ-TYPE-0083
#[test]
fn an_array_has_no_more_elements_than_its_layout_counts() {
    const NONE: &str = "struct None { } struct Box[N: Usize] { erg a: Array[None, N], } \
                        verb made[N: Usize]() -> Int { erg a = Array[None, N](); return 1; }";
    for (capacity, expected) in [("4294967295", "accepted"), ("4294967296", "E1083")] {
        for body in [
            format!("verb f(abs a: Array[None, {capacity}]) -> Int {{ return 1; }}"),
            format!(
                "const MANY: Usize = {capacity}; verb f() -> Int {{ erg a = Array[None, MANY](); return 1; }}"
            ),
            format!("verb f(abs b: Option[Box[{capacity}]]) -> Int {{ return 1; }}"),
            format!("verb f() -> Int {{ return made[{capacity}](); }}"),
        ] {
            let source = format!("{NONE} {body}");
            assert_outcome(&source, &source, expected);
        }
    }
}
