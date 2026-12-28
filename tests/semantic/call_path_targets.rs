//! The paths of calls that `meta bounded`, `meta realtime` and `meta stack_limit` ask about: each
//! call goes on in the one body that its callee names (ADR-0095).

/// `Run` performed by `A`, which only reads, and by `B`, which calls `helper` with an `A`.
const PATHS: &str = "struct A { n: Int, } struct B { n: Int, } \
role Run { METHOD verb run(abs self: Self) -> Int; } \
perform Run for A { METHOD verb run(abs self: A) -> Int { return self.n; } } \
perform Run for B { METHOD verb run(abs self: B) -> Int { return helper(x: self.n); } } \
HELPER verb helper(erg x: Int) -> Int { erg made = TAKEN { n: x, }; return run(self: abs made); } \
TOP verb top() -> Int { return helper(x: 3); } verb main() -> Int { return top(); }";

/// [`PATHS`] with an owner of the type `taken` in `helper` and the contracts of its verbs.
fn paths(taken: &str, [method, helper, top]: [&str; 3]) -> String {
    let source = PATHS.replace("TAKEN", taken).replace("METHOD", method);
    source.replace("HELPER", helper).replace("TOP", top)
}

/// The code of the error of `source`; `None` when it is accepted.
fn code(source: &str) -> Option<String> {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program parses");
    let error = actus::semantic::analyze(&program).err()?;
    Some(actus::diagnostics::semantic_diagnostic(&error).code().to_owned())
}

const REALTIME: [&str; 3] = ["", "", "meta realtime"];
const BOUNDED: [&str; 3] = [
    "meta bounded(max_call_depth: 1u32, max_calls: 1u32)",
    "meta bounded(max_call_depth: 2u32, max_calls: 2u32)",
    "meta bounded(max_call_depth: 8u32, max_calls: 8u32)",
];

/// `helper` hands an `A` to `run`, so the method that `B` performs is on no path of `top`.
/// REQ-EFF-0004, REQ-CG-0095
#[test]
fn a_call_goes_on_in_the_method_that_its_participant_performs() {
    assert_eq!(code(&paths("A", REALTIME)), None);
    assert_eq!(code(&paths("B", REALTIME)).as_deref(), Some("E1129"));
    let run_of_b = "return helper(x: self.n);";
    let bounded = paths("A", BOUNDED).replace(run_of_b, "return self.n;");
    assert_eq!(code(&bounded), None);
}

/// Two roles declare `go`, and `Cell` performs both.
/// REQ-EFF-0004, REQ-CG-0095
#[test]
fn a_method_of_another_role_with_the_same_name_is_another_body() {
    let source = |said: &str| {
        format!(
            "struct Cell {{ n: Int, }} role Tell {{ verb go(abs self: Self) -> Int; }} \
             role Say {{ verb go(abs self: Self) -> Int; }} \
             verb say_it[T: Say](abs t: T) -> Int {{ return go(self: abs t); }} \
             perform Tell for Cell {{ meta realtime verb go(abs self: Cell) -> Int {{ \
             return say_it(t: abs self); }} }} \
             perform Say for Cell {{ verb go(abs self: Cell) -> Int {{ return {said}; }} }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    assert_eq!(code(&source("self.n")), None);
    assert_eq!(code(&source("say_it(t: abs self)")).as_deref(), Some("E1129"));
}

/// The call `ask(t: ..)` makes the instance for the type it hands over, and `run` in it is the
/// method of that type. On a `dynamic` participant it can be the method of every type.
/// REQ-EFF-0004, REQ-CG-0095
#[test]
fn an_instance_goes_on_in_the_method_of_its_type() {
    let source = |mode: &str, taken: &str| {
        let asked = match mode {
            "" => "verb ask[T: Run](abs t: T) -> Int { return run(self: abs t); }",
            _ => "verb ask(abs t: dynamic Run) -> Int { return run(self: abs t); }",
        };
        format!(
            "struct A {{ n: Int, }} struct B {{ n: Int, }} \
             role Run {{ verb run(abs self: Self) -> Int; }} \
             perform Run for A {{ verb run(abs self: A) -> Int {{ return self.n; }} }} \
             perform Run for B {{ verb run(abs self: B) -> Int {{ return again(); }} }} \
             verb again() -> Int {{ erg b = B {{ n: 1, }}; return run(self: abs b); }} {asked} \
             meta realtime verb top() -> Int {{ erg made = {taken} {{ n: 1, }}; \
             return ask(t: abs made); }} verb main() -> Int {{ return 0; }}"
        )
    };
    assert_eq!(code(&source("", "A")), None);
    assert_eq!(code(&source("", "B")).as_deref(), Some("E1129"));
    assert_eq!(code(&source("dynamic", "A")).as_deref(), Some("E1129"));
}

/// What a call names is known once its participants are, so a fault of a participant comes first.
/// REQ-EFF-0004
#[test]
fn a_fault_of_a_participant_is_reported_before_a_path_of_calls() {
    let source = |left: &str| {
        format!(
            "verb again(erg n: Int) -> Int {{ return other(n: n); }} \
             verb other(erg n: Int) -> Int {{ return again(n: {left}); }} \
             meta realtime verb top() -> Int {{ return again(n: 2); }} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    assert_eq!(code(&source("n")).as_deref(), Some("E1129"));
    assert_eq!(code(&source("true")).as_deref(), Some("E1025"));
}

/// The call of an instance leads to the calls of its verb, also with its type argument written.
/// REQ-EFF-0004, REQ-EFF-0012
#[test]
fn a_written_type_argument_hides_no_native_call() {
    for call in ["helper(x: 3)", "helper[Int](x: 3)"] {
        let source = format!(
            "unsafe extern \"C\" verb getpid() -> i32; \
             verb helper[T](erg x: T) -> Int {{ return getpid() as Int; }} \
             meta stack_limit(bytes: 4096u32) verb top() -> Int {{ return {call}; }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_eq!(code(&source).as_deref(), Some("E1861"), "{call}");
    }
}
