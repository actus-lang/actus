//! An assignment hands over an owner of every type of the language alike (REQ-OWN-0137): what a
//! verb may do with the two participants does not depend on which of these types they have.
use crate::explicit_receiver_parity::assert_outcome;

/// A type each of whose values has an owner that releases something, or that moves: the types of
/// the language, what is built of them, and the types that a program declares.
const OWNERS: [&str; 14] = [
    "Arena[64]",
    "Buffer",
    "Region[u8]",
    "Boxed[Page]",
    "Array[Buffer, 2]",
    "Array[Region[u8], 2]",
    "Option[Region[u8]]",
    "Result[Region[u8], Int]",
    "Cell[Region[u8]]",
    "Cell[Boxed[Page]]",
    "Page",
    "Shelf",
    "Sheet",
    "Ends",
];

const DECLARED: &str = "struct Page { n: Int, } struct Cell[T] { v: T, } \
struct Shelf { erg r: Region[u8], } enum Sheet { Full(Region[u8]), Empty, } \
struct Ends { n: Int, } perform Drop for Ends { verb drop(ins self: Ends) { } } \
verb look[T](abs x: T) { } verb eat[T](dat x: T) { drop(x); } \
verb put[T](ins a: T, dat b: T) { a = b; }";

fn assert_for(owners: &[&str], body: &str, expected: &str) {
    for owner in owners {
        let source = format!(
            "{DECLARED} verb run(dat a: {owner}, dat b: {owner}, ins c: {owner}, erg t: Bool) \
             {{ {} }} verb main() {{ }}",
            body.replace('#', owner)
        );
        assert_outcome(&format!("{owner}: {body}"), &source, expected);
    }
}

/// REQ-OWN-0137
/// GitHub issue #403
#[test]
fn an_assignment_hands_an_owner_of_every_type_over() {
    for (body, code) in [
        ("a = b; look[#](x: abs a);", "accepted"),
        ("drop(a); a = b; look[#](x: abs a);", "accepted"),
        ("a = b; look[#](x: abs b);", "E1005"),
        ("a = b; eat[#](x: dat b);", "E1005"),
        ("a = b; drop(b);", "E1005"),
        ("a = (b); drop(b);", "E1005"),
        ("a = if t { b } else { b }; drop(b);", "E1005"),
        ("if t { a = b; } look[#](x: abs b);", "E1173"),
        ("for erg i in 0..2 { a = b; }", "E1005"),
        ("a = a;", "E1096"),
    ] {
        assert_for(&OWNERS, body, code);
    }
}

/// REQ-OWN-0137
/// GitHub issue #403
#[test]
fn a_view_hands_no_owner_over_and_holds_the_one_it_observes() {
    for (body, code) in [
        ("abs v = ref b; a = v;", "E1010"),
        ("abs v = ref b; a = b; look[#](x: abs v);", "E1011"),
        ("abs v = ref a; a = b; look[#](x: abs v);", "E1011"),
        ("{ abs v = ref a; look[#](x: abs v); } a = b;", "accepted"),
    ] {
        assert_for(&OWNERS, body, code);
    }
}

/// The first owner, an arena, stays in the scope that holds it (E1077); every other one becomes
/// what the instrument holds.
/// REQ-OWN-0137
/// GitHub issue #403
#[test]
fn an_instrument_takes_the_owner_that_is_assigned_to_it() {
    for (body, code) in [
        ("c = b; look[#](x: abs c);", "accepted"),
        ("put[#](a: ins c, b: dat b); c = a;", "accepted"),
        ("c = b; drop(b);", "E1005"),
    ] {
        assert_for(&OWNERS[1..], body, code);
    }
}
