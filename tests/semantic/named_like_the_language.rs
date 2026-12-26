//! Verbs and methods with the name of a constructor or of an action of the language. The form of
//! a call says which action it is, and the call has the type of what that action makes.
use crate::explicit_receiver_parity::assert_outcome;

/// A verb named like a type of the language leaves the constructor of the type as it is: what
/// `Arena[64]()` and `Array[Int, 3]()` make is never taken for the result of the verb.
/// REQ-MOD-0031
#[test]
fn a_constructor_makes_its_own_type_beside_a_verb_of_its_name() {
    let results =
        [("Int", "3"), ("Bool", "true"), ("Buffer", "Buffer[3]"), ("String", "\"three\"")];
    for (constructor, verb) in [("Arena[64]()", "Arena"), ("Array[Int, 3]()", "Array")] {
        for (result, value) in results {
            let given = match result {
                "Buffer" => "println(int: buffer_length(buffer: abs held));",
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
