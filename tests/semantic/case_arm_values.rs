//! Bug #135: a value `case` is checked like an `if`. An arm whose block has
//! no value and does not leave the verb is `E1025` when the value is used;
//! it never reaches code generation. A statement `case`, an arm that ends in
//! a `case` or `if` written with `;`, and an arm that leaves are accepted.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the first error of `source`, or `None` if it is
/// accepted.
fn analyze_source(source: &str) -> Option<(String, String)> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).err().map(|error| {
        let rendered = actus::diagnostics::semantic_diagnostic(&error);
        (rendered.code().to_owned(), rendered.message().to_owned())
    })
}

fn pick(body: &str) -> String {
    format!(
        "verb pick() -> Int {{ erg o = Option[Int].Some(1); {body} }} verb main() -> Int {{ return pick(); }}"
    )
}

const MISMATCH: &str = "type mismatch for `branches` in `case`: expected `Int`, found `Void`";

fn assert_void_arm(label: &str, body: &str) {
    let (code, message) = analyze_source(&pick(body))
        .unwrap_or_else(|| panic!("{label}: a case arm without a value must be rejected"));
    assert_eq!((code.as_str(), message.as_str()), ("E1025", MISMATCH), "{label}");
}

#[test]
fn a_valueless_arm_after_a_valued_arm_is_rejected() {
    assert_void_arm(
        "after",
        "return case dat o { Option.None => 30, Option.Some(_) => { erg x: Int = 5; }, };",
    );
}

#[test]
fn a_valueless_arm_before_a_valued_arm_is_rejected() {
    assert_void_arm(
        "before",
        "return case dat o { Option.None => { erg x: Int = 5; }, Option.Some(_) => 30, };",
    );
}

#[test]
fn a_returned_case_whose_arms_all_lack_a_value_is_rejected() {
    assert_void_arm(
        "all",
        "return case dat o { Option.None => { erg x: Int = 5; }, \
Option.Some(_) => { erg y: Int = 6; }, };",
    );
}

#[test]
fn a_bound_case_with_a_valueless_arm_is_rejected() {
    assert_void_arm(
        "bound",
        "erg r: Int = case dat o { Option.None => 30, Option.Some(_) => { erg x: Int = 5; }, }; \
return r;",
    );
}

#[test]
fn a_statement_case_may_have_arms_without_a_value() {
    let source = pick(
        "case dat o { Option.None => { erg x: Int = 5; }, Option.Some(_) => { erg y: Int = 6; }, }; \
return 1;",
    );
    assert_eq!(analyze_source(&source), None);
}

#[test]
fn an_arm_ending_in_a_case_written_with_a_semicolon_has_that_value() {
    let source = "verb pick(abs inner: Option[Int]) -> Int { erg outer = Option[Int].Some(1); \
return case dat outer { Option.None => 30, Option.Some(_) => { case inner { \
Option.None => 31, Option.Some(_) => { return 0; }, }; }, }; } \
verb main() -> Int { erg inner = Option[Int].None; return pick(inner: abs inner); }";
    assert_eq!(analyze_source(source), None);
}

#[test]
fn an_arm_that_leaves_the_verb_needs_no_value() {
    let source = pick("return case dat o { Option.None => 30, Option.Some(_) => { return 7; }, };");
    assert_eq!(analyze_source(&source), None);
}

#[test]
fn an_arm_ending_in_a_constructor_written_with_a_semicolon_has_that_value() {
    let source = "verb pick() -> Option[Int] { erg o = Option[Int].Some(1); \
return case dat o { Option.None => Option[Int].Some(2), \
Option.Some(_) => { Option[Int].None; }, }; } \
verb main() -> Int { erg r: Option[Int] = pick(); drop(r); return 0; }";
    assert_eq!(analyze_source(source), None);
}

#[test]
fn an_arm_ending_in_a_call_without_a_result_has_no_value() {
    let source = "verb note() { } verb pick() -> Int { erg o = Option[Int].Some(1); \
return case dat o { Option.None => 30, Option.Some(_) => { note(); }, }; } \
verb main() -> Int { return pick(); }";
    let (code, _) = analyze_source(source).expect("an arm without a value must be rejected");
    assert_eq!(code, "E1025");
}

fn assert_rejected(label: &str, source: &str, construct: &str, expected: &str) {
    let (code, message) = analyze_source(source)
        .unwrap_or_else(|| panic!("{label}: a used value without a value must be rejected"));
    let text = format!(
        "type mismatch for `branches` in `{construct}`: expected `{expected}`, found `Void`"
    );
    assert_eq!((code.as_str(), message.as_str()), ("E1025", text.as_str()), "{label}");
}

#[test]
fn an_arm_ending_in_an_if_without_a_value_is_rejected() {
    let source = "verb pick(abs c: Bool) -> Int { erg o = Option[Int].Some(1); \
return case dat o { Option.None => 30, Option.Some(_) => { if c { erg x: Int = 1; } }, }; } \
verb main() -> Int { erg c: Bool = true; return pick(c: abs c); }";
    assert_rejected("tail if", source, "case", "Int");
}

#[test]
fn an_arm_ending_in_an_if_without_an_else_branch_value_is_rejected() {
    let source = "verb pick(abs c: Bool) -> Int { erg o = Option[Int].Some(1); \
return case dat o { Option.None => 30, Option.Some(_) => { \
if c { return 1; } else if c { return 2; } else { erg x: Int = 1; } }, }; } \
verb main() -> Int { erg c: Bool = true; return pick(c: abs c); }";
    assert_rejected("else chain", source, "case", "Int");
}

#[test]
fn an_arm_ending_in_an_if_whose_branches_all_leave_is_accepted() {
    let source = "verb pick(abs c: Bool) -> Int { erg o = Option[Int].Some(1); \
return case dat o { Option.None => 30, Option.Some(_) => { \
if c { return 1; } else if c { return 2; } else { return 3; } }, }; } \
verb main() -> Int { erg c: Bool = true; return pick(c: abs c); }";
    assert_eq!(analyze_source(source), None);
}

#[test]
fn an_untyped_case_value_without_any_arm_value_is_rejected() {
    let source = "verb main() -> Int { erg o = Option[Int].Some(1); \
erg x = case dat o { Option.None => { erg a: Int = 1; }, Option.Some(_) => { erg b: Int = 2; }, }; \
return 0; }";
    assert_rejected("untyped case", source, "case", "value");
}

#[test]
fn an_untyped_if_value_without_any_branch_value_is_rejected() {
    let source = "verb main() -> Int { erg c: Bool = true; \
erg x = if c { erg a: Int = 1; } else { erg b: Int = 2; }; return 0; }";
    assert_rejected("untyped if", source, "if", "value");
}

#[test]
fn a_statement_if_and_case_may_have_branches_without_a_value() {
    let source = "verb main() -> Int { erg c: Bool = true; erg o = Option[Int].Some(1); \
if c { erg a: Int = 1; } else { erg b: Int = 2; }; \
case dat o { Option.None => { erg a: Int = 1; }, Option.Some(_) => { erg b: Int = 2; }, }; \
return 0; }";
    assert_eq!(analyze_source(source), None);
}

const NESTED_ARMS: &str = "case c { true => { note(); }, false => { note(); }, };";

fn nested(result: &str, outer: &str) -> String {
    format!(
        "verb note() {{ }} verb id(erg x: u32) -> u32 {{ return x; }} \
verb pick(erg c: Bool) -> {result} {{ {outer} }} verb main() -> Int {{ return 0; }}"
    )
}

/// BUG-0286, REQ-TYPE-0054
#[test]
fn a_case_that_ends_an_arm_of_a_returned_case_hands_the_value_over_in_each_arm() {
    let outer =
        format!("return case c {{ true => {{ {NESTED_ARMS} }}, false => {{ return 2u32; }}, }};");
    assert_rejected("returned case", &nested("u32", &outer), "case", "u32");
    let outer = format!("return if c {{ {NESTED_ARMS} }} else {{ return 2u32; }};");
    assert_rejected("returned if", &nested("u32", &outer), "case", "u32");
}

/// BUG-0286, REQ-TYPE-0054
#[test]
fn a_case_that_ends_an_arm_of_a_received_case_hands_the_value_over_in_each_arm() {
    let argument = format!(
        "return id(x: case c {{ true => {{ {NESTED_ARMS} }}, false => {{ return 2u32; }}, }});"
    );
    assert_rejected("argument", &nested("u32", &argument), "case", "u32");
    let empty = "return case c { true => { case c { true => { }, false => { }, }; }, \
false => { return 2u32; }, };";
    assert_rejected("empty arms", &nested("u32", empty), "case", "u32");
    let one_arm = "return case c { true => { case c { true => { note(); }, \
false => { return 3u32; }, }; }, false => { return 2u32; }, };";
    assert_rejected("one arm stays", &nested("u32", one_arm), "case", "u32");
}

fn choosing(body: &str) -> String {
    format!(
        "verb f(erg n: Int, erg c: Bool) -> Int {{ {body} }} verb main() -> Int {{ return 0; }}"
    )
}

/// An arm that is written as a conditional without a value hands nothing over, as the same
/// conditional does in an arm of an `if`.
/// GitHub issue #362
/// REQ-TYPE-0054
#[test]
fn an_arm_that_is_a_conditional_without_a_value_hands_nothing_over() {
    for empty in [
        "if c { } else { }",
        "if c { erg y = 1; drop(y); } else { }",
        "if c { } else if n == 2 { } else { }",
        "if c { if c { } else { } } else { if c { } else { } }",
        "case c { true => { }, false => { }, }",
    ] {
        let conditionals = [
            ("case", format!("case n {{ 1 => {empty}, _ => 3, }}")),
            ("case", format!("case n {{ 1 => 3, _ => {empty}, }}")),
            ("if", format!("if n == 1 {{ {empty} }} else {{ 3 }}")),
        ];
        for place in ["return VALUE;", "erg x: Int = VALUE; return x;", "return 1 + (VALUE);"] {
            for (construct, conditional) in &conditionals {
                let body = place.replace("VALUE", conditional);
                let source = choosing(&body);
                let (code, message) = analyze_source(&source).expect(&source);
                assert_eq!(code, "E1025", "{source}");
                let construct = if empty.starts_with("case") { "case" } else { construct };
                assert!(message.contains(&format!("in `{construct}`")), "{source}: {message}");
            }
        }
    }
}

/// Where no arm hands a value over, the message names the type of the place, and without one the
/// type that an arm is written with.
/// REQ-TYPE-0054
#[test]
fn a_case_without_a_value_names_the_type_that_it_should_have() {
    let arm = "{ if c { 1; } else if n == 4 { println(int: 0); } else { 2; } }";
    for (place, name) in [("erg x", "Int"), ("erg x: Result[Int, Bool]", "Result[Int,Bool]")] {
        let body = format!("{place} = case n {{ 1 => {arm}, _ => {{ return 0; }}, }}; return 0;");
        let (code, message) = analyze_source(&choosing(&body)).expect(&body);
        assert_eq!(code, "E1025", "{body}");
        assert_eq!(message, MISMATCH.replace("Int", name), "{body}");
    }
}

/// GitHub issue #362
/// REQ-TYPE-0054, REQ-OWN-0097
#[test]
fn an_arm_that_is_a_conditional_leaves_or_hands_its_value_over() {
    for arm in [
        "if c { 1 } else { 2 }",
        "if c { 1; } else { 2; }",
        "if c { return 1; } else { return 2; }",
        "if c { return 1; } else { 5 }",
        "case c { true => 1, false => { return 2; }, }",
    ] {
        let returned = format!("return case n {{ 1 => {arm}, _ => 3, }};");
        assert_eq!(analyze_source(&choosing(&returned)), None, "{arm}");
    }
    let statement = "case n { 1 => if c { } else { }, _ => { }, }; return 0;";
    assert_eq!(analyze_source(&choosing(statement)), None);
}

/// REQ-TYPE-0054, REQ-TYPE-0019
#[test]
fn a_case_that_ends_an_arm_and_hands_the_value_over_in_each_arm_is_accepted() {
    let valued = "return case c { true => { case c { true => { 7u32; }, \
false => { return 3u32; }, }; }, false => { return 2u32; }, };";
    assert_eq!(analyze_source(&nested("u32", valued)), None);
    let statement =
        format!("case c {{ true => {{ {NESTED_ARMS} }}, false => {{ note(); }}, }}; return 1;");
    assert_eq!(analyze_source(&nested("Int", &statement)), None);
}

fn disagreeing(body: &str) -> String {
    format!(
        "verb take(erg n: Int) -> Int {{ return n; }} verb main() -> Int {{ erg c: Int = 0; \
erg a: Bool = true; erg n: Int = 1; {body} return n; }}"
    )
}

fn assert_mismatch(label: &str, body: &str, construct: &str, expected: &str, found: &str) {
    let source = disagreeing(body);
    let (code, message) = analyze_source(&source)
        .unwrap_or_else(|| panic!("{label}: branches of different types must be rejected"));
    let text = format!(
        "type mismatch for `branches` in `{construct}`: expected `{expected}`, found `{found}`"
    );
    assert_eq!((code.as_str(), message.as_str()), ("E1025", text.as_str()), "{label}: {source}");
}

const MIXED_IF: &str = "if a { \"t\"; } else { 2; }";

/// REQ-TYPE-0055, REQ-TYPE-0019
#[test]
fn an_if_that_ends_an_arm_as_its_value_has_branches_of_one_type() {
    for (label, body) in [
        ("binding", format!("erg m: Int = case c {{ 0 => {{ {MIXED_IF} }}, _ => 3, }};")),
        ("inferred", format!("erg m = case c {{ 0 => {{ {MIXED_IF} }}, _ => 3, }};")),
        ("assignment", format!("n = case c {{ 0 => {{ {MIXED_IF} }}, _ => 3, }};")),
        ("argument", format!("n = take(n: case c {{ 0 => {{ {MIXED_IF} }}, _ => 3, }});")),
        ("returned", format!("return case c {{ 0 => {{ {MIXED_IF} }}, _ => 3, }};")),
        ("only arm", format!("erg m: Int = case c {{ _ => {{ {MIXED_IF} }}, }};")),
        (
            "else if",
            "erg m: Int = case c { 0 => { if a { \"t\"; } else if c == 4 { 1; } else { 2; } }, \
_ => 3, };"
                .to_owned(),
        ),
    ] {
        assert_mismatch(label, &body, "if", "String", "Int");
    }
    let integers =
        "erg w: u8 = 4; erg m: Int = case c { 0 => { if a { w; } else { n; } }, _ => 3, };";
    assert_mismatch("integer types", integers, "if", "u8", "Int");
}

/// REQ-TYPE-0055, REQ-TYPE-0019
#[test]
fn an_if_that_ends_an_arm_is_checked_at_every_depth() {
    for (label, body) in [
        (
            "if in if in case",
            format!(
                "erg m: Int = case c {{ 0 => {{ if a {{ {MIXED_IF} }} else {{ 2; }} }}, _ => 3, }};"
            ),
        ),
        (
            "if in case in case",
            format!(
                "erg m: Int = case c {{ 0 => {{ case c {{ 1 => {{ {MIXED_IF} }}, _ => 2, }}; }}, \
_ => 3, }};"
            ),
        ),
        (
            "if in case in if",
            format!(
                "erg m: Int = if a {{ case c {{ 1 => {{ {MIXED_IF} }}, _ => 2, }} }} else {{ 3 }};"
            ),
        ),
    ] {
        assert_mismatch(label, &body, "if", "String", "Int");
    }
}

/// REQ-TYPE-0055, REQ-TYPE-0019
#[test]
fn the_value_of_an_if_that_ends_an_arm_agrees_with_the_other_arms() {
    for (label, body, expected, found) in [
        (
            "if arm first",
            "erg m: Int = case c { 0 => { if a { \"t\"; } else { \"u\"; } }, _ => 3, };",
            "String",
            "Int",
        ),
        (
            "if arm last",
            "erg m = case c { 0 => { if a { 1; } else { 2; } }, _ => \"v\", };",
            "Int",
            "String",
        ),
        (
            "one branch leaves",
            "erg m: Int = case c { 0 => { if a { return 4; } else { \"t\"; } }, _ => 3, };",
            "String",
            "Int",
        ),
        (
            "case in case",
            "erg m: Int = case c { 0 => { case c { 1 => \"t\", _ => 2, }; }, _ => 3, };",
            "String",
            "Int",
        ),
        (
            "case arm of a case",
            "erg m: Int = case c { 0 => case c { 1 => \"t\", _ => 2, }, _ => 3, };",
            "String",
            "Int",
        ),
    ] {
        assert_mismatch(label, body, "case", expected, found);
    }
}

/// REQ-TYPE-0055
#[test]
fn an_if_that_ends_an_arm_with_branches_of_one_type_is_accepted() {
    for (label, body) in [
        ("integers", "erg m: Int = case c { 0 => { if a { 1; } else { 2; } }, _ => 3, };"),
        (
            "strings",
            "erg s: String = case c { 0 => { if a { \"t\"; } else { \"u\"; } }, _ => \"v\", };",
        ),
        (
            "a branch leaves",
            "erg m: Int = case c { 0 => { if a { return 4; } else { 2; } }, _ => 3, };",
        ),
        (
            "depth two",
            "erg m: Int = case c { 0 => { if a { if c == 1 { 5; } else { 4; } } else { 2; } }, _ => 3, };",
        ),
        (
            "an if that is not the tail",
            "erg m: Int = case c { 0 => { if a { \"t\"; } else { 4; } 7; }, _ => 3, };",
        ),
        ("statement case", "case c { 0 => { if a { \"t\"; } else { 4; } }, _ => { 3; }, };"),
    ] {
        assert_eq!(analyze_source(&disagreeing(body)), None, "{label}");
    }
}
