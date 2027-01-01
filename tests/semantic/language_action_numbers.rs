//! What an action of the language takes for a number and for a value that it observes: the type
//! decides, not the form that computed it (ADR-0119, ADR-0134).
use crate::explicit_receiver_parity::assert_outcome;

/// Checks `main` with a buffer `b`, an array `a` of eight numbers and `x: number`.
fn assert_statements(number: &str, statements: &str, expected: &str) {
    let label = format!("x: {number}: {statements}");
    let source = format!(
        "verb main() -> Int {{ erg b = Buffer[8]; erg a = Array[Int, 8](); erg x: {number} = 5; \
         {statements} return 0; }}"
    );
    assert_outcome(&label, &source, expected);
}

/// The five ways to compute a number of the type of `x`.
const FORMS: [&str; 5] = ["x", "x + 0", "(x)", "if a[0] == 0 { x } else { x }", "copy(value: x)"];

/// REQ-TYPE-0086
/// GitHub issue #329
/// GitHub issue #354
#[test]
fn a_length_and_a_position_of_a_buffer_are_an_int() {
    for (number, expected) in [
        ("Int", "accepted"),
        ("u8", "E1021"),
        ("i32", "E1021"),
        ("i64", "E1021"),
        ("Usize", "E1021"),
        ("u128", "E1021"),
    ] {
        for form in FORMS {
            for statement in [
                format!("erg made = Buffer[{form}];"),
                format!("abs v = ref raw_slice(buffer: abs b, start: {form}, length: 1);"),
                format!("abs v = ref raw_slice(buffer: abs b, start: 0, length: {form});"),
            ] {
                assert_statements(number, &statement, expected);
            }
        }
        let converted = "erg made = Buffer[x as Int]; \
             abs v = ref raw_slice(buffer: abs b, start: x as Int, length: x as Int);";
        assert_statements(number, converted, "accepted");
    }
    for (length, expected) in
        [("3", "accepted"), ("3u8", "E1021"), ("size_of[u64]()", "E1021"), ("true", "E1021")]
    {
        assert_statements("Int", &format!("erg made = Buffer[{length}];"), expected);
    }
}

/// REQ-TYPE-0086
/// GitHub issue #365
#[test]
fn a_bound_of_the_range_of_crc32_is_an_integer() {
    for number in ["Int", "u8", "i32", "i64", "Usize"] {
        for form in FORMS {
            for range in [format!("start: 0, end: {form}"), format!("start: {form}, end: 8")] {
                let statement = format!("erg r = crc32(buffer: abs b, {range});");
                assert_statements(number, &statement, "accepted");
            }
        }
    }
    for (end, expected) in
        [("buffer_length(buffer: abs b)", "accepted"), ("true", "E1021"), ("1.5", "E1021")]
    {
        let statement = format!("erg r = crc32(buffer: abs b, start: 0, end: {end});");
        assert_statements("Int", &statement, expected);
    }
}

/// A checksum is a number that an `Int` does not hold, so a place of another type than `i64` gets
/// it by a conversion.
/// REQ-TYPE-0105
#[test]
fn a_checksum_is_an_i64() {
    let checksum = "crc32(buffer: abs b, start: 0, end: 8)";
    for (number, statement, expected) in [
        ("i64", format!("x = {checksum};"), "accepted"),
        ("i64", format!("erg sum = x + {checksum};"), "accepted"),
        ("Int", format!("x = {checksum};"), "E1027"),
        ("Int", format!("erg sum = x + {checksum};"), "E1140"),
        ("Int", format!("x = {checksum} as Int;"), "accepted"),
        ("u32", format!("x = {checksum} as u32;"), "accepted"),
        ("u32", format!("x = {checksum};"), "E1027"),
    ] {
        assert_statements(number, &statement, expected);
    }
}

/// The numbers of `crc32_matches` and of `validate_fixed_frame` are judged as the range of `crc32`
/// is, the number that is compared too.
/// REQ-TYPE-0086
/// GitHub issue #381
#[test]
fn a_number_of_a_checksum_or_a_frame_is_an_integer() {
    let matches = |start: &str, end: &str, expected: &str| {
        format!(
            "erg r = crc32_matches(buffer: abs b, start: {start}, end: {end}, expected: {expected});"
        )
    };
    let frame = |number: &str| {
        format!(
            "erg r = validate_fixed_frame(buffer: abs b, little: {number}, version_offset: {number}, \
             expected_version: {number}, payload_offset: {number}, payload_length: {number}, \
             checksum_start: {number}, checksum_end: {number}, checksum_offset: {number});"
        )
    };
    for number in ["Int", "u8", "i32", "i64", "Usize"] {
        for form in FORMS {
            for statement in [
                matches(form, "8", "0"),
                matches("0", form, "0"),
                matches("0", "8", form),
                frame(form),
            ] {
                assert_statements(number, &statement, "accepted");
            }
        }
    }
    let checksum = "crc32(buffer: abs b, start: 0, end: 8)";
    for (number, code) in [(checksum, "accepted"), ("-1", "accepted"), ("true", "E1021")]
        .into_iter()
        .chain([("1.5", "E1021"), ("b", "E1021"), ("missing", "E1003")])
    {
        assert_statements("Int", &matches("0", "8", number), code);
        assert_statements("Int", &frame(number), code);
    }
}

/// A literal without a suffix is an `Int` as an argument of an action of the language, so one that
/// no `Int` holds is no such argument. The suffix gives the wider number.
/// REQ-TYPE-0091
/// GitHub issue #390
#[test]
fn a_literal_that_an_action_takes_fits_an_int() {
    let frame = [
        "little",
        "version_offset",
        "expected_version",
        "payload_offset",
        "payload_length",
        "checksum_start",
        "checksum_end",
        "checksum_offset",
    ];
    let with_literal = |action: &str, parameters: &[&str], place: &str, literal: &str| {
        let numbers = parameters
            .iter()
            .map(|name| format!(", {name}: {}", if *name == place { literal } else { "0" }));
        format!("erg r = {action}{});", numbers.collect::<String>())
    };
    for (literal, expected) in [
        ("2147483647", "accepted"),
        ("-2147483648", "accepted"),
        ("2147483648", "E1068"),
        ("-2147483649", "E1068"),
        ("(4294967297)", "E1068"),
        ("0x100000001", "E1068"),
        ("4294967297i64", "accepted"),
        ("4294967297u64", "accepted"),
        ("3421780262u32", "accepted"),
    ] {
        let byte = with_literal("append(handle: ins b", &["byte"], "byte", literal);
        assert_statements("Int", &byte, expected);
        for (action, parameters) in [
            ("crc32", &["start", "end"][..]),
            ("crc32_matches", &["start", "end", "expected"]),
            ("validate_fixed_frame", &frame),
        ] {
            for place in parameters {
                let action = format!("{action}(buffer: abs b");
                let statement = with_literal(&action, parameters, place, literal);
                assert_statements("Int", &statement, expected);
            }
        }
    }
}

/// A bound of `raw_slice` and the value of `copy` are such a literal too. The suffix, or the type of
/// a binding, gives a wider number to copy.
/// REQ-TYPE-0091
/// GitHub issue #394
#[test]
fn a_literal_that_is_copied_or_bounds_a_view_fits_an_int() {
    for (literal, expected) in [
        ("2147483647", "accepted"),
        ("-2147483648", "accepted"),
        ("2147483648", "E1068"),
        ("-2147483649", "E1068"),
        ("(4294967297)", "E1068"),
        ("0x100000001", "E1068"),
    ] {
        for statement in [
            "abs v = ref raw_slice(buffer: abs b, start: @, length: 1);",
            "abs v = ref raw_slice(buffer: abs b, start: 0, length: @);",
            "erg y = copy(value: @);",
            "erg y = copy(value: abs @);",
            "println(value: copy(value: copy(value: @)));",
            "erg y = copy(value: @) as i64;",
        ] {
            assert_statements("Int", &statement.replace('@', literal), expected);
        }
    }
    for value in ["4294967297i64", "abs x", "x", "x + 4294967297"] {
        assert_statements("i64", &format!("erg y: i64 = copy(value: {value});"), "accepted");
    }
}

/// REQ-TYPE-0086
#[test]
fn a_constant_parameter_sizes_a_buffer_as_an_int() {
    for (length, expected) in [("N", "E1021"), ("N + 1", "E1021"), ("N as Int", "accepted")] {
        let source = format!(
            "verb size[N: Usize](abs a: Array[Int, N]) -> Int {{ erg b = Buffer[{length}]; \
             return buffer_length(buffer: abs b); }} \
             verb main() -> Int {{ erg a = Array[Int, 3](); return size(a: abs a); }}"
        );
        assert_outcome(length, &source, expected);
    }
}

/// REQ-TYPE-0086, REQ-STD-0004, REQ-STD-0017
#[test]
fn the_console_writes_every_integer_of_up_to_64_bits() {
    for (number, expected) in
        [("Int", "accepted"), ("u8", "accepted"), ("i64", "accepted"), ("Usize", "accepted")]
            .into_iter()
            .chain([("u7", "accepted"), ("u128", "E1139"), ("i128", "E1139")])
    {
        for form in FORMS {
            for callee in ["println", "eprint"] {
                assert_statements(number, &format!("{callee}(value: {form});"), expected);
                assert_statements(number, &format!("{callee}(int: {form});"), expected);
                assert_statements(number, &format!("{callee}({form});"), "E1021");
            }
        }
    }
    for value in ["1.5", "abs a", "Array[Int, 2]()"] {
        assert_statements("Int", &format!("println(value: {value});"), "E1021");
    }
}

/// `erg` and `dat` written for what an action observes ask for its type, so a fault of the
/// argument itself comes first; `ins` never fits.
/// REQ-OWN-0088, REQ-COPY-0028
#[test]
fn a_role_that_only_a_value_takes_is_judged_after_the_argument() {
    let declarations = "verb eat(dat b: Buffer) -> Int { return buffer_length(buffer: abs b); } \
        role Five { verb five(erg self: Self) -> Int; } \
        perform Five for Int { verb five(erg self: Int) -> Int { return 5; } }";
    for (statement, expected) in [
        ("erg r = copy(value: dat five(self: 3));", "accepted"),
        ("erg r = copy(value: dat x) + copy(value: erg x);", "accepted"),
        ("erg r = copy(value: dat missing);", "E1003"),
        ("erg r = buffer_length(buffer: dat missing);", "E1003"),
        ("erg n = eat(b: dat b); erg r = buffer_length(buffer: dat b);", "E1005"),
        ("erg r = buffer_length(buffer: dat b);", "E1016"),
        ("erg r = buffer_length(buffer: erg b);", "E1016"),
        ("erg r = buffer_length(buffer: ins missing);", "E1016"),
        ("erg r = copy(value: ins x);", "E1016"),
        ("erg r = crc32(buffer: dat b, start: missing, end: 1);", "E1003"),
    ] {
        let source = format!(
            "{declarations} verb main() -> Int {{ erg b = Buffer[8]; erg x = 5; {statement} \
             return 0; }}"
        );
        assert_outcome(statement, &source, expected);
    }
}

/// What an action of the language made is a value with a type, so an arena takes it.
/// REQ-CG-0079
#[test]
fn an_arena_takes_the_result_of_an_action_of_the_language() {
    for value in ["buffer_length(buffer: abs b)", "copy(value: x)", "size_of[u32]()"] {
        let statements =
            format!("erg pool = Arena[64](); abs p = ref place(arena: ins pool, value: {value});");
        assert_statements("Int", &statements, "accepted");
    }
}

/// A type parameter with the name of a type that is `meta copy` is no such type.
/// REQ-TYPE-0081, REQ-COPY-0004
#[test]
fn a_type_parameter_with_the_name_of_a_copy_type_is_not_copied() {
    for (parameters, expected) in [("", "accepted"), ("[Point]", "E1021"), ("[T]", "accepted")] {
        let source = format!(
            "meta copy struct Point {{ n: Int, }} \
             verb twin{parameters}(abs x: Point) -> Point {{ return copy(value: abs x); }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(parameters, &source, expected);
    }
}
