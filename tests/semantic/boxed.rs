//! `Boxed[T]`, the owner of one value in a block of its own, and the verb
//! `box` that builds it (ADR-0147). The contents take part in an action
//! through the role of the box: `abs` observes them, `ins` lends them and
//! `dat` hands over the box.

use actus::ast::{Program, TopLevelDecl};
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{BoxedFormError, SemanticError, SemanticErrorKind, analyze};

/// The declarations of `std::boxed` as a program that imports it sees them.
const STD_BOXED: &str = "enum BoxedError { AllocationFailure, }
meta effect(\"allocation\")
meta intrinsic(\"box\")
verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];
";

/// The types and verbs of the fixtures.
const FIXTURES: &str = "struct Part { n: Int, erg data: Buffer, }
struct Page { bytes: Array[u8, 70000], count: Int, erg title: Buffer, inner: Part, erg part: Part, }
struct Small { n: Int, }
struct Slot { erg page: Boxed[Page], n: Int, }
role Weigh { verb weigh(abs self: Self) -> Int; }
role Grow { verb grow(ins self: Self); }
role Eat { verb eat(dat self: Self) -> Int; }
perform Weigh for Page { verb weigh(abs self: Page) -> Int { return self.count; } }
perform Grow for Page { verb grow(ins self: Page) { self.count += 1; } }
perform Eat for Page { verb eat(dat self: Page) -> Int { return self.count; } }
verb look(abs page: Page) -> Int { return page.count; }
verb fill(ins page: Page) { page.count = 3; }
verb both(ins page: Page, abs other: Page) { page.count = other.count; }
verb keep(dat page: Page) -> Int { return page.count; }
verb own(erg page: Page) -> Int { return page.count; }
verb take(dat page: Boxed[Page]) -> Int { return page.count; }
verb see(abs page: Boxed[Page]) -> Int { return page.count; }
verb lend(ins page: Boxed[Page]) { page.count = 8; }
verb any[T](abs value: T) -> Int { return 1; }
verb eat_any[T](dat value: T) { }
verb inside[T](abs value: Boxed[T]) -> Int { return 1; }
verb length(abs bytes: Buffer) -> Int { return buffer_length(buffer: abs bytes); }
";

/// `source` after the declarations of `std::boxed`, whose verb `box` is
/// imported.
fn program(source: &str) -> Program {
    let (tokens, errors) = scan(&format!("{STD_BOXED}{source}"));
    assert!(errors.is_empty(), "{errors:?}");
    let mut program = parse(tokens).unwrap_or_else(|error| panic!("{error:?}\n{source}"));
    for declaration in &mut program.declarations {
        if let TopLevelDecl::ExternalVerb(verb) = declaration {
            verb.module_import = true;
        }
    }
    program
}

/// The first error of `source`.
fn error_of(source: &str) -> SemanticError {
    analyze(&program(source)).expect_err(source)
}

/// The code of the first error of `source`, or `None` when it is accepted.
fn code(source: &str) -> Option<String> {
    analyze(&program(source))
        .err()
        .map(|error| actus::diagnostics::semantic_diagnostic(&error).code().to_owned())
}

/// The message of the first error of `source`.
fn message(source: &str) -> String {
    let error = analyze(&program(source)).expect_err("the program is rejected");
    actus::diagnostics::semantic_diagnostic(&error).message().to_owned()
}

/// A program whose verb `run` owns the box `b` of a `Page` and does `body`.
fn with_page(body: &str) -> String {
    format!(
        "{FIXTURES}meta effect(\"allocation\") verb run(dat page: Boxed[Page]) {{ erg b = page; \
         {body} }}\n"
    )
}

/// Every body of `bodies` is accepted.
fn accepted(bodies: &[&str]) {
    for body in bodies {
        assert_eq!(code(&with_page(body)), None, "{body}");
    }
}

/// Every body is rejected with the code before it.
fn rejected(bodies: &[(&str, &str)]) {
    for (expected, body) in bodies {
        assert_eq!(code(&with_page(body)).as_deref(), Some(*expected), "{body}");
    }
}

/// REQ-STD-0019
#[test]
fn box_builds_a_struct_literal_or_an_array_constructor() {
    accepted(&[
        "erg x = box(value: dat Small { n: 1, }); drop(x);",
        "erg x = box(value: Small { n: 1, }); drop(x);",
        "erg x = box(dat (Small { n: 1, })); drop(x);",
        "erg x = box[Small](value: dat Small { n: 1, }); drop(x);",
        "erg x = box(value: dat Array[u8, 100000]()); drop(x);",
        "erg x = box(value: dat Slot { page: b, n: 1, }); drop(x);",
    ]);
}

/// REQ-STD-0019
#[test]
fn box_rejects_a_value_that_is_already_held() {
    rejected(&[
        ("E1164", "erg x = box(value: dat b); drop(x);"),
        ("E1164", "erg s = Small { n: 1, }; erg x = box(value: dat s); drop(x);"),
        ("E1164", "erg x = box(value: dat b.part); drop(x);"),
        ("E1164", "erg x = box(value: dat Buffer[3]); drop(x);"),
        ("E1164", "erg x = box(value: dat 4); drop(x);"),
        ("E1164", "erg x = box(value: dat Option[Int].Some(1)); drop(x);"),
        (
            "E1164",
            "erg x = box(value: dat if true { Small { n: 1, } } else { Small { n: 2, } }); drop(x);",
        ),
    ]);
    let made = format!("{FIXTURES}verb make() -> Small {{ return Small {{ n: 1, }}; }}\n");
    let call = "meta effect(\"allocation\") verb run() { drop(box(value: dat make())); }";
    assert_eq!(code(&format!("{made}{call}")).as_deref(), Some("E1164"));
}

/// REQ-STD-0019
#[test]
fn the_message_of_a_rejected_box_argument_says_what_it_is() {
    let source = with_page("erg s = Small { n: 1, }; erg x = box(value: dat s); drop(x);");
    assert_eq!(
        message(&source),
        "`box` builds its value directly in the block, so its argument is a struct literal or an \
         array constructor, not the binding `s`"
    );
}

/// The effect is on the signature of `box`.
///
/// REQ-STD-0018
#[test]
fn box_has_the_allocation_effect() {
    let call = "{ erg x = box(value: dat Small { n: 1, }); drop(x); }";
    for (expected, attributes) in [
        (Some("E1121"), ""),
        (Some("E1125"), "meta realtime "),
        (Some("E1125"), "meta realtime meta effect(\"allocation\") "),
        (None, "meta effect(\"allocation\") "),
    ] {
        let source = format!("{FIXTURES}{attributes}verb run() {call}");
        assert_eq!(code(&source).as_deref(), expected, "{attributes}");
    }
}

/// A box built by another verb brings the effect of that verb.
///
/// REQ-STD-0018
#[test]
fn a_caller_that_does_not_declare_the_effect_is_rejected() {
    let make = "meta effect(\"allocation\") verb make() -> Result[Boxed[Small], BoxedError] { \
                return box(value: dat Small { n: 1, }); }";
    let source = format!("{FIXTURES}{make} verb run() {{ drop(make()); }}");
    assert_eq!(code(&source).as_deref(), Some("E1121"));
}

/// REQ-STD-0020
#[test]
fn a_field_or_an_element_of_a_box_is_one_of_its_contents() {
    accepted(&[
        "b.count = b.count + 1; b.count += 2;",
        "b.bytes[69999] = 7; b.bytes[0] += 1; println(int: b.bytes[1] as Int);",
        "b.inner.n = 4; append(handle: ins b.title, byte: 1);",
        "erg s = Slot { page: b, n: 1, }; s.page.count = 5; s.page.bytes[1] = 2;",
    ]);
    rejected(&[
        ("E1031", "b.missing = 1;"),
        ("E1085", "b.bytes[70000] = 1;"),
        ("E1068", "b.bytes[0] = 300;"),
        ("E1086", "b[0] = 1;"),
    ]);
    let array = "verb run(ins b: Boxed[Array[u8, 4]]) { b[3] = 1; b[0] += b[3]; }";
    assert_eq!(code(array), None);
}

/// REQ-STD-0020
#[test]
fn a_parameter_of_the_type_of_the_contents_takes_them_by_role() {
    accepted(&[
        "println(int: look(page: abs b)); fill(page: ins b);",
        "erg s = Slot { page: b, n: 1, }; println(int: look(page: abs s.page)); fill(page: ins s.page);",
        "println(int: weigh(self: abs b)); grow(self: ins b);",
        "println(int: any[Page](value: abs b));",
    ]);
    rejected(&[
        ("E1016", "println(int: look(page: b));"),
        ("E1016", "fill(page: abs b);"),
        ("E1065", "both(page: ins b, other: abs b);"),
    ]);
}

/// A parameter of the type of the box takes the box itself.
///
/// REQ-STD-0020
#[test]
fn a_parameter_of_a_box_takes_the_box() {
    accepted(&[
        "println(int: see(page: abs b)); lend(page: ins b); println(int: take(page: dat b));",
        "println(int: inside(value: abs b));",
    ]);
    rejected(&[("E1005", "println(int: take(page: dat b)); println(int: b.count);")]);
}

/// A type parameter is the box, never its contents.
///
/// REQ-STD-0020
#[test]
fn a_type_parameter_is_the_box() {
    accepted(&["println(int: any(value: abs b)); eat_any(value: dat b);"]);
    rejected(&[
        ("E1005", "eat_any(value: dat b); println(int: b.count);"),
        ("E1025", "eat_any[Page](value: dat b);"),
    ]);
}

/// Freezing and suspension apply to the box.
///
/// REQ-STD-0020
#[test]
fn a_view_of_the_contents_freezes_the_box() {
    rejected(&[
        ("E1035", "abs v = ref b; b.count = 1; println(int: v.count);"),
        ("E1035", "abs v = ref b.title; b.count = 1; println(int: length(bytes: abs v));"),
        ("E1011", "abs v = ref b; println(int: take(page: dat b)); println(int: v.count);"),
        ("E1009", "abs v = ref b.part; drop(b); println(int: v.n);"),
    ]);
}

/// REQ-STD-0021
#[test]
fn the_contents_are_not_handed_over_by_value() {
    rejected(&[
        ("E1025", "println(int: keep(page: dat b));"),
        ("E1025", "println(int: own(page: erg b));"),
        ("E1025", "println(int: eat(self: dat b));"),
        ("E1027", "erg c: Page = b; println(int: c.count);"),
    ]);
}

/// REQ-STD-0021
#[test]
fn a_box_is_not_copied() {
    rejected(&[("E1021", "erg c = copy(value: abs b); println(int: c.count);")]);
    let marked = "meta copy struct Held { page: Boxed[Int], } verb main() {}";
    assert_eq!(code(marked).as_deref(), Some("E1146"));
}

/// REQ-STD-0021
#[test]
fn the_contents_of_a_box_are_not_a_view() {
    for contents in ["abs Page", "ins Page"] {
        let source = format!("{FIXTURES}verb run(abs b: Boxed[{contents}]) {{}}");
        assert_eq!(code(&source).as_deref(), Some("E1165"), "{contents}");
        assert_eq!(
            message(&source),
            format!(
                "`Boxed[T]` owns its contents, so `T` is a type without a role, not `{contents}`"
            )
        );
    }
}

/// REQ-STD-0018
#[test]
fn a_box_has_one_type_argument() {
    for (expected, contents) in
        [("E1053", "Boxed"), ("E1053", "Boxed[Page, Page]"), ("E1023", "Boxed[Missing]")]
    {
        let source = format!("{FIXTURES}verb run(abs b: {contents}) {{}}");
        assert_eq!(code(&source).as_deref(), Some(expected), "{contents}");
    }
}

/// The release of a box has a static depth.
///
/// REQ-STD-0021, REQ-TYPE-0003
#[test]
fn a_type_that_holds_itself_through_a_box_is_recursive() {
    for declaration in [
        "struct Node { n: Int, erg next: Option[Boxed[Node]], }",
        "struct Node { n: Int, erg next: Boxed[Node], }",
        "enum Node { Leaf(Int), Branch(Boxed[Node]), }",
        "struct Wrap[T] { erg value: Boxed[T], } struct Node { erg next: Wrap[Node], }",
    ] {
        assert_eq!(code(declaration).as_deref(), Some("E1044"), "{declaration}");
        let error = error_of(declaration);
        let expected = BoxedFormError::HoldsItself { type_name: "Node".to_owned() };
        assert_eq!(error.kind, SemanticErrorKind::Boxed(expected), "{declaration}");
    }
    let in_place = error_of("struct Node { erg all: Boxed[Node], erg one: Option[Node], }");
    assert!(matches!(in_place.kind, SemanticErrorKind::RecursiveType { .. }), "{in_place:?}");
}

/// A zeroed element has no block, so an array constructor makes no box; an
/// `Option` of one starts as `None`.
///
/// REQ-STD-0021
#[test]
fn an_array_constructor_makes_no_box() {
    rejected(&[
        ("E1166", "erg a = Array[Boxed[Page], 2](); a[0] = b;"),
        ("E1166", "erg a = Array[Slot, 2](); println(int: a[0].n);"),
        ("E1166", "erg a = Array[Array[Boxed[Page], 2], 2](); println(int: 1);"),
        ("E1166", "erg x = box(value: dat Array[Boxed[Page], 2]()); drop(x);"),
    ]);
    accepted(&[
        "erg a = Array[Option[Boxed[Page]], 2](); a[0] = Option[Boxed[Page]].Some(b);",
        "erg a = Array[Option[Slot], 2](); a[1] = Option[Slot].None;",
    ]);
    let first = "enum Kept { Page(Boxed[Int]), Empty, } verb run() { erg a = Array[Kept, 2](); }";
    assert_eq!(code(first).as_deref(), Some("E1166"));
    let last = "enum Kept { Empty, Page(Boxed[Int]), } verb run() { erg a = Array[Kept, 2](); }";
    assert_eq!(code(last), None);
}

/// A type that a program declares with a name of the language is told from the
/// type of the language by its identity: its zeroed value holds what its own
/// declaration says.
///
/// REQ-STD-0021, REQ-CG-0033
#[test]
fn a_zeroed_type_of_the_program_with_a_name_of_the_language_holds_a_box() {
    for declared in [
        "struct Option[T] { erg v: T, k: Int, }",
        "enum Option[T] { Some(T), None, }",
        "enum Option[T] { Both(T, T), None, Some(T), }",
    ] {
        let source = format!("{declared} verb run() {{ erg a = Array[Option[Boxed[Int]], 2](); }}");
        assert_eq!(code(&source).as_deref(), Some("E1166"), "{declared}");
    }
    let source = "enum Result[T, E] { Err(E), Ok(T), }
        verb run() { erg a = Array[Result[Int, Boxed[Int]], 2](); }";
    assert_eq!(code(source).as_deref(), Some("E1166"));
    let source = "enum Result[T, E] { Err(E), Ok(T), }
        verb run() { erg a = Array[Result[Boxed[Int], Int], 2](); }";
    assert_eq!(code(source), None);
}

/// An owner field of the contents moves as one of a struct does.
///
/// REQ-STD-0023
#[test]
fn an_owner_field_of_the_contents_moves_out() {
    accepted(&[
        "erg t = b.title; println(int: b.count + length(bytes: abs t));",
        "erg t = b.part.data; println(int: b.part.n + length(bytes: abs t));",
        "erg t = b.title; b.title = t; println(int: look(page: abs b));",
    ]);
    rejected(&[
        ("E1005", "erg t = b.title; println(int: look(page: abs b));"),
        ("E1005", "erg t = b.title; fill(page: ins b);"),
        ("E1005", "erg t = b.title; println(int: take(page: dat b));"),
        ("E1005", "erg t = b.title; println(int: length(bytes: abs b.title));"),
        ("E1010", "erg t = b.inner; println(int: t.n);"),
    ]);
}

/// A moved box is gone, and a dropped one too.
///
/// REQ-STD-0018
#[test]
fn a_box_moves_and_ends_like_any_owner() {
    accepted(&["erg c = b; println(int: c.count);", "drop(b);"]);
    rejected(&[
        ("E1005", "erg c = b; println(int: b.count);"),
        ("E1006", "drop(b); println(int: b.count);"),
    ]);
}

/// The type and the verb are found by identity, so a program that declares
/// its own keeps them.
///
/// REQ-STD-0018
#[test]
fn a_program_keeps_its_own_boxed_and_box() {
    let own = "struct Boxed[T] { value: T, n: Int, }
        struct Pair { x: Int, }
        verb box[T](dat value: T) -> Boxed[T] { return Boxed[T] { value: value, n: 1, }; }
        verb run(dat p: Pair) -> Int { erg b = box(value: dat p); return b.value.x + b.n; }
        verb zeroed() -> Int { erg a = Array[Boxed[Pair], 2](); return a[0].n; }";
    let (tokens, errors) = scan(own);
    assert!(errors.is_empty(), "{errors:?}");
    let program = parse(tokens).expect("the program parses");
    assert_eq!(analyze(&program).err().map(|error| error.kind), None);
}

/// The verbs of the tests below: each makes an array whose elements are, or
/// hold, values of its type parameter.
const ZEROING: &str = "struct Held[T] { erg value: T, n: Int, }
enum First[T] { Full(T), Empty, }
enum Last[T] { Empty, Full(T), }
verb zero[T]() -> Int { erg xs = Array[T, 4](); return 1; }
verb zero_held[T]() -> Int { erg xs = Array[Held[T], 4](); return 1; }
verb zero_nested[T]() -> Int { erg xs = Array[Array[T, 2], 4](); return 1; }
verb zero_first[T]() -> Int { erg xs = Array[First[T], 4](); return 1; }
verb zero_last[T]() -> Int { erg xs = Array[Last[T], 4](); return 1; }
verb zero_option[T]() -> Int { erg xs = Array[Option[T], 4](); return 1; }
verb zero_given[T](abs value: T) -> Int { return zero[T](); }
verb zero_outer[U]() -> Int { return zero[U](); }
verb zero_wrapped[U]() -> Int { return zero[Held[U]](); }
verb zero_free[U]() -> Int { return zero[Option[U]](); }
verb zero_deep[V]() -> Int { return zero_outer[V](); }
meta effect(\"allocation\")
verb zero_boxed[T]() -> Result[Boxed[Array[Held[T], 4]], BoxedError] {
    return box(value: dat Array[Held[T], 4]());
}
";

/// A generic verb that zeroes values of its type parameter, itself or through
/// the generic verbs it calls, is not given a type that holds a box.
///
/// REQ-STD-0021
#[test]
fn a_generic_verb_does_not_zero_a_box() {
    for (expected, call) in [
        (Some("E1166"), "zero[Boxed[Page]]()"),
        (Some("E1166"), "zero[Slot]()"),
        (Some("E1166"), "zero[Array[Boxed[Page], 3]]()"),
        (Some("E1166"), "zero_held[Boxed[Page]]()"),
        (Some("E1166"), "zero_nested[Boxed[Page]]()"),
        (Some("E1166"), "zero_first[Boxed[Page]]()"),
        (Some("E1166"), "zero_given(value: abs b)"),
        (Some("E1166"), "zero_outer[Boxed[Page]]()"),
        (Some("E1166"), "zero_wrapped[Boxed[Page]]()"),
        (Some("E1166"), "zero_deep[Slot]()"),
        (None, "zero[Page]()"),
        (None, "zero[Option[Boxed[Page]]]()"),
        (None, "zero_last[Boxed[Page]]()"),
        (None, "zero_option[Boxed[Page]]()"),
        (None, "zero_free[Boxed[Page]]()"),
        (None, "zero_given(value: abs b.count)"),
    ] {
        let source = format!("{ZEROING}{}", with_page(&format!("println(int: {call});")));
        assert_eq!(code(&source).as_deref(), expected, "{call}");
    }
    let boxed = with_page("erg x = zero_boxed[Boxed[Page]](); drop(x);");
    assert_eq!(code(&format!("{ZEROING}{boxed}")).as_deref(), Some("E1166"));
}

/// The message names the verb, its parameter and the type, at the place that
/// gives it.
///
/// REQ-STD-0021
#[test]
fn the_message_of_a_zeroed_type_argument_names_it() {
    let source = format!("{ZEROING}{}", with_page("println(int: zero_outer[Slot]());"));
    assert_eq!(
        message(&source),
        "`zero_outer` makes an array that zeroes values of its type parameter `U`, and a zeroed \
         `Slot` would hold a box without a block"
    );
    let program = program(&source);
    let error = analyze(&program).expect_err("the program is rejected");
    let text = format!("{STD_BOXED}{source}");
    assert_eq!(&text[error.span.start..error.span.end], "Slot");
}

/// A type parameter that has the name of a type of the program is not that
/// type.
///
/// REQ-STD-0021
#[test]
fn a_type_parameter_is_told_from_a_type_of_its_name() {
    let source = "struct T { erg page: Boxed[Int], }
        struct Holder { erg t: T, }
        verb zero[T]() -> Int { erg xs = Array[T, 2](); return 1; }";
    let run = |call: &str| format!("{source} verb run() -> Int {{ return {call}; }}");
    assert_eq!(code(&run("zero[Int]()")), None);
    assert_eq!(code(&run("zero[Holder]()")).as_deref(), Some("E1166"));
    let generic = format!("{source} verb run[T](abs held: T) -> Int {{ return zero[Holder](); }}");
    assert_eq!(code(&generic).as_deref(), Some("E1166"));
}

/// A box is found however deep it is held.
///
/// REQ-STD-0021
#[test]
fn a_deeply_held_box_is_found() {
    let mut source = String::from("struct L0 { erg page: Boxed[Int], }\n");
    for level in 1..=20 {
        source.push_str(&format!("struct L{level} {{ erg held: L{}, n: Int, }}\n", level - 1));
    }
    let array =
        format!("{source}verb run() {{ erg xs = Array[L20, 2](); println(int: xs[0].n); }}");
    assert_eq!(code(&array).as_deref(), Some("E1166"));
    let twice = "verb take(dat held: L20) {} verb run(dat a: L20) { take(held: dat a); \
                 println(int: a.n); }";
    assert_eq!(code(&format!("{source}{twice}")).as_deref(), Some("E1005"));
    let copied = format!("{source}meta copy struct Copied {{ held: L20, }}");
    assert_eq!(code(&copied).as_deref(), Some("E1146"));
}

/// The release of a box ends its contents and frees the block, so a drop
/// contract is one of the contents.
///
/// REQ-STD-0025
#[test]
fn a_box_has_no_drop_contract_of_its_own() {
    let source = format!(
        "{FIXTURES}perform Drop for Boxed[Small] {{ verb drop(ins self: Boxed[Small]) {{}} }}"
    );
    assert_eq!(code(&source).as_deref(), Some("E1169"));
    assert!(message(&source).contains("write the contract for `Small`"));
    let contents =
        format!("{FIXTURES}perform Drop for Small {{ verb drop(ins self: Small) {{}} }}");
    assert_eq!(code(&contents), None);
}

/// REQ-STD-0020
#[test]
fn a_loop_runs_over_the_index_space_of_a_boxed_array() {
    let source = "verb run(abs b: Boxed[Array[Int, 4]], abs p: Boxed[Int]) -> Int {
        erg total = 0; for erg i in LOOP { total += b[i]; } return total; }";
    assert_eq!(code(&source.replace("LOOP", "b")), None);
    assert_eq!(code(&source.replace("LOOP", "p")).as_deref(), Some("E1025"));
}

/// The verbs of the tests below.
const GENERIC: &str = "struct Store[T] { erg value: T, n: Int, }
verb number[T](abs store: Store[T]) -> Int { return store.n; }
verb raise[T](ins store: Store[T]) { store.n += 1; }
verb open_up[T](dat store: Store[T]) -> Int { return store.n; }
verb first[N: Usize](abs cells: Array[u8, N]) -> Int { return cells[0] as Int; }
verb weighs[T: Weigh](abs value: T) -> Int { return weigh(self: abs value); }
verb grows[T: Grow](ins value: T) { grow(self: ins value); }
verb eats[T: Eat](dat value: T) -> Int { return eat(self: dat value); }
verb counts[T: Numeric](erg value: T) -> Int { return 1; }
verb reads(abs value: dynamic Weigh) -> Int { return weigh(self: abs value); }
";

/// A parameter whose type has type parameters takes the contents of a box
/// when it observes or borrows them, never when it takes an owner.
///
/// REQ-STD-0020, REQ-STD-0021
#[test]
fn type_parameters_are_inferred_from_the_contents_of_a_box() {
    for (expected, body) in [
        (None, "println(int: number(store: abs s)); raise(store: ins s);"),
        (None, "println(int: first(cells: abs a));"),
        (Some("E1052"), "println(int: open_up(store: dat s));"),
        (Some("E1025"), "println(int: open_up[Int](store: dat s));"),
    ] {
        let source = format!(
            "{FIXTURES}{GENERIC}verb run(dat box_s: Boxed[Store[Int]], dat box_a: Boxed[Array[u8, 9]]) \
             {{ erg s = box_s; erg a = box_a; {body} }}"
        );
        assert_eq!(code(&source).as_deref(), expected, "{body}");
    }
}

/// A box performs a role that its contents perform when no method of the role
/// takes its receiver as an owner.
///
/// REQ-STD-0020
#[test]
fn a_box_performs_the_roles_that_its_contents_lend_themselves_to() {
    for (expected, body) in [
        (None, "println(int: weighs(value: abs b)); grows(value: ins b);"),
        (None, "println(int: weighs[Boxed[Page]](value: abs b));"),
        (None, "println(int: reads(value: abs b));"),
        (Some("E1054"), "println(int: eats(value: dat b));"),
        (Some("E1054"), "println(int: eats[Boxed[Page]](value: dat b));"),
        (Some("E1054"), "println(int: counts(value: b));"),
    ] {
        let source = format!("{GENERIC}{}", with_page(body));
        assert_eq!(code(&source).as_deref(), expected, "{body}");
    }
    let small = "println(int: CALL);";
    for (expected, call) in [("E1054", "weighs(value: abs s)"), ("E1116", "reads(value: abs s)")] {
        let source = format!(
            "{FIXTURES}{GENERIC}verb run(abs s: Boxed[Small]) {{ {} }}",
            small.replace("CALL", call)
        );
        assert_eq!(code(&source).as_deref(), Some(expected), "{call}");
    }
}

/// A view of a box as its contents freezes the box, and only a view observes
/// them: an owner of the contents is the box. A message names both types.
///
/// REQ-STD-0020, REQ-STD-0021
#[test]
fn a_view_of_a_box_as_its_contents_freezes_the_box() {
    let body = |body: &str| {
        format!(
            "{FIXTURES}verb seen(abs b: Boxed[Page]) -> abs Page {{ return ref b; }}\n\
             verb run(dat first: Boxed[Page], dat other: Boxed[Page], dat n: Int) {{ \
             erg b = first; erg c = other; {body} }}"
        )
    };
    for (expected, statements) in [
        (None, "abs p: Page = ref b; println(int: p.count); println(int: look(page: abs p));"),
        (None, "abs p: Page = ref if n == 1 { ref b } else { ref c }; println(int: p.count);"),
        (None, "abs p = ref seen(b: abs b); println(int: p.count); erg k = take(page: dat c);"),
        (Some("E1035"), "abs p: Page = ref b; b.count = 3; println(int: p.count);"),
        (Some("E1011"), "abs p: Page = ref b; b = c; println(int: p.count);"),
        (
            Some("E1011"),
            "abs p: Page = ref b; println(int: take(page: dat b)); println(int: p.count);",
        ),
        (Some("E1009"), "abs p = ref seen(b: abs b); drop(b); println(int: p.count);"),
        (Some("E1016"), "abs p: Page = ref b; fill(page: ins b); println(int: p.count);"),
    ] {
        assert_eq!(code(&body(statements)).as_deref(), expected, "{statements}");
    }
    for (declared, found) in [("erg p: Page = b;", "Page"), ("abs p: Small = ref b;", "Small")] {
        let error = error_of(&body(declared));
        let message = actus::diagnostics::render_semantic_error("", &error);
        let expected = format!("expected `{found}`, found `Boxed[Page]`");
        assert!(message.contains("E1027") && message.contains(&expected), "{message}");
    }
}
