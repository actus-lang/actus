//! BUG-0203: the direct-recursion check of `meta bounded` and of
//! `meta realtime` (src/semantic/calls/effects.rs) decides by the verb or role
//! method a call resolves to (REQ-TYPE-0012), not by the name of the callee. A
//! call is a recursion only when it takes the verb being analysed itself, or,
//! in a performed method, the method that the same `perform` target performs.

/// A verb `seek` that takes `self: A` and a role method `seek` performed for
/// `B`: the call `seek(self: abs b)` takes the role method, the call
/// `seek(self: abs self, ...)` takes the verb.
const SEEK: &str = "struct A { v: Int, } struct B { v: Int, } \
role Seek { verb seek(abs self: Self) -> Int; } ";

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

/// The bounded verb `seek` hands `b` to the bounded role method `seek` of
/// `B`, another declaration: the call is not a recursion of the verb.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_bounded_verb_that_calls_a_role_method_of_its_name_is_accepted() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta bounded(max_iterations: 4u32) \
         verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta bounded(max_iterations: 8u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// The program of bug #203: the bounded verb `seek` that hands `b` to the
/// role method `seek` of `B` is not refused for a recursive call path.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_bounded_call_depth_through_a_role_method_of_its_name_is_not_a_recursion() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta bounded(max_call_depth: 8u32) \
         verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta bounded(max_call_depth: 8u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    let (_, message) = diagnostic(&source);
    assert!(!message.contains("recursive call path"), "{message}");
}

/// The realtime verb `seek` hands `b` to the role method `seek` of `B`: the
/// call is not a recursion of the verb.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_verb_that_calls_a_role_method_of_its_name_is_accepted() {
    let source = format!(
        "{SEEK}perform Seek for B {{ verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta realtime verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// A bounded verb that calls itself stays a recursive call path.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_bounded_verb_that_calls_itself_stays_recursive() {
    let source = "struct A { v: Int, } meta bounded(max_call_depth: 8u32) \
         verb seek(abs self: A) -> Int { return seek(self: abs self); } \
         verb main() -> Int { return 0; }";
    let (code, message) = diagnostic(source);
    assert_eq!(code, "E1130");
    assert!(message.contains("recursive call path"), "{message}");
}

/// A realtime verb that calls itself stays an unbounded recursion.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_verb_that_calls_itself_stays_recursive() {
    let source = "struct A { v: Int, } meta realtime \
         verb seek(abs self: A) -> Int { return seek(self: abs self); } \
         verb main() -> Int { return 0; }";
    assert_eq!(diagnostic(source).0, "E1129");
}

/// The name `seek` is also a role method, but the call hands `self: A` and
/// takes the bounded verb itself: a recursive call path.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_bounded_call_that_takes_the_verb_of_a_shared_name_stays_recursive() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta bounded(max_call_depth: 8u32) \
         verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta bounded(max_call_depth: 8u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs self, b: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("recursive call path"), "{message}");
}

/// The name `seek` is also a role method, but the call hands `self: A` and
/// takes the realtime verb itself: an unbounded recursion.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_call_that_takes_the_verb_of_a_shared_name_stays_recursive() {
    let source = format!(
        "{SEEK}perform Seek for B {{ verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta realtime verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs self, b: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source).0, "E1129");
}

/// A realtime performed method that hands its own type to the role method of
/// its name takes itself: an unbounded recursion.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_role_method_that_calls_itself_stays_recursive() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta realtime verb seek(abs self: B) -> Int {{ \
         return seek(self: abs self); }} }} \
         verb seek(abs self: A) -> Int {{ return 1; }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source).0, "E1129");
}

/// A realtime performed method `seek` that hands `A` to the verb `seek`, a
/// different declaration, does not call itself.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_role_method_that_calls_the_verb_of_its_name_is_accepted() {
    let source = format!(
        "{SEEK}perform Seek for B {{ meta realtime verb seek(abs self: B) -> Int {{ \
         erg a: A = A {{ v: 1, }}; return seek(self: abs a); }} }} \
         verb seek(abs self: A) -> Int {{ return 1; }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), accepted());
}

/// A realtime method `seek` performed for `B` that hands a `C` to the method
/// `seek` performed for `C` does not call itself.
///
/// REQ-EFF-0004, BUG-0203
#[test]
fn a_realtime_role_method_that_calls_the_method_of_another_type_is_accepted() {
    let source = "struct B { v: Int, } struct C { v: Int, } \
         role Seek { verb seek(abs self: Self) -> Int; } \
         perform Seek for C { verb seek(abs self: C) -> Int { return 3; } } \
         perform Seek for B { meta realtime verb seek(abs self: B) -> Int { \
         erg c: C = C { v: 1, }; return seek(self: abs c); } } \
         verb main() -> Int { return 0; }";
    assert_eq!(diagnostic(source), accepted());
}

/// The method `seek` of one role reaches itself through the `seek` of another role, which a
/// `dynamic` receiver dispatches to.
///
/// REQ-EFF-0004, REQ-CG-0095
#[test]
fn a_realtime_method_that_reaches_itself_through_another_role_stays_recursive() {
    let source = "struct A { v: Int, } struct D { v: Int, } \
         role First { verb seek(abs self: Self, abs other: dynamic Second) -> Int; } \
         role Second { verb seek(abs self: Self) -> Int; } \
         perform Second for A { meta realtime verb seek(abs self: A) -> Int { \
         erg d = D { v: 1, }; return seek(self: abs d, other: abs self); } } \
         perform First for D { meta realtime verb seek(abs self: D, abs other: dynamic Second) \
         -> Int { return seek(self: abs other); } } verb main() -> Int { return 0; }";
    assert_eq!(diagnostic(source).0, "E1129");
}

/// Forty verbs, each of which calls the next one twice, have more paths of calls than can be
/// walked one by one; each verb is followed once.
///
/// REQ-EFF-0004
#[test]
fn the_calls_of_a_verb_are_followed_once() {
    for contract in ["bounded(max_call_depth: DEPTHu32)", "stack_limit(bytes: 65536u32)"] {
        let meta = |index: usize| contract.replace("DEPTH", &(50 - index).to_string());
        let verbs = (0..40)
            .map(|index| {
                let next = index + 1;
                format!(
                    "meta {} verb v{index}() -> Int {{ return v{next}() + v{next}(); }} ",
                    meta(index)
                )
            })
            .collect::<String>();
        let last = format!("meta {} verb v40() -> Int {{ return 1; }} ", meta(40));
        let main = "verb main() -> Int { return 0; }";
        assert_eq!(diagnostic(&format!("{verbs}{last}{main}")), accepted(), "{contract}");
    }
}
