//! The type of a `case` whose value a place receives is the type that its
//! arms agree on, like the type of an `if`, and the place judges it as it
//! judges the type of any expression (ADR-0148). The value of a block arm is
//! the expression that ends it, also when it is written with a `;`.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct Holder { n: Int, } enum Kind { One(Int), Zero, } \
verb take(erg n: Int) -> Int { return n; } verb note() { } ";

/// The code and message of the first error of `body` after the prelude, or `None` if it is
/// accepted.
fn analyze_body(body: &str) -> Option<(String, String)> {
    let source = format!("{PRELUDE}{body}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

/// A verb with `c: Int` and `a: Bool` whose body is `statements`.
fn give(statements: &str) -> String {
    format!(
        "verb give(erg c: Int, erg a: Bool) -> Int {{ {statements} }} \
verb main() -> Int {{ return give(c: 0, a: true); }}"
    )
}

/// The places that receive a value of the type `Int`, each with the code of a value of
/// another type in it. `VALUE` stands for the value.
const PLACES: [(&str, &str); 7] = [
    ("erg n: Int = VALUE; return n;", "E1027"),
    ("erg n: Int = 1; n = VALUE; return n;", "E1027"),
    ("return take(n: VALUE);", "E1016"),
    ("return VALUE;", "E1026"),
    ("erg h = Holder { n: VALUE, }; return h.n;", "E1033"),
    ("erg k = Kind.One(VALUE); return 0;", "E1043"),
    ("erg r: Int = 1 + VALUE; return r;", "E1025"),
];

fn assert_rejected_in_every_place(label: &str, value: &str) {
    for (place, code) in PLACES {
        let body = give(&place.replace("VALUE", value));
        let (found, message) =
            analyze_body(&body).unwrap_or_else(|| panic!("{label}: {body}: must be rejected"));
        assert_eq!(found, code, "{label}: {body}: {message}");
        // The role mismatch of an argument (E1016) names the participant, not the types.
        let names = if code == "E1016" { "`n` in `take`" } else { "`String`" };
        assert!(message.contains(names), "{label}: {body}: {message}");
    }
}

/// The `if` is the reference: the place rejects it, and the `case` forms below get the same
/// code in the same place.
///
/// REQ-TYPE-0059
#[test]
fn an_if_whose_arms_agree_on_another_type_is_the_mismatch_of_the_place() {
    assert_rejected_in_every_place("if", "if a { \"t\" } else { \"u\" }");
}

/// REQ-TYPE-0059
#[test]
fn a_case_whose_arms_agree_on_another_type_is_the_mismatch_of_the_place() {
    assert_rejected_in_every_place("case", "case c { 0 => \"t\", _ => \"u\", }");
}

/// REQ-TYPE-0059, REQ-TYPE-0060
#[test]
fn a_case_whose_block_arms_agree_on_another_type_is_the_mismatch_of_the_place() {
    assert_rejected_in_every_place("block", "case c { 0 => { \"t\"; }, _ => { \"u\"; }, }");
}

/// REQ-TYPE-0059, REQ-TYPE-0061
#[test]
fn a_case_whose_arms_end_with_an_if_of_another_type_is_the_mismatch_of_the_place() {
    assert_rejected_in_every_place(
        "if tail",
        "case c { 0 => { if a { \"t\"; } else { \"u\"; } }, _ => \"v\", }",
    );
    assert_rejected_in_every_place(
        "if tail beside an arm that leaves",
        "case c { 0 => { if a { \"t\"; } else { \"u\"; } }, _ => { return 3; }, }",
    );
}

/// REQ-TYPE-0059
#[test]
fn a_case_whose_arms_agree_on_a_narrower_integer_is_the_mismatch_of_the_place() {
    let value = "case c { 0 => b, _ => d, }";
    for (place, code) in [(PLACES[0].0, "E1027"), (PLACES[2].0, "E1025"), (PLACES[4].0, "E1033")] {
        let statements = format!("erg b: u8 = 1; erg d: u8 = 2; {}", place.replace("VALUE", value));
        let (found, message) = analyze_body(&give(&statements)).expect("must be rejected");
        assert_eq!(found, code, "{statements}: {message}");
        assert!(message.contains("expected `Int`, found `u8`"), "{statements}: {message}");
    }
}

/// REQ-TYPE-0059
#[test]
fn a_case_whose_arms_agree_with_the_place_is_accepted_in_every_place() {
    for value in [
        "case c { 0 => 7, _ => 8, }",
        "case c { 0 => c, _ => c + 1, }",
        "case c { 0 => { c; }, _ => { 4; }, }",
        "case c { 0 => { if a { c; } else { 5; } }, _ => 6, }",
    ] {
        for (place, _) in PLACES {
            let body = give(&place.replace("VALUE", value));
            assert_eq!(analyze_body(&body), None, "{body}");
        }
    }
}

const BRANCHES: &str = "type mismatch for `branches` in `case`";

/// REQ-TYPE-0060
#[test]
fn the_value_of_a_block_arm_written_with_a_semicolon_is_compared_with_the_other_arms() {
    for statements in [
        "erg n: Int = case c { 0 => { \"t\"; }, _ => 3, }; return n;",
        "erg n: Int = case c { 0 => 3, _ => { \"t\"; }, }; return n;",
        "return case c { 0 => { \"t\"; }, _ => { a; }, };",
        "erg n = case c { 0 => { 4; }, _ => { \"t\"; }, }; return 0;",
        "return take(n: case c { 0 => { c; }, _ => { a; }, });",
    ] {
        let (code, message) = analyze_body(&give(statements)).expect("must be rejected");
        assert_eq!(code, "E1025", "{statements}: {message}");
        assert!(message.starts_with(BRANCHES), "{statements}: {message}");
    }
}

/// A statement `case` hands nothing over, so the expressions that end its arms are not
/// compared.
///
/// REQ-TYPE-0060
#[test]
fn the_arms_of_a_statement_case_are_not_compared() {
    let body = give("case c { 0 => { take(n: 1); }, _ => { note(); }, }; return 0;");
    assert_eq!(analyze_body(&body), None);
}

/// REQ-TYPE-0061
#[test]
fn an_inferred_case_takes_the_type_of_the_if_that_ends_its_only_arm_that_stays() {
    for statements in [
        "erg x = case c { 0 => { if a { 7; } else { 2; } }, _ => { return 0; }, }; return x + 1;",
        "erg x = case c { 0 => { return 0; }, _ => { if a { c; } else { 2; } }, }; return take(n: x);",
    ] {
        assert_eq!(analyze_body(&give(statements)), None, "{statements}");
    }
    let text = "erg x = case c { 0 => { if a { \"t\"; } else { \"u\"; } }, _ => { return 0; }, }; \
return x;";
    let (code, message) = analyze_body(&give(text)).expect("must be rejected");
    assert_eq!(code, "E1026", "{message}");
    assert!(message.contains("expected `Int`, found `String`"), "{message}");
}

/// REQ-TYPE-0062
#[test]
fn a_call_without_a_result_is_no_arm_of_a_case_that_ends_a_valued_arm() {
    let direct = "erg x: Int = case c { 1 => note(), _ => 4, }; return x;";
    let nested = "erg x: Int = case c { 0 => { case c { 1 => note(), _ => 4, }; }, _ => 3, }; \
return x;";
    let deep = "return case c { 0 => { case c { 1 => { case c { 2 => note(), _ => 5, }; }, \
_ => 4, }; }, _ => 3, };";
    for statements in [direct, nested, deep] {
        let (code, message) = analyze_body(&give(statements)).expect("must be rejected");
        assert_eq!(code, "E1141", "{statements}: {message}");
        assert!(message.starts_with("`note` returns nothing"), "{statements}: {message}");
    }
}

/// The conditionals that choose between `A` and `B`: a `case` with expression arms, a `case`
/// with block arms, an `if`, and a `case` whose block arm ends with an `if`.
const CHOICES: [&str; 4] = [
    "case c { 0 => A, _ => B, }",
    "case c { 0 => { A; }, _ => { B; }, }",
    "if a { A } else { B }",
    "case c { 0 => { if a { A; } else { B; } }, _ => B, }",
];

/// Positions that receive a value themselves and give it no type, each inside a place of
/// another integer type. `VALUE` stands for the conditional.
const UNTYPED_OPERANDS: [&str; 7] = [
    "erg x: u32 = ((VALUE) as u16) as u32; return 0;",
    "erg x: u8 = 1; x = ((VALUE) as u8); return 0;",
    "erg row = Array[u8, 400](); erg y: u8 = row[VALUE]; return 0;",
    "erg row = Array[u8, 400](); erg y: u8 = 1; y = row[VALUE]; return 0;",
    "erg y: u8 = case VALUE { 0 => 1, _ => 2, }; return 0;",
    "erg y: u8 = if (VALUE) == 1 { 1 } else { 2 }; return 0;",
    "erg h = Holder { n: 0, }; erg y: u8 = 1; h.n = (VALUE) + (y as Int); return 0;",
];

/// The body of `give` with the conditional `choice` of `first` and `second` at `position`.
fn operand(position: &str, choice: &str, first: &str, second: &str) -> String {
    let value = choice.replace('A', first).replace('B', second);
    give(&format!("erg p: Int = 7; erg u: u8 = 3; {}", position.replace("VALUE", &value)))
}

/// A conditional that is the operand of a cast, an index, a subject or a comparison is
/// received by that position. The type of the binding around it is not expected of its arms:
/// an `Int` owner and a literal that only an `Int` holds are values of it, whichever way the
/// arms are written.
///
/// REQ-TYPE-0063
#[test]
fn an_operand_conditional_is_not_typed_by_the_place_around_it() {
    for position in UNTYPED_OPERANDS {
        for choice in CHOICES {
            for (first, second) in [("p", "2"), ("300", "2"), ("-1", "2"), ("p", "p")] {
                let body = operand(position, choice, first, second);
                assert_eq!(analyze_body(&body), None, "{body}");
            }
        }
    }
}

/// An operand that leaves on every path hands nothing over, so no position rejects it for a
/// type that it does not have.
///
/// REQ-TYPE-0063
#[test]
fn an_operand_that_leaves_on_every_path_is_accepted_where_a_place_receives_the_result() {
    let leaving = "if a { return 2; } else { return 3; }";
    let nested = "case c { 0 => { return 4; }, _ => { if a { return 2; } else { return 3; } }, }";
    for operand in [leaving, nested] {
        for statements in [
            "erg x: u8 = (VALUE) as u8; return 0;",
            "erg v = Array[Int, 4](); return v[VALUE];",
            "erg v = Array[Int, 4](); return v[1 + (VALUE)];",
            "return case VALUE { 0 => 1, _ => 2, };",
        ] {
            let body = give(&statements.replace("VALUE", operand));
            assert_eq!(analyze_body(&body), None, "{body}");
        }
    }
}

/// The arms of such an operand are still held to their own rules: they agree on one type
/// (E1025 at the conditional), and a literal of an arm that no place types is an `Int`.
///
/// REQ-TYPE-0063, REQ-TYPE-0055, REQ-TYPE-0060
#[test]
fn the_arms_of_an_operand_conditional_agree_among_themselves() {
    for position in UNTYPED_OPERANDS {
        for choice in CHOICES {
            let body = operand(position, choice, "p", "u");
            let (code, message) =
                analyze_body(&body).unwrap_or_else(|| panic!("{body}: must be rejected"));
            assert_eq!(code, "E1025", "{body}: {message}");
            assert!(message.contains("`Int`") && message.contains("`u8`"), "{body}: {message}");

            let body = operand(position, choice, "9223372036854775808", "2");
            let (code, message) =
                analyze_body(&body).unwrap_or_else(|| panic!("{body}: must be rejected"));
            assert_eq!(code, "E1068", "{body}: {message}");
            assert!(message.contains("the range of `Int`"), "{body}: {message}");
        }
    }
}

/// An operand of an operator that computes a value of the type of its operands has the type
/// that the place expects of the operator, so a literal of an arm there is settled by it.
///
/// REQ-TYPE-0063, REQ-TYPE-0056
#[test]
fn an_operand_of_an_operator_takes_the_type_expected_of_the_operator() {
    for choice in CHOICES {
        let accepted = operand("erg x: u8 = u + (VALUE); return 0;", choice, "1", "2");
        assert_eq!(analyze_body(&accepted), None, "{accepted}");
        for position in ["erg x: u8 = u + (VALUE); return 0;", "erg x: u8 = -(VALUE); return 0;"] {
            let body = operand(position, choice, "300", "2");
            let (code, message) =
                analyze_body(&body).unwrap_or_else(|| panic!("{body}: must be rejected"));
            assert_eq!(code, "E1068", "{body}: {message}");
            assert!(message.contains("the range of `u8`"), "{body}: {message}");
        }
    }
}

/// An `if` that ends a block arm has the verdict of the same `if` written in the place: an
/// `Int` place does not make a `u8` arm and a literal arm agree, and a place of the type of
/// the typed arm settles the literal.
///
/// REQ-TYPE-0055
#[test]
fn an_if_that_ends_an_arm_is_judged_as_the_if_written_in_the_place() {
    let places = ["erg n: PLACE = VALUE; return 0;", "erg n: PLACE = 1; n = VALUE; return 0;"];
    for (place, accepted) in [("u8", true), ("Int", false), ("u16", false)] {
        for (first, second) in [("u", "7"), ("7", "u")] {
            let written = format!("if a {{ {first} }} else {{ {second} }}");
            let ends = format!("if a {{ {first}; }} else {{ {second}; }}");
            let arm = format!("case c {{ 0 => {{ {ends} }}, _ => 9, }}");
            for statements in places {
                let verdict = |value: &str| {
                    let body = statements.replace("PLACE", place).replace("VALUE", value);
                    analyze_body(&give(&format!("erg u: u8 = 3; {body}"))).map(|found| found.0)
                };
                let expected = (!accepted).then(|| "E1025".to_owned());
                assert_eq!(verdict(&written), expected, "{place}: {written}");
                assert_eq!(verdict(&arm), expected, "{place}: {arm}");
            }
        }
    }
}

/// Each place reports a value of a wrong type with its own code, and the message is the same
/// for a value that is written there and for one that an `if` or a `case` hands over.
/// REQ-TYPE-0059
#[test]
fn a_place_reports_a_conditional_as_it_reports_the_value_alone() {
    let places = [
        ("erg x: u8 = @;", "E1027", "E1027"),
        ("erg x: u8 = 1; x = @;", "E1027", "E1027"),
        ("erg h = H { n: @, };", "E1033", "E1033"),
        ("erg h = H { n: 1, }; h.n = @;", "E1033", "E1033"),
        ("erg a = Array[u8, 2](); a[0] = @;", "E1087", "E1087"),
        ("take(v: @);", "E1025", "E1016"),
        ("erg o = Option[u8].Some(@); drop(o);", "E1043", "E1043"),
        ("erg y: u8 = 1; erg x = y + (@);", "E1140", "E1025"),
        ("return @;", "E1026", "E1026"),
    ];
    for (place, for_number, for_text) in places {
        for (value, code) in [("w", for_number), ("\"s\"", for_text)] {
            let mut reported = Vec::new();
            for handed in [
                value.to_owned(),
                format!("if c == 0 {{ {value} }} else {{ {value} }}"),
                format!("case c {{ 0 => {value}, _ => {value}, }}"),
                format!("case c {{ 0 => {{ {value}; }}, _ => {value}, }}"),
            ] {
                let source = format!(
                    "struct H {{ erg n: u8, }} verb take(erg v: u8) {{ }} \
                     verb f(erg c: Int, erg w: Int) -> u8 {{ {} return 0; }} \
                     verb main() -> Int {{ return 0; }}",
                    place.replace('@', &handed)
                );
                let (tokens, _) = actus::lexer::scan(&source);
                let program = actus::parser::parse(tokens).expect("the program parses");
                let error = actus::semantic::analyze(&program).expect_err(&source);
                let fault = actus::diagnostics::semantic_diagnostic(&error);
                assert_eq!(fault.code(), code, "{source}");
                reported.push(fault.message().to_owned());
            }
            reported.dedup();
            assert_eq!(reported.len(), 1, "{place}: {reported:?}");
        }
    }
}

/// A `case` whose arms are all blocks has the type that they agree on also for an action of the
/// language that asks for one of its own types; a value of another type stays rejected there.
/// REQ-TYPE-0067
#[test]
fn a_case_of_block_arms_has_a_type_for_an_action_of_the_language() {
    let cases = [
        ("\"a\"", "\"b\"", "println(string: abs s);", None),
        ("true", "false", "println(bool: s);", None),
        ("Buffer[4]", "Buffer[5]", "println(int: buffer_length(buffer: abs s));", None),
        ("c", "5", "erg b = Buffer[s]; drop(b);", None),
        ("4", "5", "println(string: abs s);", Some("E1021")),
        ("\"a\"", "\"b\"", "println(int: s);", Some("E1021")),
        ("Holder { n: 1, }", "Holder { n: 2, }", "println(int: s);", Some("E1021")),
    ];
    for (first, second, used, expected) in cases {
        for value in [
            format!("case c {{ 0 => {{ {first}; }}, _ => {{ {second}; }}, }}"),
            format!(
                "case c {{ 0 => {{ if a {{ {first}; }} else {{ {second}; }} }}, _ => {{ {second}; }}, }}"
            ),
            format!("case c {{ 0 => {{ {first}; }}, _ => {{ return 1; }}, }}"),
        ] {
            let body = give(&format!("erg s = {value}; {used} return 0;"));
            let code = analyze_body(&body).map(|(code, _)| code);
            assert_eq!(code.as_deref(), expected, "{body}");
        }
    }
}

/// A returned `Ok` or `Err` that is the value of an `if` that ends an arm has the type of the
/// result, as it has in an owner; a value of another type stays rejected.
/// REQ-TYPE-0068, REQ-TYPE-0055
#[test]
fn a_contextual_constructor_in_the_if_that_ends_an_arm_takes_the_type_of_the_place() {
    let tails = [
        ("if a { Ok(2); } else { Err(\"a\"); }", None),
        ("if a { Ok(2); } else if c == 1 { Err(\"a\"); } else { Ok(3); }", None),
        ("if a { Ok(2); } else { return Err(\"a\"); }", None),
        ("if a { case c { 1 => Ok(1), _ => Err(\"b\"), }; } else { Err(\"a\"); }", None),
        ("if a { 2; } else { 3; }", Some("E1025")),
        ("if a { Ok(2); }", Some("E1025")),
    ];
    let result = "Result[Int, String]";
    let places = [
        "return VALUE;".to_owned(),
        format!("erg r: {result} = VALUE; return r;"),
        format!("erg r: {result} = Ok(1); r = VALUE; return r;"),
        "erg k = Kept { r: VALUE, }; return k.r;".to_owned(),
    ];
    for (tail, expected) in tails {
        for place in &places {
            let value = format!("case c {{ 0 => {{ {tail} }}, 1 => Ok(1), _ => Err(\"x\"), }}");
            let body = format!(
                "struct Kept {{ erg r: {result}, }} \
                 verb give(erg c: Int, erg a: Bool) -> {result} {{ {} }} \
                 verb main() -> Int {{ return 0; }}",
                place.replace("VALUE", &value)
            );
            let code = analyze_body(&body).map(|(code, _)| code);
            assert_eq!(code.as_deref(), expected, "{body}");
        }
    }
}

/// A read of a conditional observes the one participant that the arms choose, so the arms agree on
/// its type, not only on the type of the part that is read.
///
/// GitHub issue #294.
/// REQ-TYPE-0059, REQ-CG-0036
#[test]
fn the_arms_of_a_conditional_that_is_read_choose_a_participant_of_one_type() {
    let program = |read: &str| {
        format!(
            "struct I {{ n: Int, }} struct S {{ n: Int, i: I, }} struct Q {{ n: Int, i: I, }}
struct G[T] {{ v: T, n: Int, }}
verb mk(erg k: Int) -> S {{ return S {{ n: k, i: I {{ n: k, }}, }}; }}
verb mq(erg k: Int) -> Q {{ return Q {{ n: k, i: I {{ n: k, }}, }}; }}
verb give(erg a: Bool, erg c: Int, abs v: S) -> Int {{
    erg s = mk(k: 1); erg q = mq(k: 2);
    erg two = Array[Int, 2](); erg three = Array[Int, 3]();
    return {read};
}}
verb main() {{ }}"
        )
    };
    for (read, types) in [
        ("(if a { s } else { q }).n", ("S", "Q")),
        ("(if a { s } else { q }).i.n", ("S", "Q")),
        ("(case c { 0 => s, _ => q, }).n", ("S", "Q")),
        ("(case c { 0 => { s; }, _ => { q; }, }).n", ("S", "Q")),
        ("(if a { mk(k: 1) } else { mq(k: 1) }).n", ("S", "Q")),
        ("(if a { s } else if c == 1 { v } else { q }).n", ("S", "Q")),
        ("(if a { (if c == 1 { s } else { q }).i } else { s.i }).n", ("S", "Q")),
        ("(if a { (if c == 1 { s } else { v }).i } else { s }).n", ("I", "S")),
        ("(if a { two } else { three })[0]", ("Array[Int,2]", "Array[Int,3]")),
        (
            "(if a { G[Int] { v: 1, n: 2, } } else { G[Bool] { v: true, n: 4, } }).n",
            ("G[Int]", "G[Bool]"),
        ),
    ] {
        let (code, message) = analyze_body(&program(read)).expect("must be rejected");
        assert_eq!(code, "E1025", "{read}: {message}");
        let named = format!("expected `{}`, found `{}`", types.0, types.1);
        assert!(message.contains(&named), "{read}: {message}");
    }
    for read in [
        "(if a { s } else { v }).n",
        "(if a { mk(k: 3) } else { return 5; }).n",
        "(if a { s.i } else { q.i }).n",
        "(case c { 0 => (if a { s } else { v }), _ => { mk(k: 4); }, }).i.n",
        "(if a { G[Int] { v: 1, n: 2, } } else { G[Int] { v: 1, n: 4, } }).n",
    ] {
        assert_eq!(analyze_body(&program(read)), None, "{read}");
    }
}
