//! A call to a verb that returns nothing has no value (E1141): it is only
//! valid as a statement of its own.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "verb greet() { println(string: \"hi\"); } verb explicit() -> Void { } verb sink(erg v: Int) { } verb take(erg v: Int) -> Int { return v; } struct Pair { x: Int, } role Logger { verb note(abs self: Self); } perform Logger for Pair { verb note(abs self: Pair) { } } ";

fn analyze_with_prelude(body: &str) -> (String, Result<(), actus::semantic::SemanticError>) {
    let source = format!("{PRELUDE}{body}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let result = analyze(&program).map(|_| ());
    (source, result)
}

/// Asserts that `body` is rejected with E1141 at exactly `call` and naming `verb`.
fn rejects(body: &str, verb: &str, call: &str) {
    let (source, result) = analyze_with_prelude(body);
    let error = result.expect_err("a void call used as a value must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    let span = diagnostic.span();
    assert_eq!(diagnostic.code(), "E1141", "{body}: {}", diagnostic.message());
    assert_eq!(&source[span.start..span.end], call, "{body}");
    assert!(
        diagnostic
            .message()
            .starts_with(&format!("`{verb}` returns nothing, so its call has no value")),
        "{}",
        diagnostic.message()
    );
}

fn accepts(body: &str) {
    let (_, result) = analyze_with_prelude(body);
    result.expect("a void call as a statement must be accepted");
}

#[test]
fn rejects_binding_the_result() {
    rejects("verb main() { erg x = greet(); }", "greet", "greet()");
    rejects("verb main() { erg x: Int = greet(); }", "greet", "greet()");
}

#[test]
fn rejects_assigning_the_result() {
    rejects("verb main() { erg x = 1; x = greet(); }", "greet", "greet()");
    rejects("verb main() { erg x = 1; x += greet(); }", "greet", "greet()");
    rejects("verb main() { erg p = Pair { x: 1 }; p.x = greet(); }", "greet", "greet()");
    rejects(
        "verb main() { erg a: Array[Int, 2] = Array[Int, 2](); a[0] = greet(); }",
        "greet",
        "greet()",
    );
}

#[test]
fn rejects_passing_the_result_as_an_argument() {
    rejects("verb main() { erg y = take(v: greet()); }", "greet", "greet()");
    rejects("verb main() { print(int: greet()); }", "greet", "greet()");
}

#[test]
fn rejects_the_result_as_an_operand() {
    rejects("verb main() { erg y = greet() + 1; }", "greet", "greet()");
    rejects("verb main() { erg y = 1 + greet(); }", "greet", "greet()");
    rejects("verb main() { erg y = -greet(); }", "greet", "greet()");
    rejects("verb main() { erg y = greet() as u8; }", "greet", "greet()");
    rejects("verb main() { greet() + 1; }", "greet", "greet()");
}

#[test]
fn rejects_the_result_in_a_comparison_or_condition() {
    rejects("verb main() { if greet() == 1 { print(string: \"a\"); } }", "greet", "greet()");
    rejects("verb main() { if greet() { print(string: \"a\"); } }", "greet", "greet()");
}

#[test]
fn rejects_returning_the_result() {
    rejects("verb h() -> Int { return greet(); }", "greet", "greet()");
}

#[test]
fn rejects_the_result_as_a_conditional_value() {
    rejects("verb main() { erg x = if true { greet() } else { greet() }; }", "greet", "greet()");
    rejects("verb main() { erg x: Int = if true { 1 } else { greet() }; }", "greet", "greet()");
    rejects("verb main() { erg x: Int = if true { greet() } else { 1 }; }", "greet", "greet()");
    rejects("verb main() { erg x = case 1 { 1 => greet(), _ => greet(), }; }", "greet", "greet()");
}

#[test]
fn rejects_the_result_as_a_struct_field_initializer() {
    rejects("verb main() { erg p = Pair { x: greet() }; }", "greet", "greet()");
}

#[test]
fn rejects_an_explicit_void_verb_the_same_way() {
    rejects("verb main() { erg x = explicit(); }", "explicit", "explicit()");
}

#[test]
fn rejects_the_result_of_a_method_that_returns_nothing() {
    rejects(
        "verb main(abs pair: Pair) { erg x = note(self: abs pair); }",
        "note",
        "note(self: abs pair)",
    );
    rejects(
        "verb run(abs logger: dynamic Logger) { erg x = note(self: abs logger); }",
        "note",
        "note(self: abs logger)",
    );
}

#[test]
fn rejects_the_result_of_an_external_and_a_generic_verb_that_return_nothing() {
    rejects("unsafe extern \"C\" verb poke(); verb main() { erg x = poke(); }", "poke", "poke()");
    rejects(
        "verb ignore[T](erg v: T) { } verb main() { erg x = ignore(v: 1); }",
        "ignore",
        "ignore(v: 1)",
    );
}

#[test]
fn accepts_a_void_call_as_a_statement() {
    accepts("verb main() { greet(); }");
    accepts("verb main() { explicit(); }");
    accepts("verb main() { (greet()); }");
    accepts("verb main(abs pair: Pair) { note(self: abs pair); }");
    accepts("verb main() { if true { greet(); } else if false { greet(); } else { greet(); } }");
    accepts("verb main() { loop { greet(); break; } }");
    accepts("verb main() { case 1 { 1 => greet(), _ => greet(), }; }");
    accepts("verb main() { case 1 { 1 => { greet(); }, _ => { greet(); }, }; }");
    accepts("verb main() { }");
}

#[test]
fn still_accepts_value_calls_in_every_position() {
    accepts(
        "verb one() -> Int { return 1; } verb main() { erg x = one(); erg y = one() + 1; one(); }",
    );
}

/// A payload of the type `Void` holds nothing, and a call of a verb without a result hands nothing
/// over, so the call is no argument for it.
/// REQ-TYPE-0057, REQ-OWN-0106
#[test]
fn rejects_a_void_call_written_for_a_payload_of_the_type_void() {
    rejects(
        "verb main() -> Result[Void, String] { return Result[Void, String].Ok(explicit()); }",
        "explicit",
        "explicit()",
    );
    rejects(
        "verb main() -> Result[Void, String] { return Result[Void, String].Ok(greet()); }",
        "greet",
        "greet()",
    );
    rejects(
        "verb main() -> Result[Void, String] { return Ok(explicit()); }",
        "explicit",
        "explicit()",
    );
    accepts("verb main() -> Result[Void, String] { return Result[Void, String].Ok(); }");
}

#[test]
fn rejects_a_void_call_as_a_non_unit_result_payload() {
    rejects(
        "verb main() -> Result[Int, String] { return Result[Int, String].Ok(greet()); }",
        "greet",
        "greet()",
    );
}

#[test]
fn rejects_a_void_call_nested_inside_a_statement_call() {
    rejects("verb main() { sink(v: greet()); }", "greet", "greet()");
    rejects("verb main() { print(int: greet()); }", "greet", "greet()");
    rejects("verb main() { (sink(v: greet())); }", "greet", "greet()");
    rejects(
        "verb main(abs pair: Pair) { sink(v: note(self: abs pair)); }",
        "note",
        "note(self: abs pair)",
    );
    rejects(
        "verb main(abs pair: Pair) { note(self: abs pair); sink(v: greet() + 1); }",
        "greet",
        "greet()",
    );
}

#[test]
fn rejects_a_void_call_nested_inside_a_statement_conditional() {
    rejects("verb main() { case 1 { 1 => sink(v: greet()), _ => greet(), }; }", "greet", "greet()");
    rejects(
        "verb main() { if true { greet(); } else if greet() == 1 { greet(); } }",
        "greet",
        "greet()",
    );
    rejects(
        "verb main() { case 1 { 1 => { erg x = greet(); }, _ => greet(), }; }",
        "greet",
        "greet()",
    );
}

#[test]
fn rejects_binding_the_result_of_print() {
    rejects("verb main() { erg y = print(int: 1); }", "print", "print(int: 1)");
    rejects("verb main() { erg y: Int = print(int: 1); }", "print", "print(int: 1)");
    rejects("verb main() { erg y = print(string: \"a\"); }", "print", "print(string: \"a\")");
}

#[test]
fn rejects_returning_the_result_of_print() {
    rejects("verb h() -> Int { return print(int: 1); }", "print", "print(int: 1)");
}

#[test]
fn rejects_print_as_a_conditional_value() {
    rejects(
        "verb main() { erg c = true; erg x: Int = if c { println(int: 3); } else { 2 }; }",
        "println",
        "println(int: 3)",
    );
    rejects(
        "verb main() { erg x: Int = case 1 { 1 => print(int: 3), _ => 2, }; }",
        "print",
        "print(int: 3)",
    );
}

#[test]
fn rejects_the_result_of_eprint() {
    rejects("verb main() { erg y = eprint(string: \"a\"); }", "eprint", "eprint(string: \"a\")");
    rejects("verb main() -> Int { return eprint(int: 1); }", "eprint", "eprint(int: 1)");
}

#[test]
fn rejects_the_result_of_print_as_an_operand_or_argument() {
    rejects("verb main() { erg y = print(int: 1) + 1; }", "print", "print(int: 1)");
    rejects("verb main() { print(int: print(int: 1)); }", "print", "print(int: 1)");
}

#[test]
fn accepts_print_as_a_statement_and_as_a_statement_conditional_body() {
    accepts("verb main() { println(int: 1); eprintln(string: \"a\"); }");
    accepts("verb main() { if true { println(int: 1); } else { eprintln(string: \"a\"); } }");
    accepts("verb main() { case 1 { 1 => println(int: 1), _ => eprintln(int: 2), }; }");
    accepts("verb main() { case 1 { 1 => { println(int: 1); }, _ => { println(int: 2); }, }; }");
    accepts("verb main() { loop { println(int: 1); break; } }");
}

#[test]
fn accepts_an_arm_that_prints_and_then_yields_a_value() {
    accepts(
        "verb main() { erg x: Int = if true { println(int: 3); 4 } else { 2 }; println(int: x); }",
    );
}

/// REQ-OWN-0134
#[test]
fn rejects_a_method_without_a_result_beside_a_verb_that_gives_one() {
    let verb = "verb note(abs k: Int) -> Int { return 1; }";
    let call = "note(self: abs p)";
    for body in [
        "erg x = 1; x = @;",
        "erg a = Array[Int, 2](); a[0] = @;",
        "erg x = if p.x > 1 { @ } else { 2 };",
        "erg x = if p.x > 1 { 2 } else { @ };",
    ] {
        let body = body.replace('@', call);
        rejects(
            &format!("{verb} verb main() {{ erg p = Pair {{ x: 1, }}; {body} }}"),
            "note",
            call,
        );
    }
}

/// REQ-OWN-0134
#[test]
fn reports_what_a_call_names_before_that_it_gives_nothing() {
    let generic = "verb gen[T](abs n: Int) { println(int: n); }";
    for place in ["erg x = gen(n: 3);", "erg x = 1; x = gen(n: 3);"] {
        let (_, result) = analyze_with_prelude(&format!("{generic} verb main() {{ {place} }}"));
        let error = result.expect_err("the type argument of the call is not known");
        assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1052", "{place}");
    }
}
