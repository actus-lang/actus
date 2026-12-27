//! Verbs and methods with the name of a constructor or of an action of the language. The form of
//! a call says which action it is, and the call has the type of what that action makes.
use crate::explicit_receiver_parity::assert_outcome;

/// A verb named like a type of the language leaves the constructor of the type as it is: what
/// `Buffer[4]` makes is never taken for the result of the verb. `Array`
/// and `Arena` are no names of a verb.
/// REQ-MOD-0031
#[test]
fn a_constructor_makes_its_own_type_beside_a_verb_of_its_name() {
    let results = [("Int", "3"), ("Bool", "true"), ("String", "\"three\"")];
    for (constructor, verb) in [("Buffer[4]", "Buffer")] {
        for (result, value) in results {
            let given = match result {
                "Bool" => "println(bool: held);",
                "Int" => "println(int: held);",
                _ => "println(string: abs held);",
            };
            for (made, expected) in [(constructor, "E1021"), (&*format!("{verb}()"), "accepted")] {
                let source = format!(
                    "verb {verb}() -> {result} {{ return {value}; }} \
                     verb main() -> Int {{ erg held = {made}; {given} return 0; }}"
                );
                assert_outcome(&source, &source, expected);
            }
        }
        let source = format!(
            "verb {verb}() -> Int {{ return 3; }} \
             verb main() -> Int {{ erg b = Buffer[{constructor}]; return 0; }}"
        );
        assert_outcome(&source, &source, "E1021");
    }
}

/// A method may have the name of an action of the language. A call that names its receiver is the
/// method, and it has the result of the method.
/// REQ-MOD-0031
#[test]
fn a_method_named_like_an_action_has_its_own_result() {
    for method in ["append", "buffer_length", "crc32", "copy", "size_of", "print", "println"] {
        for (use_of_it, expected) in [
            ("println(string: abs said);", "accepted"),
            ("println(int: said);", "E1021"),
            ("erg n: Int = said;", "E1027"),
        ] {
            let source = format!(
                "struct Log {{ n: Int, }} role Tell {{ verb {method}(abs self: Self) -> String; }} \
                 perform Tell for Log {{ verb {method}(abs self: Log) -> String {{ return \"a\"; }} }} \
                 verb main() -> Int {{ erg log = Log {{ n: 1, }}; \
                 erg said = {method}(self: abs log); {use_of_it} return 0; }}"
            );
            assert_outcome(&source, &source, expected);
        }
    }
}

/// A struct or a pack has no variants, so nothing constructs one, whatever its name is: the verdicts
/// for a struct `Option` are the ones for a struct `Foo`.
/// REQ-TYPE-0093
/// GitHub issue #397
#[test]
fn a_struct_named_like_an_enum_has_no_constructors() {
    let shapes = [
        "struct # { a: Int, }",
        "struct #[T] { a: T, }",
        "struct #[T, E] { a: T, b: E, }",
        "pack # { erg storage: u8; layout little; fields { erg low: u4 at 0; abs high: u4 at 4; } }",
    ];
    for (statement, expected) in [
        ("erg x = #.Some(4);", "E1152"),
        ("erg x = #[Int].Some(4);", "E1152"),
        ("erg x = #[Int, Int].Ok(1);", "E1152"),
        ("erg x = #.Err(1);", "E1152"),
        ("#[Int].Nope(4);", "E1152"),
        ("println(int: #.Some(4));", "E1152"),
        ("erg x = #.None;", "E1031"),
        ("erg x = #[Int].None;", "E1031"),
        ("println(bool: #.None == #.None);", "E1031"),
        ("println(int: 1);", "accepted"),
    ] {
        for (shape, name) in shapes.iter().flat_map(|shape| ENUMS.map(|name| (*shape, name))) {
            let source = format!("{shape} verb main() {{ {statement} }}").replace('#', name);
            assert_outcome(&source, &source, expected);
        }
    }
}

/// The names of the enums of the language, and one that no enum has.
const ENUMS: [&str; 4] = ["Foo", "Option", "Result", "SerializationError"];

/// In a generic verb the name is the type parameter, also when an instance of the verb is one of the
/// enum that has the name.
/// REQ-TYPE-0093, REQ-TYPE-0081
/// GitHub issue #397
#[test]
fn a_type_parameter_named_like_an_enum_has_no_constructors() {
    for (parameter, variant, expected) in [
        ("Mode", "Mode.On", "E1031"),
        ("Mode", "Mode.Set(4)", "E1152"),
        ("T", "T.On", "E1031"),
        ("T", "T.Set(4)", "E1152"),
        ("T", "Mode.On", "accepted"),
        ("T", "Mode.Set(4)", "accepted"),
    ] {
        for argument in ["4", "abs mode"] {
            let source = format!(
                "enum Mode {{ On, Set(Int), }} verb same(abs m: Mode) -> Int {{ return 1; }} \
                 verb f[{parameter}](abs x: {parameter}) {{ erg y = {variant}; }} \
                 verb main() -> Int {{ erg mode = Mode.On; f(x: {argument}); \
                 return same(m: abs mode); }}"
            );
            assert_outcome(&source, &source, expected);
        }
    }
}

/// REQ-TYPE-0093, REQ-TYPE-0015
/// GitHub issue #397
#[test]
fn an_enum_named_like_one_of_the_language_keeps_its_own_constructors() {
    for (constructor, expected) in
        [("B(4)", "accepted"), ("A", "accepted"), ("Some(4)", "E1040"), ("None", "E1040")]
    {
        for name in ENUMS {
            let source = format!(
                "enum {name} {{ A, B(Int), }} verb main() {{ erg x = {name}.{constructor}; \
                 println(bool: case abs x {{ {name}.A => true, {name}.B(_) => false, }}); }}"
            );
            assert_outcome(&source, &source, expected);
        }
    }
}
