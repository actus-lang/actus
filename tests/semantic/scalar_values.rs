//! A scalar has no ownership state (ADR-0126): every read of a scalar binding
//! copies it and leaves it usable. An array moves like every aggregate, and
//! a value of a type parameter moves like a resource.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ArrayCopyError, SemanticErrorKind, analyze};

const PRELUDE: &str = "meta copy struct Pt { x: Int, } struct Grid { cells: Array[Pt, 2], } \
struct Slot { number: Int, } \
verb take(erg n: Int) -> Int { return n; } \
verb take_dat(dat n: Int) -> Int { return n; } \
verb take_flag(dat flag: Bool) -> Bool { return flag; } ";

fn analyze_source(source: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!("{PRELUDE}verb main() -> Int {{ {body} }}"))
}

fn is_use_after_move(error: &SemanticErrorKind) -> bool {
    match error {
        SemanticErrorKind::UseAfterMove { .. } => true,
        SemanticErrorKind::ArrayCopy(copy) => matches!(**copy, ArrayCopyError::UseAfterMove { .. }),
        _ => false,
    }
}

/// REQ-COPY-0017, REQ-COPY-0018
#[test]
fn accepts_binding_a_scalar_and_reading_the_source() {
    for (ty, value) in
        [("Int", "1"), ("Bool", "true"), ("u8", "1"), ("f64", "1.0"), ("Usize", "1"), ("i32", "1")]
    {
        let body = format!("erg a: {ty} = {value}; erg b = a; erg c = a; return 0;");
        analyze_main(&body).unwrap_or_else(|error| panic!("{ty}: {error:?}"));
    }
}

/// REQ-COPY-0018
#[test]
fn accepts_reusing_an_erg_scalar_parameter_after_binding_it() {
    analyze_source(
        "verb reuse(erg n: Int) -> Int { erg m = n; return n + m; } \
         verb main() -> Int { erg a: Int = 1; return reuse(n: a); }",
    )
    .expect("the parameter stays usable");
}

/// REQ-COPY-0018, REQ-COPY-0019
#[test]
fn accepts_reading_a_scalar_after_passing_it_to_a_dat_parameter() {
    analyze_main("erg a: Int = 1; erg r = take_dat(n: a); return a + r;")
        .expect("a scalar given to dat is copied");
    analyze_main(
        "erg f: Bool = true; erg r = take_flag(flag: f); if f && r { return 1; } return 0;",
    )
    .expect("a bool given to dat is copied");
}

/// REQ-COPY-0018, REQ-COPY-0019
#[test]
fn accepts_reading_a_scalar_after_passing_it_to_an_erg_parameter() {
    analyze_main("erg a: Int = 1; erg r = take(n: a); return a + r;")
        .expect("a scalar given to erg is copied");
}

/// REQ-COPY-0018
#[test]
fn accepts_reading_a_scalar_after_storing_it_in_a_payload_or_a_field() {
    analyze_main("erg a: Int = 1; erg o = Option[Int].Some(a); drop(o); return a;")
        .expect("an enum payload copies a scalar");
    analyze_main("erg a: Int = 1; erg s = Slot { number: a, }; return a + s.number;")
        .expect("a field initializer copies a scalar");
}

/// REQ-COPY-0020, REQ-COPY-0021
#[test]
fn accepts_a_written_copy_as_an_erg_or_dat_argument() {
    analyze_main("erg a: Int = 1; erg r = take(n: copy(value: abs a)); return a + r;")
        .expect("a copy is an owned value for an erg parameter");
    analyze_main("erg a: Int = 1; erg r = take_dat(n: copy(value: abs a)); return a + r;")
        .expect("a copy is an owned value for a dat parameter");
}

/// REQ-COPY-0021
#[test]
fn accepts_a_written_copy_as_a_return_a_payload_and_a_field() {
    analyze_main(
        "erg a: Int = 1; erg o = Option[Int].Some(copy(value: abs a)); drop(o); return a;",
    )
    .expect("a copy in a payload");
    analyze_main("erg a: Int = 1; erg s = Slot { number: copy(value: abs a), }; return a;")
        .expect("a copy in a field initializer");
    analyze_main("erg a: Int = 1; return copy(value: abs a);").expect("a copy as a return");
}

/// REQ-OWN-0035, REQ-OWN-0036
#[test]
fn rejects_reading_an_array_of_copy_elements_after_binding_it() {
    let error = analyze_main("erg xs = Array[Pt, 2](); erg ys = xs; return xs[0].x;")
        .expect_err("the array moved");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-OWN-0035, REQ-OWN-0036
#[test]
fn rejects_reading_an_array_of_copy_elements_after_a_field_initializer() {
    let error =
        analyze_main("erg xs = Array[Pt, 2](); erg g = Grid { cells: xs, }; return xs[0].x;")
            .expect_err("the array moved");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-COPY-0024, REQ-COPY-0025
#[test]
fn accepts_a_written_copy_of_an_array_of_copy_elements() {
    analyze_main(
        "erg xs = Array[Pt, 2](); erg ys = copy(value: abs xs); return xs[0].x + ys[0].x;",
    )
    .expect("the written copy leaves the source usable");
}

/// REQ-COPY-0004
#[test]
fn keeps_rejecting_a_copy_of_an_array_of_resources() {
    let error =
        analyze_main("erg xs = Array[Buffer, 2](); erg ys = copy(value: abs xs); return 0;")
            .expect_err("a resource array is not a copy type");
    let expected = ArrayCopyError::Elements { element: "Buffer".to_owned() };
    assert_eq!(error, SemanticErrorKind::ArrayCopy(Box::new(expected)));
}

/// REQ-OWN-0037
#[test]
fn rejects_two_payloads_of_one_value_of_a_type_parameter() {
    let source = "verb wrap[T](dat item: T) -> Option[T] { \
        erg o = Option[T].Some(item); erg again = Option[T].Some(item); return o; } \
        verb main() -> Int { return 0; }";
    let error = analyze_source(source).expect_err("the payload moved the item");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-OWN-0037
#[test]
fn rejects_a_value_of_a_type_parameter_stored_twice() {
    let source = "struct Holder[T] { erg held: T, } \
        verb twice[T](dat item: T) -> Int { \
        erg a = Holder[T] { held: item, }; erg b = Holder[T] { held: item, }; return 0; } \
        verb main() -> Int { return 0; }";
    let error = analyze_source(source).expect_err("the field initializer moved the item");
    assert!(is_use_after_move(&error), "{error:?}");
}

/// REQ-COPY-0034
#[test]
fn a_binding_moves_a_buffer_and_copies_a_string() {
    let twice =
        |declaration: &str| analyze_main(&format!("{declaration} erg b = a; erg c = a; return 0;"));
    let error = twice("erg a: Buffer = Buffer[4];").expect_err("a buffer has one owner");
    assert!(is_use_after_move(&error), "{error:?}");
    twice("erg a: String = \"x\";").expect("a string is a value");
}

const VALUE_PRELUDE: &str = "struct P { x: Int, } \
verb other(erg n: Int) -> Int { return n; } \
verb erg_int(erg n: Int) -> Int { return n; } \
verb dat_int(dat n: Int) -> Int { return n; } \
verb erg_flag(erg flag: Bool) -> Bool { return flag; } \
verb dat_flag(dat flag: Bool) -> Bool { return flag; } \
verb erg_p(erg p: P) -> Int { return p.x; } ";

fn analyze_value(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    analyze_source(&format!(
        "{VALUE_PRELUDE}verb main() -> Int {{ erg a: Int = 1; erg p = P {{ x: 3, }}; \
         erg xs = Array[Int, 2](); {body} }}"
    ))
}

/// REQ-COPY-0022
#[test]
fn accepts_a_scalar_expression_as_an_erg_or_dat_argument() {
    for (label, argument) in [
        ("operator", "a + 1"),
        ("literal", "2"),
        ("call result", "other(n: 2)"),
        ("field read", "p.x"),
        ("element read", "xs[0]"),
    ] {
        for verb in ["erg_int", "dat_int"] {
            let body = format!("return {verb}(n: {argument}) + a + p.x + xs[0];");
            analyze_value(&body).unwrap_or_else(|error| panic!("{verb} {label}: {error:?}"));
        }
    }
}

/// REQ-COPY-0022
#[test]
fn accepts_a_comparison_as_an_erg_or_dat_bool_argument() {
    for verb in ["erg_flag", "dat_flag"] {
        let body = format!("if {verb}(flag: a > 0) {{ return 1; }} return 0;");
        analyze_value(&body).unwrap_or_else(|error| panic!("{verb}: {error:?}"));
    }
}

/// REQ-OWN-0038
#[test]
fn accepts_a_struct_literal_as_an_erg_argument() {
    analyze_value("return erg_p(p: P { x: 1, });")
        .unwrap_or_else(|error| panic!("an owned temporary (ADR-0129): {error:?}"));
}

/// What the exit lists of the program do, with each binding named by its role,
/// ownership state and access state instead of its name, so that a generated
/// local and an explicit owner in the same place compare equal.
fn exit_lists(model: &actus::semantic::SemanticModel) -> Vec<String> {
    let bindings = model
        .bindings
        .iter()
        .map(|binding| format!("{:?} {:?} {:?}", binding.role, binding.ownership, binding.access));
    let scopes = model.cleanup_plans.iter().map(|scope| format!("{:?}", scope.actions));
    let returns = model.return_unwind_plans.iter().flat_map(|plan| &plan.scopes);
    let loops = model.loop_unwind_plans.iter().flat_map(|plan| &plan.scopes);
    let unwinds = returns.chain(loops).map(|scope| format!("{:?}", scope.actions));
    bindings.chain(scopes).chain(unwinds).collect()
}

/// Whether `action` releases the binding `index`.
fn names(action: &actus::semantic::CleanupAction, index: usize) -> bool {
    use actus::semantic::CleanupAction;
    match action {
        CleanupAction::DropBinding { binding_index }
        | CleanupAction::DropRemainingFields { binding_index, .. }
        | CleanupAction::DropPayloadField { binding_index, .. }
        | CleanupAction::ResetArena { binding_index }
        | CleanupAction::ReleaseHeldValue { binding_index } => *binding_index == index,
        CleanupAction::EndBorrow { .. } => false,
    }
}

/// A scalar expression passed as an `abs` argument is evaluated where it stands and makes no
/// binding: the exit lists are those of a program that names the value first, at the end of a
/// block, at a `break` and at a `return`.
///
/// REQ-OWN-0136
#[test]
fn a_scalar_argument_ends_with_its_call_like_a_named_value() {
    let read = "verb read(abs value: u32) { println(int: value as Int); } ";
    for (label, argument, explicit) in [
        ("block", "read(value: abs (n + 1u32));", "erg e: u32 = n + 1u32; read(value: abs e);"),
        (
            "break",
            "loop { read(value: abs (n + 1u32)); break; }",
            "loop { erg e: u32 = n + 1u32; read(value: abs e); break; }",
        ),
        (
            "return",
            "if n > 0u32 { read(value: abs (n * 2u32)); return 1; }",
            "if n > 0u32 { erg e: u32 = n * 2u32; read(value: abs e); return 1; }",
        ),
    ] {
        let program = |body: &str| {
            format!("{read}verb main() -> Int {{ erg n: u32 = 1u32; {body} return 0; }}")
        };
        let with_argument = analyze_source(&program(argument)).expect(label);
        let with_explicit = analyze_source(&program(explicit)).expect(label);
        assert_eq!(with_argument.bindings.len() + 1, with_explicit.bindings.len(), "{label}");
        let local = with_explicit.bindings.iter().position(|binding| binding.name == "e");
        let local = local.unwrap_or_else(|| panic!("{label}: the program declares `e`"));
        let mut explicit_exits = exit_lists(&with_explicit);
        explicit_exits.remove(local);
        assert_eq!(exit_lists(&with_argument), explicit_exits, "{label}");
        let returns = with_explicit.return_unwind_plans.iter().flat_map(|plan| &plan.scopes);
        let loops = with_explicit.loop_unwind_plans.iter().flat_map(|plan| &plan.scopes);
        let mut scopes = with_explicit.cleanup_plans.iter().chain(returns).chain(loops);
        assert!(
            scopes.all(|scope| scope.actions.iter().all(|action| !names(action, local))),
            "{label}: a scalar is never released"
        );
    }
}

/// REQ-OWN-0066, BUG-0211
#[test]
fn source_code_cannot_name_a_generated_local() {
    let declarations = "verb read(abs value: u32) { println(int: value as Int); } \
                        verb load() -> Result[u32, Bool] { return Ok(1u32); } \
                        struct Box { v: u32, } ";
    for (label, after) in [
        ("returned", "return Ok(__actus_generated_0);"),
        ("stored in an aggregate", "erg b = Box { v: __actus_generated_0, }; return Ok(b.v);"),
        ("viewed after the call", "abs keep = ref __actus_generated_0; return Ok(n);"),
        ("passed to another call", "read(value: abs __actus_generated_0); return Ok(n);"),
    ] {
        let source = format!(
            "{declarations}verb f() -> Result[u32, Bool] {{ erg n: u32 = 1u32; erg next: u32 = n + load()?; read(value: abs next); {after} }}"
        );
        let error = analyze_source(&source).expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::UndeclaredIdentifier { name } if name == "__actus_generated_0"),
            "{label}: {error:?}"
        );
    }
    let model = analyze_source(&format!(
        "{declarations}verb f() -> Result[u32, Bool] {{ erg __actus_generated_0: u32 = 5u32; \
         erg next: u32 = 1u32 + load()?; read(value: abs next); return Ok(__actus_generated_0); }}"
    ))
    .expect("a source binding keeps its own name");
    let names: Vec<_> = model
        .bindings
        .iter()
        .filter(|binding| binding.name.starts_with("__actus_generated_"))
        .map(|binding| binding.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["__actus_generated_0", "__actus_generated_1"],
        "the generated local avoids it"
    );
}
