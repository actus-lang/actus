//! The place that reads a constant judges the type that the constant declares, as it judges the
//! type of an owner (REQ-CG-0062 in ADR-0148): `actus check`, which puts the value of the constant
//! in the place of its name, and `actus test`, which first judges the name, give one verdict, and
//! the accepted reads run on every back end that is built in, under valgrind.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// What stands in the library of the project beside the constant `LIMIT`.
const DECLARATIONS: &str = "struct Held { v: u16, } verb taken(dat v: u16) { println(int: v); } ";

/// Each place that receives a value, as the statements of a verb `-> u16` that owns
/// `held: u16`, with the code of a value of another type there.
const PLACES: [(&str, &str, &str); 13] = [
    ("return", "return LIMIT;", "E1026"),
    ("owner", "erg v: u16 = LIMIT; return v;", "E1027"),
    ("assignment", "erg v = held; v = LIMIT; return v;", "E1027"),
    ("field", "erg h = Held { v: LIMIT, }; return h.v;", "E1033"),
    ("argument", "taken(v: dat LIMIT); return held;", "E1025"),
    ("payload", "erg o = Option[u16].Some(LIMIT); drop(o); return held;", "E1043"),
    ("element", "erg a = Array[u16, 2](); a[0] = LIMIT; return a[0];", "E1087"),
    ("operand", "return held + LIMIT;", "E1140"),
    ("comparison", "if LIMIT == held { return 1; } return held;", "E1140"),
    ("start of a range", "for erg i in LIMIT .. 9 { erg v: u16 = i; } return held;", "E1027"),
    ("arm beside a value", "return case held { 0 => LIMIT, _ => held, };", "E1025"),
    ("arm beside a literal", "return case held { 0 => LIMIT, _ => 2, };", "E1025"),
    ("block arm", "return case held { 0 => { LIMIT; }, _ => { 2; }, };", "E1025"),
];

/// The first error code that `actus` prints for `arguments` in `directory`, or `None` when it
/// accepts the program.
fn code(directory: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(arguments)
        .current_dir(directory)
        .env("NO_COLOR", "1")
        .output()
        .expect("run actus");
    if output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned()
        + &String::from_utf8_lossy(&output.stdout);
    let start = stderr.find("error[").unwrap_or_else(|| panic!("no error code: {stderr}"));
    Some(stderr[start + 6..start + 11].to_owned())
}

/// The verdicts of `actus check` and of `actus test` on a verb `-> u16` with `statements` that
/// reads `LIMIT`, a constant of `type_name` with the value `value`.
fn verdicts((type_name, value): (&str, &str), statements: &str) -> [Option<String>; 2] {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let root =
        &std::env::temp_dir().join(format!("actus-constant-types-{}-{number}", std::process::id()));
    for directory in ["src/lib", "tests"] {
        fs::create_dir_all(root.join(directory)).expect("create a directory");
    }
    let constant = format!("const LIMIT: {type_name} = {value};\n");
    let reader = format!("{DECLARATIONS}verb read(erg held: u16) -> u16 {{ {statements} }}\n");
    for (path, source) in [
        (
            "Actus.toml",
            "[package]\nname = \"limits\"\nversion = \"0.1.0\"\nedition = \"alpha\"\n".to_owned(),
        ),
        (
            "src/main.act",
            format!("{constant}{reader}verb main() -> Int {{ return read(held: 1) as Int; }}\n"),
        ),
        ("src/lib/lib.act", "open limits;\n".to_owned()),
        ("src/lib/limits.act", format!("open {constant}")),
        (
            "tests/reads.act",
            format!(
                "import {{ open lib }};\n{reader}meta test\nverb reads() -> Int {{ \
                 erg v = read(held: 1); return 0; }}\n"
            ),
        ),
    ] {
        fs::write(root.join(path), source).expect("write a source");
    }
    let found = [code(root, &["check", "src/main.act"]), code(root, &["test"])];
    fs::remove_dir_all(root).expect("remove the project");
    found
}

/// REQ-CG-0062, REQ-TYPE-0069
#[test]
fn a_read_of_a_constant_is_judged_by_the_type_that_the_constant_declares() {
    for (label, statements, expected) in PLACES {
        assert_eq!(verdicts(("u16", "3"), statements), [None, None], "a u16 in: {label}");
        for other in [("Int", "3"), ("Int", "-3"), ("u8", "3"), ("Usize", "3")] {
            let expected = Some(expected.to_owned());
            let found = verdicts(other, statements);
            assert_eq!(found, [expected.clone(), expected], "a constant {other:?} in: {label}");
        }
    }
}

/// Constants whose literal the type of the place alone would not give the declared type.
const READS: &str = r#"
const HALF: f32 = 1.5;
const FULL: u32 = 4294967295;
const LOW: i8 = -128;
const COUNT: Usize = 3;
const STEP: u8 = 2;
struct Held { v: f32, }
verb same(erg a: f32, erg b: f32) -> Int { if a == b { return 1; } return 0; }
verb picked(erg c: Int) -> u8 { return case c { 0 => STEP, 1 => { STEP + 1; }, _ => 200, }; }
verb main() -> Int {
    erg h = Held { v: HALF, };
    erg other: f32 = 0.5;
    println(int: same(a: h.v, b: HALF) + same(a: other, b: HALF));
    println(int: FULL);
    println(int: LOW);
    erg low = LOW;
    if low == LOW { println(int: 1); }
    erg cells = Array[u8, COUNT]();
    for erg i: Usize in 0 .. COUNT { cells[i] = STEP; }
    println(int: (cells[0] + cells[2]) as Int);
    println(int: (picked(c: 0) as Int) * 1000000 + (picked(c: 1) as Int) * 1000 + (picked(c: 2) as Int));
    return 0;
}
"#;

/// The sign before the name of a constant is an action on its value, and 0 has a result in an
/// unsigned type.
/// REQ-CG-0062
#[test]
fn a_constant_under_a_sign_is_judged_by_its_value() {
    let source = "
const NONE: u8 = 0;
const SAME: Usize = -(ALIAS);
const ALIAS: Usize = 0;
const LOW: i8 = -5;
verb main() -> Int {
    erg a = -NONE;
    println(int: a as Int);
    println(int: SAME as Int);
    println(int: -(-NONE) as Int + 7);
    println(int: -LOW as Int);
    return 0;
}
";
    assert_prints("constant-signs", source, "0 0 7 5");
    for (value, expected) in [("0", None), ("1", Some("E1138")), ("65535", Some("E1138"))] {
        let expected = expected.map(str::to_owned);
        let found = verdicts(("u16", value), "return -LIMIT;");
        assert_eq!(found, [expected.clone(), expected], "the constant {value}");
    }
}

/// The sign before a constant is judged as `0 - LIMIT` is, for a signed type as for an unsigned one:
/// the check reports a result that the type does not hold, also inside a larger expression and for a
/// constant whose value is computed.
///
/// GitHub issue #346.
/// REQ-CG-0062
#[test]
fn a_sign_before_a_constant_is_a_subtraction_from_zero() {
    for (type_name, value, overflows) in [
        ("i8", "-128", true),
        ("i8", "-127", false),
        ("i8", "127", false),
        ("i8", "-100i8 - 28i8", true),
        ("u8", "100u8 + 28u8", true),
        ("u8", "3u8 - 3u8", false),
        ("Int", "-2147483648", true),
        ("i64", "-9223372036854775808", true),
        ("i3", "-4", true),
    ] {
        let expected = overflows.then(|| "E1138".to_owned());
        for value_of_limit in ["-LIMIT", "-(LIMIT)", "(-LIMIT) / 2", "2 / (1 + -LIMIT / 2)"] {
            let statements = format!("erg x = {value_of_limit}; return held;");
            let found = verdicts((type_name, value), &statements);
            let label = format!("{value_of_limit} of a {type_name} with {value}");
            assert_eq!(found, [expected.clone(), expected.clone()], "{label}");
        }
    }
}

/// A sign that is not the first one of a number is an action, and the check reports the result that
/// the type does not hold, wherever the numbers are written and whatever gives them their type.
///
/// GitHub issue #353: the check accepted each of these. The program stopped with an overflow, and
/// `-(-300) as i8` was 44.
/// REQ-CG-0077
#[test]
fn a_sign_whose_result_the_type_does_not_hold_is_rejected() {
    for statement in [
        "erg z = -(-128i8);",
        "erg z: i8 = -(-128);",
        "erg z = -(-(-128i8));",
        "erg z = -(-2147483648);",
        "erg z = -(-127i8 - 1i8);",
        "erg z = -(LIMIT - 1i8);",
        "erg z = -(-64i8 * 2i8);",
        "erg z = -(1u8 + 0u8);",
        "erg z = 1i8 + -(-128);",
        "erg z = -(-128) as i8;",
        "erg z = -(-300) as i8;",
        "erg z = -(-200) as u8;",
    ] {
        let found = verdicts(("i8", "-127"), &format!("{statement} return held;"));
        let expected = Some("E1138".to_owned());
        assert_eq!(found, [expected.clone(), expected], "{statement}");
    }
    let source = "
const LOW: i8 = -127;
verb main() -> Int {
    erg a: i8 = -(-127);
    println(int: a as Int);
    println(int: -(-(-128i8 + 1i8)) as Int);
    println(int: -(LOW + 7i8) as Int);
    println(int: -(1u8 - 1u8) as Int);
    erg wide: i64 = -(-2147483648);
    println(int: wide);
    println(int: -(-2147483648) as i64);
    return 0;
}
";
    assert_prints("signs-that-fit", source, "127 -127 120 0 2147483648 2147483648");
}

/// An action of the language that asks for the type of the value it is given takes a constant as it
/// takes an owner of that type: the length of a `Buffer`, what `println` writes and the bounds of a
/// view.
///
/// GitHub issue #247.
/// REQ-TYPE-0078
#[test]
fn an_action_of_the_language_takes_a_constant_as_a_value_of_its_type() {
    let accepted = [
        ("Int", "4", "erg b = Buffer[LIMIT]; drop(b);"),
        ("Int", "4", "erg b = Buffer[LIMIT + 1]; drop(b);"),
        ("Int", "4", "println(int: LIMIT);"),
        ("Bool", "true", "println(bool: LIMIT);"),
        ("u8", "4", "println(int: LIMIT);"),
    ];
    for (type_name, value, statement) in accepted {
        let found = verdicts((type_name, value), &format!("{statement} return held;"));
        assert_eq!(found, [None, None], "{statement} with a {type_name}");
    }
    let rejected = [
        ("Bool", "true", "erg b = Buffer[LIMIT]; drop(b);", "E1021"),
        ("u8", "4", "erg b = Buffer[LIMIT]; drop(b);", "E1021"),
        ("Int", "4", "println(bool: LIMIT);", "E1021"),
    ];
    for (type_name, value, statement, expected) in rejected {
        let found = verdicts((type_name, value), &format!("{statement} return held;"));
        let expected = Some(expected.to_owned());
        assert_eq!(found, [expected.clone(), expected], "{statement} with a {type_name}");
    }
}

/// REQ-CG-0062, REQ-CG-0061
#[test]
fn a_constant_runs_with_the_type_that_it_declares() {
    assert_prints("constant-types", READS, "1 4294967295 -128 1 4 2003200");
}
