//! A node is finished before the action after it asks what the node hands over: a read out of a
//! value that nothing holds, a call that takes views, a negated number and the place of an
//! assignment. The verdict of each action is the one that the type of the node gives.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Page { n: Int, erg b: Buffer, } \
     struct Pair { l: Page, w: Array[u8, 2], } struct Look { abs p: Page, } \
     verb page(erg n: Int) -> Page { return Page { n: n, b: Buffer[4], }; } \
     verb pair() -> Pair { erg w = Array[u8, 2](); w[1] = 2u8; return Pair { l: page(n: 1), w: w, }; } \
     verb look(abs p: Page) -> Look { return Look { p: p, }; } \
     verb seen(dat l: Look) -> Int { return l.p.n; } verb kept(dat l: Look) -> Look { return l; } ";

/// REQ-CG-0079
#[test]
fn an_action_judges_the_node_before_it_by_its_record() {
    for (body, expected) in [
        // A part that is read out of a value that nothing holds.
        ("erg x: Int = pair().l.n; return x;", "accepted"),
        ("erg x: String = pair().l.n; return 0;", "E1027"),
        ("erg x: Page = pair().l; return x.n;", "E1010"),
        ("erg x = pair().w[0]; return x as Int;", "accepted"),
        ("erg x: String = pair().w[0]; return 0;", "E1027"),
        // A call that takes a view, whose result holds it or not.
        ("erg p = page(n: 1); erg k = seen(l: dat look(p: abs p)); p.n = 2; return k;", "accepted"),
        (
            "erg p = page(n: 1); erg k = kept(l: dat look(p: abs p)); p.n = 2; return k.p.n;",
            "E1035",
        ),
        // A negated number.
        ("erg k: i8 = -5; erg m: i8 = -k; return m as Int;", "accepted"),
        ("erg k: i8 = -5; erg m: i8 = -(-128i8); return m as Int;", "E1138"),
        // The place of an assignment.
        ("erg p = page(n: 1); p.n = if p.n > 0 { 4 } else { 5 }; return p.n;", "accepted"),
        ("erg p = page(n: 1); p.n = \"a\"; return p.n;", "E1033"),
        ("erg k: u8 = 1; k += if k > 0 { 4 } else { 5 }; return k as Int;", "accepted"),
        ("erg k: u8 = 1; k += 4i8; return 0;", "E1140"),
        ("erg w = pair(); w.w[1] += 4; w.l.n += 2; return w.l.n;", "accepted"),
        ("erg w = pair(); w.w[1] += w.l.n; return 0;", "E1140"),
    ] {
        let source = format!("{PRELUDE} verb main() -> Int {{ {body} }}");
        assert_outcome(&source, &source, expected);
    }
}
