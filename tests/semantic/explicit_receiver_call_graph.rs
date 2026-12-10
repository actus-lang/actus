//! BUG-0162: the call graph of the `bounded` and `stack_limit` contracts
//! (src/semantic/analyzer/bounded/graph.rs, `expression_calls`) links a role
//! method for the explicit form `name(self: ROLE x)` exactly as for the method
//! form: recursion between role methods, an open `dynamic` dispatch set and a
//! native claim reached through a role method are seen in both forms.

use crate::explicit_receiver_parity::assert_outcome;

const STEPS: &str = "struct S { v: Int, } \
role Step { verb first(abs self: Self) -> Int; verb second(abs self: Self) -> Int; } ";

/// The ADR-0095 contract is checked in the explicit form.
/// BUG-0162
#[test]
fn bounded_mutual_recursion_between_role_methods_is_rejected() {
    let source = format!(
        "{STEPS}perform Step for S {{ \
         meta bounded(max_call_depth: 8u32) verb first(abs self: S) -> Int {{ \
         return second(self: abs self); }} \
         meta bounded(max_call_depth: 8u32) verb second(abs self: S) -> Int {{ \
         return first(self: abs self); }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("bounded mutual", &source, "E1130");
}

/// The ADR-0103 contract is checked in the explicit form.
/// BUG-0162
#[test]
fn stack_limit_mutual_recursion_between_role_methods_is_rejected() {
    let source = format!(
        "{STEPS}perform Step for S {{ \
         meta stack_limit(bytes: 256u32) verb first(abs self: S) -> Int {{ \
         return second(self: abs self); }} \
         meta stack_limit(bytes: 256u32) verb second(abs self: S) -> Int {{ \
         return first(self: abs self); }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("stack_limit mutual", &source, "E1858");
}

/// The ADR-0103 contract is checked in the explicit form.
/// BUG-0162
#[test]
fn stack_limit_rejects_an_open_dynamic_dispatch_set_in_the_explicit_form() {
    let source = "struct File { value: Int, } \
         role Writer { verb write(abs self: Self) -> Int; } \
         role Logger { verb write(abs self: Self) -> Int; } \
         perform Logger for File { verb write(abs self: File) -> Int { return self.value; } } \
         meta stack_limit(bytes: 256u32) verb send(abs writer: dynamic Writer) -> Int { \
         return write(self: abs writer); } verb main() -> Int { return 0; }";
    assert_outcome("open dynamic", source, "E1862");
}

/// The ADR-0103 contract is checked in the explicit form.
/// BUG-0162
#[test]
fn stack_limit_sees_a_native_claim_reached_through_a_role_method() {
    let source = format!(
        "{STEPS}perform Step for S {{ verb first(abs self: S) -> Int {{ return native(); }} \
         verb second(abs self: S) -> Int {{ return 2; }} }} \
         unsafe extern \"C\" verb native() -> Int; \
         meta stack_limit(bytes: 256u32) verb run(abs s: S) -> Int {{ \
         return first(self: abs s); }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome("native claim", &source, "E1861");
}

/// A verb `seek` that takes `self` and a role method `seek` of another type:
/// the call `seek(self: abs b)` can take either.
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

/// The call takes the role method, which calls itself: the recursion is
/// reported with no other candidate named.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_colliding_call_through_the_role_method_makes_a_bounded_recursion() {
    let source = format!(
        "{SEEK}perform Seek for B {{ \
         meta bounded(max_call_depth: 8u32) verb seek(abs self: B) -> Int {{ \
         return seek(self: abs self); }} }} \
         verb seek(abs self: A) -> Int {{ return 1; }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(!message.contains("may call"), "{message}");
}

/// The call takes the role method `Seek::seek`, which declares no bounded
/// contract, so the bounded verb is refused for that callee, not for a
/// recursion through the verb `seek`.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_colliding_call_that_takes_an_unbounded_role_method_is_refused_as_unbounded() {
    let source = format!(
        "{SEEK}perform Seek for B {{ verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta bounded(max_call_depth: 8u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1130");
    assert!(message.contains("callee `seek` declares no bounded contract"), "{message}");
}

/// BUG-0162
#[test]
fn a_colliding_call_that_recurses_on_neither_path_is_accepted() {
    let source = format!(
        "{SEEK}perform Seek for B {{ verb seek(abs self: B) -> Int {{ return 2; }} }} \
         verb seek(abs self: A, abs b: B) -> Int {{ return 1; }} \
         meta stack_limit(bytes: 256u32) verb run(abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source).0, "accepted");
}

/// The call takes the role method `Seek::seek`, which does not call the verb
/// `seek`, so the `stack_limit` verb has no recursive path.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_colliding_call_that_takes_the_role_method_is_not_a_stack_limit_recursion() {
    let source = format!(
        "{SEEK}perform Seek for B {{ verb seek(abs self: B) -> Int {{ return 2; }} }} \
         meta stack_limit(bytes: 256u32) verb seek(abs self: A, abs b: B) -> Int {{ \
         return seek(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), ("accepted".to_owned(), String::new()));
}

/// A verb `probe` that takes `self: A` and a role method `probe` performed for
/// `B`: the call `probe(self: abs x)` takes the one whose `self` takes the
/// type of `x` (REQ-TYPE-0012), and the call graph holds that edge alone.
const PROBE: &str = "struct A { v: Int, } struct B { v: Int, } \
role Probe { verb probe(abs self: Self) -> Int; } ";

/// The call takes the role method, so the recursion of the verb
/// `probe` is not on a path of the `stack_limit` root.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_stack_limit_root_does_not_reach_a_verb_its_call_does_not_take() {
    let source = format!(
        "{PROBE}perform Probe for B {{ verb probe(abs self: B) -> Int {{ return 2; }} }} \
         verb probe(abs self: A) -> Int {{ return probe(self: abs self); }} \
         meta stack_limit(bytes: 256u32) verb run(abs b: B) -> Int {{ \
         return probe(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), ("accepted".to_owned(), String::new()));
}

/// The call takes the role method, so the recursion of the verb
/// `probe` is not on a path of the `bounded` root.
///
/// REQ-EFF-0004, BUG-0162, BUG-0204
#[test]
fn a_bounded_root_does_not_reach_a_verb_its_call_does_not_take() {
    let source = format!(
        "{PROBE}perform Probe for B {{ meta bounded(max_call_depth: 4u32) \
         verb probe(abs self: B) -> Int {{ return 2; }} }} \
         verb probe(abs self: A) -> Int {{ return probe(self: abs self); }} \
         meta bounded(max_call_depth: 5u32) verb run(abs b: B) -> Int {{ \
         return probe(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), ("accepted".to_owned(), String::new()));
}

/// The call takes the role method, so the native verb that only the
/// verb `probe` calls needs no `stack_limit` claim.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_stack_limit_root_does_not_reach_a_native_call_its_call_does_not_take() {
    let source = format!(
        "{PROBE}perform Probe for B {{ verb probe(abs self: B) -> Int {{ return 2; }} }} \
         unsafe extern \"C\" verb native() -> Int; \
         verb probe(abs self: A) -> Int {{ return native(); }} \
         meta stack_limit(bytes: 256u32) verb run(abs b: B) -> Int {{ \
         return probe(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    assert_eq!(diagnostic(&source), ("accepted".to_owned(), String::new()));
}

/// The call takes the verb, whose recursion is reported as the
/// recursion of the verb, with no other candidate named.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_call_that_takes_the_verb_reaches_the_recursion_of_the_verb() {
    let source = format!(
        "{PROBE}perform Probe for B {{ verb probe(abs self: B) -> Int {{ return 2; }} }} \
         verb probe(abs self: A) -> Int {{ return probe(self: abs self); }} \
         meta stack_limit(bytes: 256u32) verb run(abs a: A) -> Int {{ \
         return probe(self: abs a); }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1858");
    assert!(!message.contains("may call"), "{message}");
}

/// The call takes the role method, whose recursion is reported as
/// the recursion of the role method, with no other candidate named.
///
/// REQ-EFF-0004, BUG-0162
#[test]
fn a_call_that_takes_the_role_method_reaches_the_recursion_of_the_role_method() {
    let source = format!(
        "{PROBE}perform Probe for B {{ verb probe(abs self: B) -> Int {{ \
         return probe(self: abs self); }} }} \
         verb probe(abs self: A) -> Int {{ return 1; }} \
         meta stack_limit(bytes: 256u32) verb run(abs b: B) -> Int {{ \
         return probe(self: abs b); }} verb main() -> Int {{ return 0; }}"
    );
    let (code, message) = diagnostic(&source);
    assert_eq!(code, "E1858");
    assert!(!message.contains("may call"), "{message}");
}
