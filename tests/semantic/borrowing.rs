use actus::ast::Role;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{AccessState, OwnershipState, SemanticErrorKind, analyze};

use crate::explicit_receiver_parity::assert_outcome;

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program)
}

/// REQ-VIEW-0001, REQ-VIEW-0004
#[test]
fn dat_owner_can_create_a_temporary_abs_view() {
    let model = analyze_source(
        "verb inspect_view(abs view: Buffer) { } verb inspect(dat buffer: Buffer) { { abs view = ref buffer; inspect_view(abs view); } drop(buffer); }",
    )
    .expect("a dat owner should support temporary abs access");

    let buffer = model.bindings.iter().find(|binding| binding.name == "buffer").unwrap();
    assert_eq!(buffer.role, Role::Dat);
    assert_eq!(buffer.ownership, OwnershipState::Dropped);
    assert_eq!(buffer.access, AccessState::Mutable);
}

/// REQ-VIEW-0002
#[test]
fn dat_owner_cannot_move_while_temporarily_frozen() {
    let error = analyze_source(
        "verb consume(dat packet: Buffer) { drop(packet); } verb caller(dat buffer: Buffer) { { abs view = ref buffer; consume(packet: buffer); } }",
    )
    .expect_err("a frozen dat owner must not be moved");

    assert!(matches!(error.kind, SemanticErrorKind::MoveFrozen { name, .. } if name == "buffer"));
}

const PLACES: &str = "struct Page { n: Int, erg b: Buffer, } struct Seen { abs page: Page, } \
struct Book { pages: Array[Page, 2], rows: Array[Array[Page, 2], 2], notes: Array[abs Page, 2], \
page: Page, } verb page() -> Page { return Page { n: 1, b: Buffer[1], }; } \
verb pages() -> Array[Page, 2] { erg made = Array[Page, 2](); made[0] = page(); made[1] = page(); \
return made; } verb look(abs p: Page) -> Int { return p.n; } verb eat(dat p: Array[Page, 2]) { } ";

/// The type of what an `abs` parameter `k` observes, and a part of it that is a page.
const PAGES: [(&str, &str); 10] = [
    ("Array[Page, 2]", "k[0]"),
    ("Array[Page, 2]", "k[i]"),
    ("Array[Page, 2]", "k[i - 1]"),
    ("Array[abs Page, 2]", "k[i]"),
    ("Array[Array[Page, 2], 2]", "k[1][i]"),
    ("Book", "k.pages[1]"),
    ("Book", "k.rows[i][1]"),
    ("Book", "k.notes[0]"),
    ("Array[Book, 2]", "k[i].rows[0][1]"),
    ("Book", "k.page"),
];

/// Every place where a view is written, for a verb that observes `k` and gives a view of `PART`.
const VIEWS: [&str; 7] = [
    "abs v = ref PART; return v;",
    "abs v: Page = ref PART; abs w = ref PART; erg n = v.n + w.n; return ref PART;",
    "erg s = Seen { page: ref PART, }; erg n = s.page.n; return PART;",
    "erg n = look(p: ref PART) + look(p: abs PART); return PART;",
    "abs v = ref if i > 0 { PART } else { PART }; return v;",
    "abs v = ref case i { 0 => PART, _ => PART, }; return v;",
    "abs j = ref PART; erg n = look(p: abs j); return j;",
];

/// A part of what a binding observes is a place of its own, so a view of it is accepted wherever a
/// view is written, an element as well as a field. A view of the whole is what the binding is.
/// REQ-VIEW-0126
/// GitHub issue #410
#[test]
fn a_view_of_a_part_is_judged_alike_wherever_it_is_written() {
    for (held, part) in PAGES {
        for view in VIEWS {
            let body = view.replace("PART", part);
            let verb = format!("verb go(abs k: {held}, erg i: Int) -> abs Page {{ {body} }}");
            assert_outcome(&verb, &format!("{PLACES}{verb} verb main() {{ }}"), "accepted");
        }
    }
    for (held, body, expected) in [
        ("Array[Page, 2]", "abs v = ref k; return v[0].n;", "E1004"),
        ("Page", "abs v = ref k; return v.n;", "E1004"),
        ("Page", "erg s = Seen { page: ref k, }; return s.page.n;", "E1004"),
        ("Array[Page, 2]", "abs v = ref k[2]; return v.n;", "E1085"),
        ("Array[Page, 2]", "abs v = ref k[0]; v.n = 2; return v.n;", "E1034"),
        ("Array[Int, 2]", "abs v = ref k[1]; return v;", "accepted"),
        ("Array[Buffer, 2]", "abs v = ref k[1]; return buffer_length(buffer: abs v);", "accepted"),
    ] {
        let verb = format!("verb go(abs k: {held}) -> Int {{ {body} }}");
        assert_outcome(&verb, &format!("{PLACES}{verb} verb main() {{ }}"), expected);
    }
}

/// A view of an element observes for as long as the array may be observed, so the owner behind the
/// binding neither leaves nor changes while the view lives.
/// REQ-VIEW-0126, REQ-VIEW-0002
/// GitHub issue #410
#[test]
fn a_view_of_an_observed_element_freezes_the_owner() {
    for (body, expected) in [
        ("{ abs k = ref own; abs v = ref k[0]; n = v.n; } eat(p: dat own);", "accepted"),
        ("abs k = ref own; abs v = ref k[0]; eat(p: dat own); n = v.n;", "E1011"),
        ("abs k = ref own; abs v = ref k[0]; own[0] = page(); n = v.n;", "E1011"),
        ("abs k = ref own; abs v = ref k[0]; drop(own); n = v.n;", "E1009"),
        ("abs v = ref other[0]; { erg near = pages(); abs k = ref near; v = ref k[0]; }", "E1051"),
    ] {
        let source = format!(
            "{PLACES}verb main() {{ erg n = 0; erg own = pages(); erg other = pages(); {body} }}"
        );
        assert_outcome(body, &source, expected);
    }
    let source = format!(
        "{PLACES}verb go(abs k: Array[Page, 2]) -> abs Page {{ erg own = pages(); \
         abs j = ref own; abs v = ref j[0]; return v; }} verb main() {{ }}"
    );
    assert_outcome("a local array", &source, "E1066");
}
