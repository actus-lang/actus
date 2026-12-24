//! A loop body is analysed once, so a value that is declared before the loop
//! and moved or dropped inside it is moved again by the next iteration
//! (ADR-0016). The compiler rejects the move unless every path that reaches
//! the next iteration leaves the value untouched, which is the case when the
//! path ends in `break` or `return` after the move.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{BranchConstruct, SemanticError, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Holder { held: Buffer, } struct Owned { erg held: Buffer, } struct Two { erg a: Buffer, erg b: Buffer, } \
enum Slot { Full(Buffer), Empty, } verb eat(dat packet: Buffer) { drop(packet); } ";

fn analyze_main(body: &str) -> (String, Result<actus::semantic::SemanticModel, SemanticError>) {
    analyze_entry("", body)
}

/// `body` in an entry point whose signature ends in `result`.
fn analyze_entry(
    result: &str,
    body: &str,
) -> (String, Result<actus::semantic::SemanticModel, SemanticError>) {
    let source = format!("{PRELUDE}verb main(){result} {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let result = analyze(&program);
    (source, result)
}

const SOURCE: &str = "erg x: Buffer = Buffer[4]; erg n: Int = 0; ";

/// REQ-OWN-0015
#[test]
fn a_move_that_reaches_the_next_iteration_is_rejected_at_the_move() {
    for (label, body, moved_text) in [
        ("loop dat argument", "loop { if n > 2 { break; } eat(packet: dat x); n += 1; }", "x"),
        ("loop drop", "loop { if n > 2 { break; } drop(x); n += 1; }", "drop(x);"),
        ("for range", "for erg i in 0..3 { eat(packet: dat x); }", "x"),
        ("nested loop", "loop { loop { eat(packet: dat x); break; } }", "x"),
        ("nested for", "for erg i in 0..3 { for erg j in 0..3 { eat(packet: dat x); } }", "x"),
        (
            "struct field",
            "loop { if n > 2 { break; } erg h = Holder { held: x, }; drop(h); n += 1; }",
            "held: x",
        ),
        (
            "enum payload",
            "loop { if n > 2 { break; } erg s = Slot.Full(x); drop(s); n += 1; }",
            "x",
        ),
        (
            "erg binding",
            "loop { if n > 2 { break; } erg other = x; drop(other); n += 1; }",
            "erg other = x;",
        ),
        (
            "case arms",
            "loop { case n { 1 => { eat(packet: dat x); }, _ => { eat(packet: dat x); }, }; }",
            "x",
        ),
        (
            "continue after the move",
            "loop { n += 1; if n > 3 { break; } if n > 1 { eat(packet: dat x); continue; } }",
            "x",
        ),
    ] {
        let (source, result) = analyze_main(&format!("{SOURCE}{body}"));
        let error = result.expect_err(&format!("{label}: the move repeats on the next iteration"));
        assert!(
            matches!(&error.kind, SemanticErrorKind::MovedInPreviousIteration { name } if name == "x"),
            "{label}: {:?}",
            error.kind
        );
        assert_eq!(&source[error.span.start..error.span.end], moved_text, "{label}");
    }
}

#[test]
fn a_field_moved_in_a_loop_is_rejected_for_the_owner() {
    let (_, result) = analyze_main(
        "erg o = Owned { held: Buffer[4], }; for erg i in 0..3 { eat(packet: dat o.held); }",
    );
    let error = result.expect_err("the field is moved again by the next iteration");
    assert!(
        matches!(error.kind, SemanticErrorKind::MovedInPreviousIteration { name } if name == "o")
    );
}

#[test]
fn a_move_followed_by_break_or_return_is_accepted() {
    for (label, body) in [
        ("break", "loop { eat(packet: dat x); break; }"),
        ("if break", "loop { n += 1; if n > 2 { eat(packet: dat x); break; } }"),
        ("return", "loop { eat(packet: dat x); return 1; }"),
        ("nested block", "loop { { eat(packet: dat x); break; } }"),
        (
            "every case arm leaves",
            "loop { case n { 1 => { eat(packet: dat x); break; }, _ => { eat(packet: dat x); return 1; }, }; }",
        ),
        (
            "both branches leave",
            "loop { if n > 1 { eat(packet: dat x); break; } else { drop(x); return 1; } }",
        ),
    ] {
        let (_, result) = analyze_entry(" -> Int", &format!("{SOURCE}{body} return 0;"));
        if let Err(error) = result {
            panic!("{label}: a move that leaves the loop is valid: {:?}", error.kind);
        }
    }
}

#[test]
fn a_value_declared_inside_the_loop_is_new_in_every_iteration() {
    for (label, body) in [
        (
            "loop",
            "erg n: Int = 0; loop { if n > 2 { break; } erg y: Buffer = Buffer[4]; eat(packet: dat y); n += 1; }",
        ),
        ("for range", "for erg i in 0..3 { erg y: Buffer = Buffer[4]; drop(y); }"),
        (
            "nested",
            "for erg i in 0..3 { erg y: Buffer = Buffer[4]; for erg j in 0..3 { append(ins y, 1u8); } drop(y); }",
        ),
    ] {
        let (_, result) = analyze_main(body);
        if let Err(error) = result {
            panic!("{label}: a value owned by the body is valid: {:?}", error.kind);
        }
    }
}

#[test]
fn a_loop_may_read_and_borrow_an_outer_value_without_moving_it() {
    let (_, result) = analyze_main(&format!(
        "{SOURCE}loop {{ if n > 2 {{ break; }} append(ins x, 1u8); n += 1; }} drop(x);"
    ));
    if let Err(error) = result {
        panic!("a read is not a move: {:?}", error.kind);
    }
}

/// REQ-OWN-0016
#[test]
fn a_move_before_a_break_of_a_for_loop_is_rejected_at_the_loop() {
    // The normal exit of a `for` keeps the value, so its paths disagree.
    let (_, result) =
        analyze_main(&format!("{SOURCE}for erg i in 0..3 {{ eat(packet: dat x); break; }}"));
    let error = result.expect_err("the break path moves x and the normal exit keeps it");
    assert!(
        matches!(&error.kind, SemanticErrorKind::BranchStateMismatch { name, .. } if name == "x"),
        "{:?}",
        error.kind
    );
}

/// REQ-OWN-0104
#[test]
fn a_value_that_a_turn_gives_and_keeps_is_rejected_at_the_assignment() {
    for (label, body, assigned) in [
        ("dropped", "drop(x); for erg i in 0..3 { x = Buffer[1]; }", "x = Buffer[1];"),
        (
            "moved",
            "eat(packet: dat x); loop { x = Buffer[1]; if n > 2 { break; } }",
            "x = Buffer[1];",
        ),
        (
            "continue",
            "drop(x); loop { n += 1; if n > 1 { x = Buffer[1]; continue; } break; }",
            "x = Buffer[1];",
        ),
        (
            "field",
            "erg o = Owned { held: x, }; eat(packet: dat o.held); for erg i in 0..3 { o.held = Buffer[1]; }",
            "o.held = Buffer[1];",
        ),
        (
            "owner of a moved field",
            "erg o = Owned { held: x, }; eat(packet: dat o.held); for erg i in 0..3 { o = Owned { held: Buffer[1], }; }",
            "o = Owned { held: Buffer[1], };",
        ),
    ] {
        let (source, result) = analyze_main(&format!("{SOURCE}{body}"));
        let error = result.expect_err(label);
        assert!(
            matches!(
                &error.kind,
                SemanticErrorKind::BranchStateMismatch {
                    construct: BranchConstruct::LoopIteration,
                    ..
                }
            ),
            "{label}: {:?}",
            error.kind
        );
        assert_eq!(&source[error.span.start..error.span.end], assigned, "{label}");
    }
    for body in [
        "drop(x); for erg i in 0..3 { x = Buffer[1]; eat(packet: dat x); }",
        "drop(x); loop { x = Buffer[1]; break; } drop(x);",
        "drop(x); x = Buffer[2]; for erg i in 0..3 { x = Buffer[1]; }",
        "drop(x); for erg i in 0..3 { x = Buffer[1]; return 1; }",
    ] {
        let (_, result) = analyze_entry(" -> Int", &format!("{SOURCE}{body} return 0;"));
        result.unwrap_or_else(|error| panic!("{body}: {:?}", error.kind));
    }
}

/// A `for` loop may run no turn, so what its turns do on their way out of the
/// verb is not done after it.
///
/// REQ-OWN-0014
#[test]
fn a_binding_is_after_a_for_loop_as_it_was_before() {
    let (_, result) = analyze_entry(
        " -> Int",
        &format!(
            "{SOURCE}for erg i in 0..n {{ eat(packet: dat x); return 1; }} drop(x); return 0;"
        ),
    );
    result.expect("the value is there when no turn runs");
    let (_, result) = analyze_entry(
        " -> Int",
        &format!(
            "{SOURCE}drop(x); for erg i in 0..n {{ x = Buffer[1]; return 1; }} eat(packet: dat x); return 0;"
        ),
    );
    let error = result.expect_err("no turn gives the value");
    assert!(matches!(&error.kind, SemanticErrorKind::UseAfterDrop { .. }), "{:?}", error.kind);
}

/// REQ-OWN-0013
#[test]
fn paths_that_move_the_same_fields_agree() {
    let (_, result) = analyze_main(
        "erg n = 1; erg p = Two { a: Buffer[1], b: Buffer[1], }; \
         if n == 1 { eat(packet: dat p.a); eat(packet: dat p.b); } \
         else { eat(packet: dat p.b); eat(packet: dat p.a); }",
    );
    result.expect("both paths move both fields");
}

/// A statement after a `break` is reached by no path, so it ends no turn.
/// REQ-OWN-0104
#[test]
fn a_statement_after_a_break_ends_no_turn() {
    for body in [
        "drop(x); for erg i in 0..3 { break; x = Buffer[1]; }",
        "drop(x); loop { n += 1; if n > 2 { break; } continue; x = Buffer[1]; }",
    ] {
        let (source, result) = analyze_main(&format!("{SOURCE}{body}"));
        assert!(result.is_ok(), "{source}: {result:?}");
    }
}

/// A loop whose second turn acts while `kept` observes what `observed` names of the owner `a`, or
/// of the `Result` `r`, since the first one.
fn in_a_later_turn(observed: &str, action: &str) -> Result<(), SemanticErrorKind> {
    let declared = "struct Node { erg id: Int, erg bytes: Buffer, } \
        struct Pair { erg left: Node, erg right: Node, n: Int, } \
        struct Look { abs node: Node, } enum Kept { See(Look), Nothing, } \
        verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[2], }; } \
        verb end(erg n: Node) -> Int { return n.id; } \
        verb finish(dat n: Node) -> Int { return n.id; } \
        verb pair(dat p: Pair) -> Int { return p.n; } \
        verb same(abs n: Node) -> abs Node { return n; } \
        verb leftof(abs p: Pair) -> abs Node { return p.left; } ";
    let body = format!(
        "erg a = Pair {{ left: node(id: 1), right: node(id: 2), n: 3, }}; \
         erg r = Result[Node, Int].Ok(node(id: 1)); \
         case abs r {{ Result.Ok(v) => {{ println(int: v.id); }}, Result.Err(e) => {{ }}, }}; \
         erg other = node(id: 4); erg kept = Option[abs Node].None; erg k = 0; \
         loop {{ if k == 1 {{ {action} case abs kept {{ Option.Some(v) => {{ println(int: v.id); }}, \
         Option.None => {{ }}, }}; break; }} {observed} k += 1; }} return Ok(1);"
    );
    let source = format!("{declared}verb go() -> Result[Int, Int] {{ {body} }} verb main() {{}}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    analyze(&program).map(|_| ()).map_err(|error| error.kind)
}

const SEES_LEFT: &str = "kept = Option[abs Node].Some(a.left);";
const SEES_RESULT: &str =
    "case abs r { Result.Ok(v) => { kept = Option[abs Node].Some(v); }, Result.Err(e) => { }, };";

/// GitHub issue #307: a hand-over in a later turn was not judged against the view that an earlier
/// turn left outside the loop.
/// REQ-VIEW-0107
#[test]
fn what_an_earlier_turn_left_a_view_of_is_not_handed_over() {
    let through_a_verb = "kept = Option[abs Node].Some(same(n: abs a.left));";
    let of_the_whole = "kept = Option[abs Node].Some(leftof(p: abs a));";
    for (observed, action, name) in [
        (SEES_LEFT, "erg y = a.left; drop(y);", "a"),
        (SEES_LEFT, "erg y = a; drop(y);", "a"),
        (SEES_LEFT, "println(int: end(n: erg a.left));", "a"),
        (SEES_LEFT, "println(int: pair(p: dat a));", "a"),
        (SEES_LEFT, "other = a.left;", "a"),
        (SEES_LEFT, "a.right = a.left;", "a"),
        (SEES_LEFT, "erg p = Pair { left: a.left, right: node(id: 5), n: 1, }; drop(p);", "a"),
        (SEES_LEFT, "erg p = Option[Node].Some(a.left); drop(p);", "a"),
        (SEES_LEFT, "loop { erg y = a.left; drop(y); break; }", "a"),
        (through_a_verb, "erg y = a.left; drop(y);", "a"),
        (of_the_whole, "erg y = a.right; drop(y);", "a"),
        (SEES_RESULT, "erg y = r?; drop(y);", "r"),
        (SEES_RESULT, "case dat r { Result.Ok(v) => { drop(v); }, Result.Err(e) => { }, };", "r"),
        (SEES_RESULT, "return Ok(case dat r { Result.Ok(v) => v.id, Result.Err(e) => e, });", "r"),
    ] {
        let error = in_a_later_turn(observed, action).expect_err(action);
        assert!(
            matches!(&error, SemanticErrorKind::MoveFrozen { name: found, .. } if found == name),
            "{observed} {action}: {error:?}"
        );
    }
}

/// REQ-VIEW-0107
#[test]
fn what_no_view_of_an_earlier_turn_observes_is_handed_over() {
    let through_a_verb = "kept = Option[abs Node].Some(same(n: abs a.left));";
    let through_a_binding = "abs v = ref a.left; kept = Option[abs Node].Some(v);";
    for (observed, action) in [
        (SEES_LEFT, "erg y = a.right; drop(y);"),
        (SEES_LEFT, "println(int: end(n: erg a.right));"),
        (SEES_LEFT, "println(int: finish(n: dat other));"),
        (SEES_LEFT, "kept = Option[abs Node].None; erg y = a.left; drop(y);"),
        (SEES_LEFT, "kept = Option[abs Node].Some(other); erg y = a; drop(y);"),
        (through_a_verb, "erg y = a.right; drop(y);"),
        (through_a_binding, "erg y = a.right; drop(y);"),
        (SEES_RESULT, "kept = Option[abs Node].None; erg y = r?; drop(y);"),
        (SEES_RESULT, "erg y = other; drop(y);"),
    ] {
        in_a_later_turn(observed, action)
            .unwrap_or_else(|error| panic!("{observed} {action}: {error:?}"));
    }
}
