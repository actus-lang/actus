//! The bodies that programs of straight-line code mean, by their text.

use crate::mira::declarations::Declarations;
use crate::semantic::{Analysis, JudgedBodies, analyze_program};

use super::{assert_bodies_hold, bodies_of};

/// The text of the bodies of `source`, which is accepted. Every body is valid.
/// REQ-CG-0102
fn text(source: &str) -> String {
    texts(source).into_iter().map(|(_, text)| text).collect()
}

/// The text of the bodies of `source` that have one of `names`, in the order of the program. Every
/// body of `source` is valid.
pub(super) fn bodies_named(names: &[&str], source: &str) -> String {
    let named = texts(source).into_iter().filter(|(name, _)| names.contains(&name.as_str()));
    named.map(|(_, text)| text).collect()
}

/// The name and the text of each body of `source`.
fn texts(source: &str) -> Vec<(String, String)> {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = crate::parser::parse(tokens).expect("the program parses");
    texts_of(&analyze_program(&program).expect("the program is accepted"))
}

/// The text of the body `name` of `source`, a module of the standard library, which declares the
/// verbs that the language performs.
pub(super) fn library_body(name: &str, source: &str) -> String {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the program parses");
    crate::modules::DeclarationRegistry::resolve_only_module("std", &mut program);
    let analysis = crate::semantic::analyze_accepted(&program, &JudgedBodies::default());
    let named = texts_of(&analysis.expect("the program is accepted")).into_iter();
    named.filter(|(named, _)| named == name).map(|(_, text)| text).collect()
}

/// The name and the text of each body that `analysis` judged.
fn texts_of(analysis: &Analysis) -> Vec<(String, String)> {
    let declarations = Declarations::of(analysis);
    let bodies = bodies_of(analysis).into_iter().map(|(name, body)| {
        let body = body.unwrap_or_else(|missing| panic!("{name}: {missing}"));
        assert_eq!(body.faults(&declarations), [], "{body}");
        (body.name.clone(), body.to_string())
    });
    bodies.collect()
}

/// REQ-CG-0100, REQ-CG-0105
#[test]
fn an_operator_acts_when_its_two_sides_are_ready() {
    let source = r#"
verb sum(erg left: Int, erg right: Int) -> Int {
    erg total = left + right * 2;
    return -total;
}
"#;
    let expected = r#"
body sum
    _0: result, Int
    _1: parameter left, Int
    _2: parameter right, Int
    _3: binding total, Int
    _4: temporary, Int
block 0:
    storage _3
    storage _4
    _4 = _2 * 2: Int
    _3 = _1 + _4
    no storage _4    # of the end of a scope
    _0 = - _3
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0099, REQ-CG-0105
#[test]
fn a_place_that_is_lent_takes_a_new_value() {
    let source = r#"
struct Page { erg size: Int, }
verb grow(ins page: Page) {
    page.size += 1;
    page.size = page.size as u8 as Int;
}
"#;
    let expected = r#"
body grow
    _0: parameter page, ins <root>::Page
    _1: temporary, u8
block 0:
    _0.size = _0.size + 1: Int
    storage _1
    _1 = _0.size as u8
    _0.size = _1 as Int
    no storage _1    # of the end of a scope
    return    # of the end of a scope
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0099, REQ-CG-0105
#[test]
fn an_owner_that_is_stored_is_handed_over() {
    let source = r#"
struct Page { erg size: Int, erg text: Buffer, }
verb bound(dat text: Buffer) -> Page { return Page { size: 3, text: text, }; }
"#;
    let expected = r#"
body bound
    _0: result, erg <root>::Page
    _1: parameter text, dat Buffer
block 0:
    _0 = <root>::Page { size: 3: Int, text: hand over _1 }
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0099, REQ-CG-0105
#[test]
fn a_view_observes_its_owner_and_a_part_of_it_can_leave() {
    let source = r#"
struct Page { erg size: Int, erg text: Buffer, }
verb unbound(dat page: Page) -> Buffer {
    erg text = page.text;
    {
        abs seen = ref text;
        erg first = seen[0];
    }
    return text;
}
"#;
    let expected = r#"
body unbound
    _0: result, erg Buffer
    _1: parameter page, dat <root>::Page
    _2: binding text, erg Buffer
    _3: binding seen, abs Buffer
    _4: binding first, u8
    _5: temporary, Int
block 0:
    storage _2
    _2 = hand over _1.text
    storage _3
    _3 = observe _2
    storage _4
    storage _5
    _5 = 0: Int
    _4 = _3[_5]
    no storage _5    # of the end of a scope
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    _0 = hand over _2
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0098, REQ-CG-0105
///
/// The owner is a temporary of the scope of the view.
#[test]
fn a_view_of_a_value_that_nobody_owns_has_an_owner_beside_it() {
    let source = r#"
verb seen() -> u8 {
    abs view = ref Buffer[4];
    return view[1];
}
"#;
    let expected = r#"
body seen
    _0: result, u8
    _1: temporary, erg Buffer
    _2: binding view, abs Buffer
    _3: temporary, Int
block 0:
    storage _1
    _1 = Buffer[4: Int]
    storage _2
    _2 = observe _1
    storage _3
    _3 = 1: Int
    _0 = _2[_3]
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    end _1    # of the end of a scope
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0092, REQ-CG-0105
#[test]
fn a_constructor_gives_each_slot_its_value() {
    let source = r#"
enum Shape { Dot, Line(Int, Int), }
verb line(erg from: Int) -> Option[Shape] {
    return Option[Shape].Some(Shape.Line(from, from + 1));
}
"#;
    let expected = r#"
body line
    _0: result, erg Option[<root>::Shape]
    _1: parameter from, Int
    _2: temporary, erg <root>::Shape
    _3: temporary, Int
block 0:
    storage _2
    storage _3
    _3 = _1 + 1: Int
    _2 = <root>::Shape variant 1(0: _1, 1: _3)
    no storage _3    # of the end of a scope
    _0 = Option[<root>::Shape] variant 0(0: hand over _2)
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0106
#[test]
fn an_element_is_read_before_a_later_part_can_stop_the_program() {
    let source = r#"
verb first(abs cells: Array[Int, 4], erg by: Int) -> Int { return cells[by] + 1 / by; }
"#;
    let expected = r#"
body first
    _0: result, Int
    _1: parameter cells, abs Array[Int, 4]
    _2: parameter by, Int
    _3: temporary, Int
    _4: temporary, Int
    _5: temporary, Int
block 0:
    storage _3
    storage _4
    _4 = _2
    _3 = _1[_4]
    no storage _4    # of the end of a scope
    storage _5
    _5 = 1: Int / _2
    _0 = _3 + _5
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0106
#[test]
fn fields_are_evaluated_in_the_order_they_are_written() {
    let source = r#"
struct Pair { erg a: Int, erg b: Int, }
verb pair(erg x: Int) -> Pair { return Pair { b: x / 2, a: x * 3, }; }
"#;
    let expected = r#"
body pair
    _0: result, erg <root>::Pair
    _1: parameter x, Int
    _2: temporary, Int
    _3: temporary, Int
block 0:
    storage _2
    _2 = _1 / 2: Int
    storage _3
    _3 = _1 * 3: Int
    _0 = <root>::Pair { b: _2, a: _3 }
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0055, REQ-CG-0105
#[test]
fn a_literal_and_a_constant_have_the_type_of_their_record() {
    let source = r#"
const LIMIT: u8 = 200;
verb limits() -> f32 {
    erg low: i8 = -128;
    erg most = LIMIT;
    erg text = "a";
    drop(text);
    return 1.5;
}
"#;
    let expected = r#"
body limits
    _0: result, f32
    _1: binding low, i8
    _2: binding most, u8
    _3: binding text, String
block 0:
    storage _1
    _1 = -128: i8
    storage _2
    _2 = <root>::LIMIT: u8
    storage _3
    _3 = "a": String
    _0 = 1.5: f32
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    no storage _1    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0105
#[test]
fn a_field_of_a_pack_takes_a_number_of_its_width() {
    let source = r#"
pack Flags { erg storage: u8; layout little; fields { erg low: u8 at 0; } }
verb set(ins flags: Flags) { flags.low = 7; }
"#;
    let expected = r#"
body set
    _0: parameter flags, ins <root>::Flags
block 0:
    _0.low = 7: u8
    return    # of the end of a scope
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0082, REQ-CG-0105
#[test]
fn a_part_of_a_box_is_a_part_of_its_contents() {
    let source = r#"
struct Cell { erg n: Int, }
verb inner(abs cell: Boxed[Cell]) -> Int { return cell.n; }
"#;
    let expected = r#"
body inner
    _0: result, Int
    _1: parameter cell, abs Boxed[<root>::Cell]
block 0:
    _0 = _1.contents.n
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0103, REQ-CG-0105
#[test]
fn a_return_ends_the_storage_of_every_scope_that_it_leaves() {
    let source = r#"
verb early(erg n: Int) -> Int {
    erg once = n;
    {
        erg twice = once * 2;
        return twice;
    }
}
"#;
    let expected = r#"
body early
    _0: result, Int
    _1: parameter n, Int
    _2: binding once, Int
    _3: binding twice, Int
block 0:
    storage _2
    _2 = _1
    storage _3
    _3 = _2 * 2: Int
    _0 = _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0098
#[test]
fn a_type_parameter_is_an_owner_unless_only_a_number_is_given_for_it() {
    let source = r#"
verb same[T](dat value: T) -> T { return value; }
verb number[T: Numeric](erg value: T) -> T { return value; }
"#;
    let expected = r#"
body same
    _0: result, erg T
    _1: parameter value, dat T
block 0:
    _0 = hand over _1
    return
body number
    _0: result, T
    _1: parameter value, T
block 0:
    _0 = _1
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// REQ-CG-0099
///
/// A name that stands alone hands nothing over, and a value that stands alone has an owner.
#[test]
fn a_statement_reads_a_name_and_owns_what_it_makes() {
    let source = r#"
verb alone(dat text: Buffer) -> Buffer {
    text;
    Buffer[2];
    return text;
}
"#;
    let expected = r#"
body alone
    _0: result, erg Buffer
    _1: parameter text, dat Buffer
    _2: temporary, abs Buffer
    _3: temporary, erg Buffer
block 0:
    storage _2
    _2 = observe _1
    no storage _2    # of the end of a scope
    storage _3
    _3 = Buffer[2: Int]
    end _3    # of the end of a scope
    no storage _3    # of the end of a scope
    _0 = hand over _1
    return
"#;
    assert_eq!(text(source), expected.trim_start());
}

/// The analysis of a program with a verb, a method, a constant and a pack.
fn judged() -> Analysis {
    let source = "const LIMIT: Int = 3; role Sized { verb size(abs self: Self) -> Int; } \
struct Page { size: Int, } \
perform Sized for Page { verb size(abs self: Page) -> Int { return self.size; } } \
verb main() -> Int { erg page = Page { size: LIMIT, }; return size(self: abs page); }";
    let (tokens, _) = crate::lexer::scan(source);
    let program = crate::parser::parse(tokens).expect("the program parses");
    analyze_program(&program).expect("the program is accepted")
}

/// REQ-CG-0114
#[test]
fn every_callable_of_an_accepted_program_has_a_body() {
    let analysis = judged();
    assert_bodies_hold(&analysis);
    let bodies = bodies_of(&analysis).into_iter().map(|(_, body)| body.expect("it is built").name);
    assert_eq!(bodies.collect::<Vec<_>>(), ["Sized for Page::size", "main"]);
}

/// REQ-CG-0114
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "the identity of a callable is missing at ")]
fn a_callable_without_its_record_stops_the_compiler() {
    let mut analysis = judged();
    analysis.bodies.clear();
    assert_bodies_hold(&analysis);
}

/// REQ-CG-0114, REQ-CG-0102
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "the bodies break their rules (REQ-CG-0114)")]
fn a_body_that_breaks_a_rule_stops_the_compiler() {
    let mut analysis = judged();
    for declaration in &mut analysis.program.declarations {
        if let crate::ast::TopLevelDecl::Verb(verb) = declaration {
            verb.span = crate::lexer::SourceSpan::new(0, 1);
        }
    }
    assert_bodies_hold(&analysis);
}
