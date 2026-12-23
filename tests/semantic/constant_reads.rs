//! A read of a constant has the type that the constant declares, also where the analysis has
//! to keep that type for a binding that writes none (REQ-CG-0049 in ADR-0148). The programs
//! here reach the analysis as they are written, with the constant read by its name: no earlier
//! pass has put the value of the constant in its place, as it is for the program of a test
//! file when its declarations are first judged.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The scalar types of a constant, each with a value of it.
const SCALARS: [(&str, &str); 12] = [
    ("Bool", "true"),
    ("Int", "41"),
    ("Usize", "42"),
    ("u8", "43u8"),
    ("u16", "44u16"),
    ("u32", "45u32"),
    ("u64", "46u64"),
    ("i8", "47i8"),
    ("i16", "48i16"),
    ("i32", "49i32"),
    ("i64", "50i64"),
    ("u128", "51u128"),
];

/// The code and message of the first error of `source`, or `None` if it is accepted.
fn judged(source: &str) -> Option<(String, String)> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

/// A program with the constant `LIMIT` of `type_name` whose `main` runs `statements`.
fn program(type_name: &str, value: &str, statements: &str) -> String {
    format!(
        "const LIMIT: {type_name} = {value}; \
verb seen(abs value: {type_name}) -> {type_name} {{ return value; }} \
verb kept(erg value: {type_name}) -> {type_name} {{ return value; }} \
verb main() -> Int {{ {statements} return 0; }}"
    )
}

/// REQ-CG-0049
#[test]
fn a_binding_without_a_written_type_has_the_type_of_the_constant_it_reads() {
    for (type_name, value) in SCALARS {
        for statements in [
            "erg held = LIMIT; erg got = kept(value: held);".to_owned(),
            format!("erg held = LIMIT; erg got: {type_name} = held;"),
            "erg held = LIMIT; erg got = seen(value: abs held);".to_owned(),
            "erg got = seen(value: abs LIMIT);".to_owned(),
            "erg got = kept(value: LIMIT);".to_owned(),
        ] {
            let source = program(type_name, value, &statements);
            assert_eq!(judged(&source), None, "{source}");
        }
    }
}

/// REQ-CG-0049
#[test]
fn a_binding_that_reads_a_constant_is_no_value_of_another_type() {
    for (type_name, value) in SCALARS {
        let other = if type_name == "u64" { "u32" } else { "u64" };
        let statements = format!("erg held = LIMIT; erg got: {other} = held;");
        let source = program(type_name, value, &statements);
        let (code, message) = judged(&source).unwrap_or_else(|| panic!("{source}: accepted"));
        assert_eq!(code, "E1027", "{source}: {message}");
        let expected = format!("expected `{other}`, found `{type_name}`");
        assert!(message.contains(&expected), "{source}: {message}");
    }
}

/// A binding can never have the name of a constant that is visible where it is declared, so
/// the name of a constant always reads the constant, and the type that a read of it keeps is
/// never the type of another value.
///
/// REQ-MOD-0030, REQ-CG-0049
#[test]
fn no_binding_takes_the_name_of_a_visible_constant() {
    let bodies = [
        "verb main() -> Int { erg LIMIT = \"text\"; return 0; }",
        "verb main() -> Int { erg LIMIT: Int = 300; return LIMIT; }",
        "struct Pair { n: Int, } verb main() -> Int { erg LIMIT = Pair { n: 4, }; return LIMIT.n; }",
        "verb f(erg LIMIT: Int) -> Int { return LIMIT; } verb main() -> Int { return 0; }",
        "verb main() -> Int { erg t: Int = 0; for erg LIMIT: Int in 0..300 { t = t + LIMIT; } \
         return t; }",
        "verb main() -> Int { erg t: Int = 0; for erg LIMIT in 0..300 { t = t + LIMIT; } \
         return t; }",
        "verb main() -> Int { erg a = Array[Int, 4](); erg t: Int = 0; \
         for erg LIMIT in a { t = t + a[LIMIT]; } return t; }",
        "verb main() -> Int { erg o: Option[Int] = Option[Int].Some(300); \
         return case dat o { Option.Some(LIMIT) => LIMIT, Option.None => 0, }; }",
    ];
    for body in bodies {
        let source = format!("const LIMIT: u8 = 3; {body}");
        let (code, message) = judged(&source).unwrap_or_else(|| panic!("{source}: accepted"));
        assert_eq!(code, "E1002", "{source}: {message}");
        assert!(message.contains("`LIMIT`"), "{source}: {message}");
    }
}

/// A constant has no owner, so an action that takes it, observes it or reads it in a guard finds
/// a value and no undeclared name. The const generic parameter `N` is the same.
/// REQ-OWN-0119
#[test]
fn a_constant_is_a_value_for_every_action_that_takes_part_with_it() {
    let verbs = "struct Q { n: Int, } \
                 verb take(dat value: TYPE) -> Int { return 0; } \
                 verb same[T](dat value: T) -> T { return value; } \
                 verb by(abs self: Q, dat value: TYPE) -> Int { return self.n; } \
                 verb seen(abs value: TYPE) -> Int { return 0; } ";
    let actions = [
        "take(value: NAME);",
        "take(value: dat NAME);",
        "take(value: (NAME));",
        "erg got = same(value: NAME);",
        "erg q = Q { n: 1, }; by(self: abs q, value: NAME);",
        "abs view = ref NAME;",
        "abs view: TYPE = ref (NAME);",
        "erg n = case 0 { 0 if NAME == NAME => 1, _ => 2, };",
        "erg n = case 0 { 0 if seen(value: abs NAME) == 0 => 1, _ => 2, };",
    ];
    for action in actions {
        for (type_name, value) in SCALARS {
            let statements = action.replace("NAME", "LIMIT").replace("TYPE", type_name);
            let source = format!(
                "const LIMIT: {type_name} = {value}; {} verb main() -> Int {{ {statements} return 0; }}",
                verbs.replace("TYPE", type_name)
            );
            assert_eq!(judged(&source), None, "{source}");
        }
        let statements = action.replace("NAME", "N").replace("TYPE", "Usize");
        let source = format!(
            "{} verb run[N: Usize](abs cells: Array[Int, N]) {{ {statements} }} \
             verb main() -> Int {{ return 0; }}",
            verbs.replace("TYPE", "Usize")
        );
        assert_eq!(judged(&source), None, "{source}");
    }
}

/// What is no participant cannot be taken apart, and a name that nothing declares stays
/// undeclared.
/// REQ-OWN-0119
#[test]
fn a_constant_is_no_subject_that_a_case_takes_and_an_unknown_name_is_no_constant() {
    for (statements, code) in [
        ("erg n = case dat LIMIT { _ => 1, };", "E1050"),
        ("erg n = case abs LIMIT { _ => 1, };", "E1050"),
        ("kept(value: LIMITS);", "E1003"),
        ("abs view = ref LIMITS;", "E1003"),
        ("erg n = case 0 { 0 if LIMITS == 1 => 1, _ => 2, };", "E1003"),
    ] {
        let source = program("Int", "4", statements);
        assert_eq!(judged(&source).map(|(code, _)| code).as_deref(), Some(code), "{source}");
    }
}
