//! A call `name(self: ROLE x, ...)` is costed and linked by the declaration it
//! resolves to (REQ-TYPE-0012): BUG-0204, the bounded budget reads the
//! contract of the role method the call takes, not the verb of its name
//! (src/semantic/analyzer/bounded/recursion.rs); BUG-0205, inside a performed
//! method the call graph links the method of the type the call takes, not the
//! method of the same `perform` (src/semantic/analyzer/bounded/call_edges.rs).

/// The code and the message that analysing `source` reports.
fn diagnostic(source: &str) -> (String, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    match actus::semantic::analyze(&program) {
        Ok(_) => ("accepted".to_owned(), String::new()),
        Err(error) => {
            let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
            (diagnostic.code().to_owned(), diagnostic.message().to_owned())
        }
    }
}

fn accepted() -> (String, String) {
    ("accepted".to_owned(), String::new())
}

/// A verb `seek` that takes `self: A` and a role method `seek` performed for
/// `B`.
const SEEK: &str = "struct A { v: Int, } struct B { v: Int, } \
role Seek { verb seek(abs self: Self) -> Int; } ";

/// The call takes the role method of depth 4, which fits the depth 8 of the
/// verb; the verb's own depth is not the cost of the call.
///
/// REQ-EFF-0004, BUG-0204
#[test]
fn a_call_of_a_role_method_of_the_verbs_name_costs_the_methods_depth() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta bounded(max_call_depth: 4u32) \
         verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta bounded(max_call_depth: 8u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

const STEP: &str = "struct S { v: Int, } role Step { verb first(abs self: Self) -> Int; } \
perform Step for S { meta bounded(max_call_depth: 8u32) \
verb first(abs self: S) -> Int { return 1; } } ";

/// The role method declares depth 8, so a call of it needs depth 9.
///
/// REQ-EFF-0004, BUG-0204
#[test]
fn a_call_of_a_role_method_costs_its_declared_depth() {
    let source = format!(
        "{STEP}meta bounded(max_call_depth: 4u32) verb run(abs s: S) -> Int {{ \
         return first(self: abs s); }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("allows 4, but the body requires 9"), "{message}");
}

/// REQ-EFF-0004, BUG-0204
#[test]
fn a_call_of_a_role_method_within_its_depth_is_accepted() {
    let source = format!(
        "{STEP}meta bounded(max_call_depth: 9u32) verb run(abs s: S) -> Int {{ \
         return first(self: abs s); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// Methods `seek` performed for `B` and for `C`.
const TWO_SEEKS: &str = "struct B { v: Int, } struct C { v: Int, } \
role Seek { verb seek(abs self: Self) -> Int; } ";

/// The method of `B` hands a `C` to the method of `C`: no recursive path, and
/// the depth 4 of that method fits.
///
/// REQ-EFF-0004, BUG-0205
#[test]
fn a_performed_method_that_calls_the_method_of_another_type_is_not_recursive() {
    let source = format!(
        "{TWO_SEEKS}perform Seek for C {{ meta bounded(max_call_depth: 4u32) \
         verb seek(abs self: C) -> Int {{ return 3; }} }} \
         perform Seek for B {{ meta bounded(max_call_depth: 8u32) \
         verb seek(abs self: B) -> Int {{ erg c: C = C {{ v: 1, }}; \
         return seek(self: abs c); }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// The same, under `meta stack_limit`, which reads the same graph.
///
/// REQ-EFF-0004, BUG-0205
#[test]
fn a_stack_limit_method_that_calls_the_method_of_another_type_is_not_recursive() {
    let source = format!(
        "{TWO_SEEKS}perform Seek for C {{ verb seek(abs self: C) -> Int {{ return 3; }} }} \
         perform Seek for B {{ meta stack_limit(bytes: 256u32) \
         verb seek(abs self: B) -> Int {{ erg c: C = C {{ v: 1, }}; \
         return seek(self: abs c); }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// The method of `C` hands a `B` back to the method of `B`: the two methods
/// form a recursive path. The contracts bound iterations only, so the budget
/// of each call fits and the path is what is refused.
///
/// REQ-EFF-0004, BUG-0205
#[test]
fn two_performed_methods_of_different_types_that_call_each_other_are_recursive() {
    let source = format!(
        "{TWO_SEEKS}perform Seek for C {{ meta bounded(max_iterations: 4u32) \
         verb seek(abs self: C) -> Int {{ erg b: B = B {{ v: 1, }}; \
         return seek(self: abs b); }} }} \
         perform Seek for B {{ meta bounded(max_iterations: 4u32) \
         verb seek(abs self: B) -> Int {{ erg c: C = C {{ v: 1, }}; \
         return seek(self: abs c); }} }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("recursive call path"), "{message}");
}

/// The method of `B` hands its own receiver to `seek`: itself.
///
/// REQ-EFF-0004, BUG-0205
#[test]
fn a_performed_method_that_calls_itself_stays_recursive() {
    let source = format!(
        "{TWO_SEEKS}perform Seek for B {{ meta bounded(max_call_depth: 8u32) \
         verb seek(abs self: B) -> Int {{ return seek(self: abs self); }} }} \
         verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("recursive call path"), "{message}");
}

/// The call of `leaf` costs its own call and the one that `leaf` allows, wherever it stands.
///
/// REQ-EFF-0007
#[test]
fn every_part_that_a_verb_evaluates_is_counted() {
    let leaf = "meta bounded(max_calls: 0u32) verb leaf() -> Int { return 1; } ";
    for (label, body) in [
        ("index", "a[leaf()] = 1;"),
        ("compound index", "a[leaf()] += 1;"),
        ("guard", "erg n = case c { _ if leaf() == 1 => 4, _ => 5, };"),
        ("bound", "for erg i in 0..leaf() { }"),
        ("length", "erg b = Buffer[leaf()];"),
        ("condition", "if leaf() == 1 { }"),
    ] {
        let verb = |limit: u32| {
            format!(
                "{leaf}meta bounded(max_calls: {limit}u32) meta effect(\"allocation\") \
                 verb run(erg c: Int, ins a: Array[Int, 3]) {{ {body} }} verb main() -> Int {{ return 0; }}"
            )
        };
        assert_eq!(diagnostic(&verb(1)), accepted(), "{label}");
        assert_eq!(diagnostic(&verb(0)).0, "E1130", "{label}");
    }
}

const LEAF: &str = "const TWO: Int = 2; meta bounded(max_calls: 0u32, max_iterations: 0u32) \
verb leaf() -> Int { return 1; } ";

/// A verb with `contract` and `body`, which may call `leaf` and takes `n` and `rows`.
fn run(contract: &str, body: &str) -> String {
    format!(
        "{LEAF}meta bounded({contract}) meta effect(\"allocation\") \
         verb run(erg n: Int, abs rows: Array[Array[Int, 2], 3]) {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    )
}

/// What a turn costs is counted for every turn, and has no limit when only a run tells how many
/// there are; what no turn costs is zero.
///
/// REQ-EFF-0009
#[test]
fn a_loop_of_an_unknown_count_has_no_budget_of_what_it_does() {
    for body in [
        "for erg i in 0..n { leaf(); }",
        "for erg i in 0..n { erg b = Buffer[4]; }",
        "for erg i in 0..4 { for erg j in 0..n { leaf(); } }",
    ] {
        let limits = "max_calls: 900u32, max_allocations: 900u32";
        let (code, message) = diagnostic(&run(limits, body));
        assert_eq!(code, "E1130", "{body}");
        assert!(message.contains("unbounded path"), "{body}: {message}");
        let other = match body.contains("leaf") {
            true => "max_allocations: 0u32",
            false => "max_calls: 0u32",
        };
        assert_eq!(diagnostic(&run(other, body)), accepted(), "{body}");
    }
}

/// Literals, constants and the type of an array tell how many turns a loop takes.
///
/// REQ-EFF-0009
#[test]
fn the_count_of_a_loop_is_computed() {
    for (header, count) in
        [("0..(2 + 2)", 4), ("TWO..(TWO * 4)", 6), ("-2..3", 5), ("5..TWO", 0), ("rows", 3)]
    {
        let verb = |limit: u32| {
            let limits = format!("max_calls: {limit}u32, max_iterations: {limit}u32");
            run(&limits, &format!("for erg i in {header} {{ leaf(); }}"))
        };
        assert_eq!(diagnostic(&verb(count)), accepted(), "{header}");
        if count > 0 {
            assert_eq!(diagnostic(&verb(count - 1)).0, "E1130", "{header}");
        }
    }
}

/// The array that a loop reads tells the turns, and no array that has its name in another scope.
///
/// GitHub issue #325
/// REQ-EFF-0009
#[test]
fn the_turns_of_a_loop_are_counted_by_the_array_that_it_reads() {
    for (body, count) in [
        // A later array of the name has 3 elements, and one of another block has 5.
        ("if n > 0 { erg xs = Array[Int, 9](); LOOP } erg xs = Array[Int, 3](); return 0;", 9),
        (
            "case n { 1 => { erg xs = Array[Int, 40](); LOOP }, _ => { }, }; \
             erg xs = Array[Int, 1](); return 0;",
            40,
        ),
        (
            "if n > 0 { erg xs = Array[Int, 3](); LOOP } else { erg xs = Array[Int, 5](); LOOP } \
             return 0;",
            5,
        ),
        // The scope that declares the array is closed when the contract is proven.
        ("for erg k in 0..2 { erg xs = Array[Int, 3](); LOOP } return 0;", 8),
        ("{ { erg xs = Array[Int, 7](); LOOP } } return 0;", 7),
        ("case held { Held.Full(xs) => { LOOP }, Held.Empty => { }, }; return 0;", 2),
        // The array is no name.
        ("for erg x in rows[1] { n += x; } return n;", 6),
        ("for erg x in grid.cells { n += x; } return n;", 4),
        ("for erg x in Array[Int, 3]() { n += x; } return n;", 3),
        ("for erg x in limited { n += x; } return n;", 8),
    ] {
        let source = |limit: u32| {
            let body = body.replace("LOOP", "for erg x in xs { println(int: x); }");
            format!(
                "const LIMIT: Usize = 8; struct Grid {{ cells: Array[Int, 4], }} \
                 enum Held {{ Full(Array[Int, 2]), Empty, }} \
                 meta bounded(max_iterations: {limit}u32) \
                 verb count(erg n: Int, erg held: Held, abs rows: Array[Array[Int, 6], 2], \
                 abs grid: Grid, abs limited: Array[Int, LIMIT]) -> Int {{ {body} }} \
                 verb main() -> Int {{ return 0; }}"
            )
        };
        assert_eq!(diagnostic(&source(count)), accepted(), "{body}");
        assert_eq!(diagnostic(&source(count - 1)).0, "E1130", "{body}");
    }
}

/// REQ-EFF-0010
#[test]
fn a_value_that_the_language_makes_is_not_a_call() {
    let body = "erg a = Array[Int, 3](); erg s = Arena[64](); erg o = Option[Int].Some(1); \
                erg k = case abs o { Option.Some(v) => v, _ => 0, };";
    assert_eq!(diagnostic(&run("max_calls: 0u32, max_call_depth: 0u32", body)), accepted());
}

/// What a callee does not declare of its calls or its depth is not known: of a verb, a generic
/// verb and a role method. The message names the callee and what it declares.
///
/// REQ-EFF-0011
#[test]
fn a_limit_that_a_callee_does_not_declare_is_not_known() {
    let callees = |declared: &str| {
        format!(
            "struct S {{ n: Int, }} role Step {{ meta bounded({declared}) verb step(abs self: Self) -> Int; }} \
             perform Step for S {{ meta bounded({declared}) verb step(abs self: S) -> Int {{ return 1; }} }} \
             meta bounded({declared}) verb leaf() -> Int {{ return 1; }} \
             meta bounded({declared}) verb same[T](abs t: T) -> Int {{ return 1; }} "
        )
    };
    for call in ["leaf()", "same(t: abs s)", "step(self: abs s)"] {
        let callee = call.split('(').next().expect("a name");
        for limit in ["max_calls: 9u32", "max_call_depth: 9u32"] {
            let dimension = limit.split(':').next().expect("a dimension");
            let caller = format!(
                "meta bounded({limit}) verb run(abs s: S) -> Int {{ return {call}; }} \
                 verb main() -> Int {{ return 0; }}"
            );
            let only_turns = callees("max_iterations: 0u32");
            let (code, message) = diagnostic(&format!("{only_turns}{caller}"));
            assert_eq!(code, "E1130", "{call} {limit}");
            let expected = format!("callee `{callee}` declares no `{dimension}`");
            assert!(message.contains(&expected), "{call} {limit}: {message}");
            let declared = callees("max_iterations: 0u32, max_calls: 0u32, max_call_depth: 0u32");
            assert_eq!(diagnostic(&format!("{declared}{caller}")), accepted(), "{call} {limit}");
        }
        let unlimited = format!(
            "{}meta bounded(max_iterations: 9u32) verb run(abs s: S) -> Int {{ return {call}; }} \
             verb main() -> Int {{ return 0; }}",
            callees("max_iterations: 0u32")
        );
        assert_eq!(diagnostic(&unlimited), accepted(), "{call} without a limit of calls");
    }
}

/// A call of an intrinsic costs one call of depth one.
///
/// REQ-EFF-0011
#[test]
fn an_intrinsic_costs_one_call() {
    let run = |calls: u32| {
        format!(
            "meta bounded(max_calls: {calls}u32, max_call_depth: 1u32) \
             verb run(abs b: Buffer) -> Int {{ return buffer_length(buffer: abs b) as Int; }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    assert_eq!(diagnostic(&run(1)), accepted());
    assert_eq!(diagnostic(&run(0)).0, "E1130");
}
