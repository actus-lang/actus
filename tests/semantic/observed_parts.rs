//! An element or a field whose slot is written with `abs` observes a participant that another
//! owner keeps (ADR-0046). It observes what is stored in it, and what is read of it makes no owner.
use crate::explicit_receiver_parity::{assert_outcome, outcome};

const PRELUDE: &str = "struct Page { b: Buffer, n: Int, } struct Hold[T] { erg v: T, } \
     enum Fault { Bad, } verb mk() -> Page { return Page { b: Buffer[4], n: 1, }; } \
     verb see(abs p: Page) -> Int { return p.n; } ";

/// The places that hold a view, as a parameter and as the expression that reads one.
const PARTS: [(&str, &str); 5] = [
    ("abs xs: Array[abs Page, 2]", "xs[0]"),
    ("abs xs: Array[Array[abs Page, 2], 2]", "xs[0][1]"),
    ("abs h: Hold[abs Page]", "h.v"),
    ("abs h: Hold[Array[abs Page, 2]]", "h.v[1]"),
    ("abs xs: Array[Hold[abs Page], 2]", "xs[1].v"),
];

/// How a part is written: alone, and as an arm of a conditional.
const FORMS: [&str; 3] =
    ["PART", "if c == 1 { PART } else { PART }", "case c { 1 => PART, _ => PART, }"];

/// What makes an owner of `VALUE`: the result of the verb, its body, and the code.
const OWNERS: [(&str, &str, &str); 5] = [
    ("Int", "erg z: Page = VALUE; return z.n;", "E1027"),
    ("Int", "erg z = VALUE; return z.n;", "E1027"),
    ("Int", "erg z = mk(); z = VALUE; return z.n;", "E1027"),
    ("Int", "erg own = Array[Page, 1](); own[0] = VALUE; return own[0].n;", "E1087"),
    ("Page", "return VALUE;", "E1026"),
];

fn program(parameters: &str, result: &str, body: &str) -> String {
    format!(
        "{PRELUDE} verb act({parameters}, erg c: Int) -> {result} {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    )
}

/// REQ-OWN-0127
#[test]
fn no_owner_is_made_of_a_part_that_only_observes() {
    for (parameters, part) in PARTS {
        for form in FORMS {
            for (result, body, code) in OWNERS {
                let body = body.replace("VALUE", &form.replace("PART", part));
                let source = program(parameters, result, &body);
                assert_outcome(&source, &source, code);
            }
        }
    }
}

/// The payload of a declared `Result` is a part like every other.
/// REQ-OWN-0127
#[test]
fn a_verb_returns_no_result_that_it_only_observes() {
    let body = "return h.v;";
    let source = program("abs h: Hold[abs Result[Int, Fault]]", "Result[Int, Fault]", body);
    assert_outcome(&source, &source, "E1026");
}

/// REQ-OWN-0127
#[test]
fn a_part_that_only_observes_is_read_and_observed_where_it_is() {
    for (parameters, part) in PARTS {
        for (result, body) in [
            ("Int", "return PART.n;"),
            ("Int", "return buffer_length(buffer: abs PART.b);"),
            ("Int", "return see(p: abs PART);"),
        ] {
            let source = program(parameters, result, &body.replace("PART", part));
            assert_outcome(&source, &source, "accepted");
        }
    }
}

/// A `Hold[abs Page]` that a caller can make: a second owner of its page was released twice.
/// REQ-OWN-0127
#[test]
fn the_holder_of_a_view_gives_its_page_to_no_owner() {
    let program = |body: &str| {
        format!(
            "{PRELUDE} verb hold[T](dat v: T) -> Hold[T] {{ return Hold[T] {{ v: v, }}; }} \
             verb main() -> Int {{ erg p = mk(); erg h = hold[abs Page](v: dat p); {body} }}"
        )
    };
    assert_eq!(outcome(&program("return h.v.n;")), "accepted");
    assert_eq!(outcome(&program("erg z: Page = h.v; return z.n;")), "E1027");
    assert_eq!(outcome(&program("erg z = mk(); z = h.v; return z.n;")), "E1027");
}

/// The statement that stores in an element of `xs`, which was lent.
const STORED: [&str; 6] = [
    "erg n = mk(); xs[1] = n;",
    "erg n = mk(); xs[1] = ref n;",
    "erg n = mk(); erg m = mk(); xs[1] = if c == 1 { n } else { m };",
    "xs[1] = mk();",
    "xs[1] = given;",
    "xs[1] = seen;",
];

/// GitHub issue #357: an element of the type `abs Page` observes what is stored in it, as an
/// element of the type `Option[abs Page]` does.
/// REQ-VIEW-0121, REQ-VIEW-0104
#[test]
fn a_lent_array_of_views_keeps_no_view_of_a_participant_of_the_verb() {
    for (array, element) in [
        ("Array[abs Page, 2]", "xs[1]"),
        ("Array[Array[abs Page, 2], 2]", "xs[0][1]"),
        ("Hold[Array[abs Page, 2]]", "xs.v[1]"),
    ] {
        for body in STORED {
            let body = format!("{} return 0;", body.replace("xs[1]", element));
            let parameters = format!("ins xs: {array}, dat given: Page, abs seen: Page");
            let source = program(&parameters, "Int", &body);
            assert_outcome(&source, &source, "E1018");
        }
    }
    let twin = "erg n = mk(); xs[1] = Option[abs Page].Some(n); return 0;";
    let source = program("ins xs: Array[Option[abs Page], 2]", "Int", twin);
    assert_outcome(&source, &source, "E1018");
}

/// What a participant that was lent holds may be stored in another element of it.
/// REQ-VIEW-0121, REQ-VIEW-0104
#[test]
fn a_lent_array_of_views_keeps_what_its_own_views_observe() {
    let source = program("ins xs: Array[abs Page, 2]", "Int", "xs[1] = xs[0]; return 0;");
    assert_outcome(&source, &source, "accepted");
    let parameters = "ins xs: Array[abs Page, 2], abs ys: Array[abs Page, 2]";
    let source = program(parameters, "Int", "xs[1] = ys[0]; return 0;");
    assert_outcome(&source, &source, "E1018");
}

/// The element observes its value, so the value stays with its owner, is frozen, and outlives the
/// array.
/// REQ-VIEW-0121, REQ-VIEW-0023, REQ-VIEW-0024
#[test]
fn the_value_of_an_element_that_is_a_view_stays_with_its_owner() {
    for (result, body, code) in [
        ("Int", "erg n = mk(); erg xs = given; xs[1] = n; return n.n;", "accepted"),
        ("Int", "erg n = mk(); erg xs = given; xs[1] = n; drop(n); return 0;", "E1009"),
        ("Int", "erg xs = given; { erg n = mk(); xs[1] = n; } return 0;", "E1018"),
        ("Array[abs Page, 2]", "erg n = mk(); erg xs = given; xs[1] = n; return xs;", "E1018"),
    ] {
        let source = program("dat given: Array[abs Page, 2]", result, body);
        assert_outcome(&source, &source, code);
    }
}
