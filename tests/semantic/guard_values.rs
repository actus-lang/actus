//! What a call in a `case` guard may be given (ADR-0016): the call that is written as the guard
//! and the one inside a literal have one answer.

use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "enum K { V(Int), N, } struct Read { n: Int, } \
struct Own { erg s: Buffer, n: Int, } struct Flat { n: Int, } \
role Add { verb add(abs self: Self, erg n: Int) -> Int; verb bump(ins self: Self) -> Int; } \
perform Add for Flat { verb add(abs self: Flat, erg n: Int) -> Int { return self.n + n; } \
verb bump(ins self: Flat) -> Int { self.n += 1; return self.n; } } \
verb by_erg(erg n: Int) -> Int { return n; } verb by_dat(dat n: Int) -> Int { return n; } \
verb by_ins(ins n: Int) -> Int { n = 9; return n; } \
verb judged(erg yes: Bool) -> Int { return if yes { 1 } else { 0 }; } \
verb beside(erg n: Int, abs o: Own) -> Int { return n + o.n; } \
verb plain[T](erg v: T) -> Int { return 1; } verb number[T: Numeric](erg v: T) -> Int { return 1; } \
verb own_erg(erg o: Own) -> Int { return o.n; } verb own_dat(dat o: Own) -> Int { return o.n; } \
verb own_ins(ins o: Own) -> Int { o.n += 1; return o.n; } \
verb flat_erg(erg f: Flat) -> Int { return f.n; } \
verb made() -> Own { return Own { s: Buffer[2], n: 4, }; } ";

/// The program whose `case` has a guard that asks for the number `asked`.
fn guarded(asked: &str) -> String {
    format!(
        "{DECLARED} verb main() -> Int {{ erg z = 1; erg o = made(); erg f = Flat {{ n: 1, }}; \
         erg k = K.V(1); erg got = case k {{ K.V(x) if {asked} > 0 => 1, _ => 2, }}; \
         return got + z + o.n + f.n; }}"
    )
}

fn assert_both_places(asked: &str, expected: &str) {
    assert_outcome(asked, &guarded(asked), expected);
    let inside = format!("(Read {{ n: {asked}, }}).n");
    assert_outcome(&inside, &guarded(&inside), expected);
}

/// GitHub issue #360
/// REQ-OWN-0011, REQ-VIEW-0008
#[test]
fn a_guard_hands_over_a_number_or_a_bool_by_value() {
    for asked in [
        "by_erg(n: x)",
        "by_erg(n: erg x)",
        "by_erg(n: z + 3)",
        "by_erg(n: by_erg(n: o.n))",
        "by_dat(n: dat x)",
        "judged(yes: x > 0)",
        "beside(n: x, o: abs o)",
        "add(self: abs f, n: x)",
        "plain(v: x)",
        "plain[Int](v: x)",
        "number(v: x)",
    ] {
        assert_both_places(asked, "accepted");
    }
}

/// GitHub issue #360
/// REQ-OWN-0011
#[test]
fn a_guard_hands_over_and_lends_no_participant() {
    for asked in [
        "own_erg(o: erg o)",
        "own_dat(o: dat o)",
        "own_ins(o: ins o)",
        "flat_erg(f: f)",
        "plain(v: erg o)",
        "plain[Own](v: erg o)",
        "by_ins(n: ins z)",
        "bump(self: ins f)",
    ] {
        assert_both_places(asked, "E1062");
    }
}

/// GitHub issue #360: a call that writes its type arguments is judged as the one that leaves them
/// to its arguments.
/// REQ-OWN-0011
#[test]
fn a_guard_that_is_a_call_reads_the_roles_of_a_verb_with_written_type_arguments() {
    for asked in ["plain(v: made())", "plain[Own](v: made())", "own_erg(o: made())"] {
        assert_outcome(asked, &guarded(asked), "E1062");
    }
}
