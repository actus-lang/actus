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

/// REQ-OWN-0013, REQ-OWN-0115
#[test]
fn an_if_that_takes_a_part_on_one_path_says_if() {
    let (code, message) = semantic_error(
        "struct S { erg b: Buffer, n: Int, } verb main() { erg data = S { b: Buffer[4], n: 1, }; erg flag: Bool = true; if flag { erg part = data.b; } }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `if` leave `data` in different states: partly moved on one path, still owned on another"
    );
}

/// REQ-OWN-0013, REQ-OWN-0115
#[test]
fn a_case_that_takes_a_part_in_one_arm_says_case() {
    let (code, message) = semantic_error(
        "enum Mode { Fast, Slow, } struct S { erg b: Buffer, n: Int, } verb main() { erg data = S { b: Buffer[4], n: 1, }; erg mode: Mode = Mode.Fast; case abs mode { Mode.Fast => { erg part = data.b; }, Mode.Slow => { }, }; }",
    );
    assert_eq!(code, "E1061");
    assert_eq!(
        message,
        "the branches of this `case` leave `data` in different states: partly moved on one path, still owned on another"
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
/// branch that goes on, take part in the join with the state that they leave. The join shows in
/// the arms that still hold the owner, where the short form releases it: `(arm, depth)` is the
/// arm of the conditional at that depth of the chain.
///
/// REQ-OWN-0013, REQ-OWN-0097, REQ-OWN-0111
#[test]
fn an_else_if_leaves_only_when_every_path_of_it_does() {
    let analysis = |chain: &str| {
        let source = format!(
            "verb eat(dat b: Buffer) {{}} verb run(erg k: Int) -> Int {{ erg data = Buffer[4]; {chain} \
             return 0; }} verb main() {{}}"
        );
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        analyze(&parse(tokens).expect("source should parse"))
    };
    let released = |chain: &str| {
        let model = analysis(chain).unwrap_or_else(|error| panic!("{chain}: {error:?}"));
        let mut conditionals =
            model.implied_releases.iter().map(|release| release.conditional).collect::<Vec<_>>();
        conditionals.sort_by_key(|span| span.start);
        conditionals.dedup();
        let depth = |span| conditionals.iter().position(|known| *known == span).unwrap();
        let mut arms = model
            .implied_releases
            .iter()
            .map(|release| (release.arm, depth(release.conditional)))
            .collect::<Vec<_>>();
        arms.sort_unstable();
        arms
    };
    for (chain, arms) in [
        // The `else if` goes on with `data` released, so the first block releases it too.
        ("if k == 1 {} else if k == 2 { return 7; } else { drop(data); }", vec![(0, 0)]),
        // An `else if` without a last `else` goes on holding `data`: the release is written
        // on each of its two paths.
        (
            "if k == 1 { eat(b: dat data); } else if k == 2 { println(int: 4); }",
            vec![(1, 0), (1, 0)],
        ),
        ("if k == 1 { drop(data); } else if k == 2 { return 7; }", vec![(1, 0)]),
        (
            "if k == 1 {} else if k == 2 {} else if k == 3 { return 7; } else { drop(data); }",
            vec![(0, 0), (0, 1)],
        ),
        // Every path that goes on agrees, or leaves: nothing is released for the author.
        ("if k == 1 { drop(data); } else if k == 2 { return 7; } else { drop(data); }", vec![]),
        ("if k == 1 { drop(data); return 5; } else if k == 2 { return 7; }", vec![]),
        ("if k == 1 { drop(data); } else if k == 2 { return 7; } else { return 8; }", vec![]),
    ] {
        assert_eq!(released(chain), arms, "{chain}");
    }
    // The paths that leave a loop still have to agree.
    let leaving = "loop { if k == 1 {} else if k == 2 { break; } else { drop(data); } break; }";
    let error = analysis(leaving).expect_err("the paths that leave the loop disagree");
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1061");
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
