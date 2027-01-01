//! Unit tests of what each form of expression hands over, read back from the records of whole
//! programs: the table of REQ-CG-0082, row by row.

use crate::ast::Holding;

use super::NodeYield;
use super::judged_tests::judged;
use super::tests::{held, owned};

const FORMS: &str = "struct Cell { n: u16, b: Buffer, }
struct Pair[T] { first: T, }
const LIMIT: u16 = 9u16;
verb read(erg n: u8) -> Result[u8, Int] { return Ok(n); }
verb sized[N: Usize]() -> Usize { return N; }
verb made(erg n: u8, erg c: Bool) -> Result[Int, Int] {
    erg literals = Array[u32, 2]();
    erg text = \"a\";
    erg bytes = Buffer[4];
    erg flags = !c && n < 3;
    erg sum = 1 + n;
    erg turned = ~n;
    erg shifted = 1u32 << n;
    erg wrapped = n +% 1;
    erg wide = n as u64;
    erg taken = read(n: n)?;
    erg cell = Cell { n: 1, b: Buffer[2], };
    erg found = Option[u8].Some(n);
    erg pair = Pair[u8] { first: n, };
    erg first = pair.first;
    erg width = cell.n + LIMIT;
    erg byte = bytes[0];
    literals[1] = 7u32;
    literals[0] = literals[1];
    drop(found);
    return Ok(0);
}
verb main() -> Int { return 0; }";

/// REQ-CG-0082, REQ-CG-0052
#[test]
fn a_form_that_makes_a_value_hands_it_over_owned() {
    let judged = judged(FORMS);
    for (text, expected) in [
        ("7u32", "u32"),
        ("\"a\"", "String"),
        ("Buffer[4]", "Buffer"),
        ("!c", "Bool"),
        ("n < 3", "Bool"),
        ("!c && n < 3", "Bool"),
        ("1 + n", "u8"),
        ("~n", "u8"),
        ("1u32 << n", "u32"),
        ("n +% 1", "u8"),
        ("n as u64", "u64"),
    ] {
        assert_eq!(judged.handed("made", text), owned(expected), "{text}");
    }
}

/// REQ-CG-0082
#[test]
fn a_form_that_reads_a_part_hands_over_what_the_part_holds() {
    let judged = judged(FORMS);
    for (text, expected) in [
        ("n", "u8"),
        ("LIMIT", "u16"),
        ("read(n: n)?", "u8"),
        ("pair.first", "u8"),
        ("cell.n", "u16"),
        ("cell.n + LIMIT", "u16"),
        ("bytes[0]", "u8"),
        ("literals[1]", "u32"),
    ] {
        assert_eq!(judged.handed("made", text), owned(expected), "{text}");
    }
    assert_eq!(judged.handed("sized", "N"), owned("Usize"));
}

/// The literal and the constructor name their type, whatever they are made of.
/// REQ-CG-0082
#[test]
fn a_struct_literal_and_a_constructor_have_the_type_that_they_name() {
    let judged = judged(FORMS);
    for (text, declared, arguments) in [
        ("Cell { n: 1, b: Buffer[2], }", "Cell", 0),
        ("Pair[u8] { first: n, }", "Pair", 1),
        ("Option[u8].Some(n)", "Option", 1),
    ] {
        let NodeYield::Value(made) = judged.handed("made", text) else { panic!("{text}") };
        let named = made.type_name(crate::lexer::SourceSpan::new(0, 0)).name;
        assert_eq!(named, declared, "{text}");
        assert_eq!(made.ty.arguments().len(), arguments, "{text}");
        assert_eq!(made.holding, Holding::Owned, "{text}");
    }
}

/// A slot that observes hands over a view, and an operator makes a number of its own of it.
/// REQ-CG-0082, REQ-CG-0052, REQ-CG-0054
#[test]
fn a_slot_says_how_what_is_taken_out_of_it_is_held() {
    let judged = judged(
        "struct Page { n: Int, }
verb look(abs page: Page) -> Result[abs Page, Int] { return Result[abs Page, Int].Ok(page); }
verb act(abs page: Page, abs pages: Array[abs Page, 2]) -> Result[Int, Int] {
    erg n = look(page: abs page)?.n + pages[0].n;
    return Ok(-(ref n));
}
verb main() -> Int { return 0; }",
    );
    for text in ["look(page: abs page)?", "pages[0]"] {
        let NodeYield::Value(taken) = judged.handed("act", text) else { panic!("{text}") };
        assert_eq!(taken.holding, Holding::Observed, "{text}");
    }
    assert_eq!(judged.handed("act", "pages[0].n"), owned("Int"));
    assert_eq!(judged.handed("act", "ref n"), owned("Int"));
}

/// The type parameter `Page` of a verb is no `Page` that the program declares, also where an operator, a name
/// and an element have it.
/// REQ-CG-0082, REQ-TYPE-0081
#[test]
fn a_form_keeps_the_identity_of_its_part() {
    let judged = judged(
        "struct Page { n: Int, }
verb own[Page](dat x: Page, abs xs: Array[Page, 2]) -> Page { xs[0]; return x; }
verb main() -> Int { return 0; }",
    );
    for text in ["x", "xs[0]"] {
        let NodeYield::Value(handed) = judged.handed("own", text) else { panic!("{text}") };
        assert!(handed.ty.declaration().identity().is_type_parameter(), "{text}");
    }
}

/// REQ-CG-0082, REQ-CG-0051
#[test]
fn a_form_whose_part_leaves_names_the_type_of_its_table() {
    let judged = judged(
        "struct Cell { n: u16, }
verb act(erg c: Bool) -> Int {
    erg cell = Cell { n: (if c { return 1; } else { return 2; }), };
    return 3;
}
verb main() -> Int { return 0; }",
    );
    let leaves = judged.handed("act", "Cell { n: (if c { return 1; } else { return 2; }), }");
    let NodeYield::Leaves { named: Some(named) } = leaves else { panic!("{leaves:?}") };
    assert_eq!(named.ty.declaration().identity().declared_name(), Some("Cell"));
    assert_ne!(NodeYield::Value(named), held("Int", Holding::Owned));
}

/// A `String` is a value, so every role holds it as its own, like a scalar.
/// REQ-CG-0052, REQ-COPY-0034
#[test]
fn an_observed_string_is_recorded_as_a_value() {
    let judged = judged(
        "verb read(abs text: String) -> String { return text; }
verb main() {
    erg found: Option[String] = Option[String].Some(\"a\");
    case abs found { Option.Some(word) => { println(string: word); }, Option.None => { }, };
}",
    );
    assert_eq!(judged.handed("read", "text"), owned("String"));
    assert_eq!(judged.participant("main", "word"), owned("String"));
    assert_eq!(judged.handed("main", "word"), owned("String"));
}
