//! A read of a conditional value belongs to its arms (ADR-0133): what the read
//! does to an owner that an arm names is checked in that arm.

use crate::explicit_receiver_parity::assert_outcome;

/// `body` in a verb that owns `p` and `q` and only observes `a` and `b`.
fn in_verb(body: &str) -> String {
    format!(
        "struct Row {{ count: Int, erg t: Buffer, }} \
         role Weigh {{ verb weigh(abs self: Self) -> Int; verb wrap(dat self: Self) -> Int; }} \
         perform Weigh for Row {{ verb weigh(abs self: Row) -> Int {{ return self.count; }} \
         verb wrap(dat self: Row) -> Int {{ return self.count; }} }} \
         verb row(erg n: Int) -> Row {{ return Row {{ count: n, t: Buffer[n], }}; }} \
         verb run(abs a: Row, abs b: Row, erg k: Int) -> Int {{ \
         erg p = row(n: 1); erg q = row(n: 2); {body} return p.count + q.count; }}"
    )
}

/// REQ-CG-0036
#[test]
fn a_read_of_a_conditional_is_checked_in_the_arm_that_it_belongs_to() {
    for (body, expected) in [
        ("erg n = (case k { 1 => p, _ => q, }).count;", "accepted"),
        ("erg n = (case k { 1 => a, _ => b, }).count;", "accepted"),
        ("erg n = 1 + (if k == 1 { p } else { row(n: 3) }).count;", "accepted"),
        ("erg t = (if k == 1 { row(n: 3) } else { row(n: 4) }).t;", "accepted"),
        // A field that is taken leaves the owner that only one arm names.
        ("erg t = (case k { 1 => p, _ => q, }).t;", "E1061"),
        ("erg t = (if k == 1 { p } else { row(n: 3) }).t;", "E1061"),
        // A participant of an action is chosen before the action.
        ("erg n = weigh(self: abs (if k == 1 { p } else { q }));", "E1061"),
        ("erg n = wrap(self: dat (if k == 1 { p } else { q }));", "E1061"),
        // What the verb only observes holds its field.
        ("erg t = (case k { 1 => a, _ => b, }).t;", "E1010"),
        ("erg t = (if k == 1 { a } else { row(n: 3) }).t;", "E1010"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}
