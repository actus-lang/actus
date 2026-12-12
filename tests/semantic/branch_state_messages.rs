//! Bug #51: the branch-join error names the binding, the state it is in on
//! each path and the construct, in words and without Rust Debug output.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

/// The code and message of the one error `source` produces.
fn semantic_error(source: &str) -> (String, String) {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let error = analyze(&program).expect_err("source must be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), diagnostic.message().to_owned())
}

/// REQ-OWN-0013
#[test]
fn an_if_that_drops_on_one_path_says_if() {
    let (code, message) = semantic_error(
        "verb main() { erg data: Buffer = Buffer[4]; erg flag: Bool = true; if flag { drop(data); } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `if` leave `data` in different states: dropped on one path, still owned on another"
    );
}

#[test]
fn a_case_that_drops_in_one_arm_says_case() {
    let (code, message) = semantic_error(
        "enum Mode { Fast, Slow, } verb main() { erg data: Buffer = Buffer[4]; erg mode: Mode = Mode.Fast; case abs mode { Mode.Fast => { drop(data); }, Mode.Slow => { }, }; }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `case` leave `data` in different states: dropped on one path, still owned on another"
    );
}

/// REQ-OWN-0016
#[test]
fn a_loop_that_moves_before_break_names_the_loop_exits() {
    let (code, message) = semantic_error(
        "verb main() { erg data: Buffer = Buffer[4]; for erg index in 0..3 { drop(data); break; } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the paths that leave this loop leave `data` in different states: still owned on one path, dropped on another"
    );
}

/// REQ-OWN-0018
#[test]
fn a_short_circuit_operand_that_moves_names_the_operator() {
    let (code, message) = semantic_error(
        "verb eat(dat b: Buffer) -> Bool { return true; } verb main() { erg data: Buffer = Buffer[4]; erg flag: Bool = true; if flag && eat(dat data) { } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the paths through this `&&` or `||` leave `data` in different states: still owned on one path, moved on another"
    );
}

/// An `else if` leaves when each of its paths does: one without a last `else`, and one with a
/// branch that goes on, take part in the join with the state that they leave.
///
/// REQ-OWN-0013
#[test]
fn an_else_if_leaves_only_when_every_path_of_it_does() {
    let outcome = |chain: &str| {
        let source = format!(
            "verb eat(dat b: Buffer) {{}} verb run(erg k: Int) -> Int {{ erg data = Buffer[4]; {chain} \
             return 0; }} verb main() {{}}"
        );
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        match analyze(&parse(tokens).expect("source should parse")) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
        }
    };
    for chain in [
        "if k == 1 {} else if k == 2 { return 7; } else { drop(data); }",
        "if k == 1 { eat(b: dat data); } else if k == 2 { println(int: 4); }",
        "if k == 1 { drop(data); } else if k == 2 { return 7; }",
        "if k == 1 {} else if k == 2 {} else if k == 3 { return 7; } else { drop(data); }",
        "loop { if k == 1 {} else if k == 2 { break; } else { drop(data); } break; }",
    ] {
        assert_eq!(outcome(chain), "E1061", "{chain}");
    }
    for chain in [
        "if k == 1 { drop(data); } else if k == 2 { return 7; } else { drop(data); }",
        "if k == 1 { drop(data); return 5; } else if k == 2 { return 7; }",
        "if k == 1 { drop(data); } else if k == 2 { return 7; } else { return 8; }",
    ] {
        assert_eq!(outcome(chain), "accepted", "{chain}");
    }
}

/// A binding that the analysis made for a step of an expression is named by what the program
/// wrote there.
/// REQ-DIAG-0030
#[test]
fn a_made_binding_is_named_as_the_program_writes_it() {
    let (code, message) = semantic_error(
        "struct S { n: Int, erg b: Buffer, } struct H { abs g: S, k: Int, } \
         verb tr(erg n: Int) -> Result[Int, Int] { return Result[Int, Int].Ok(n); } \
         verb f(erg c: Int) -> Result[Int, Int] { erg q = S { n: 1, b: Buffer[2], }; \
         erg z = H { g: if c == 0 { S { n: 3, b: Buffer[2], } } else { q }, k: tr(n: 5)?, }; \
         return Result[Int, Int].Ok(q.n + z.k); } verb main() -> Int { return 0; }",
    );
    assert_eq!(code, "E1061");
    assert!(message.contains("leave `if ..` in different states"), "{message}");
    assert!(!message.contains("__actus"), "{message}");
}
