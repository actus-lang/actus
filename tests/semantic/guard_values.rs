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
verb made() -> Own { return Own { s: Buffer[2], n: 4, }; } \
enum Held { Full(Own), Empty, } struct Pair { erg o: Own, n: Int, } \
role Take { verb taken(dat self: Self) -> Int; } \
perform Take for Own { verb taken(dat self: Own) -> Int { return self.n; } } \
verb full(dat o: Own) -> Held { return Held.Full(o); } verb same[T](dat v: T) -> T { return v; } \
verb pair(erg o: Own) -> Pair { return Pair { o: o, n: 1, }; } \
verb held(dat h: Held) -> Int { return case h { Held.Full(y) => y.n, Held.Empty => 0, }; } \
verb mixed(dat o: Own, abs seen: Own) -> Int { return o.n + seen.n; } ";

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
    for (given, expected) in [("made()", "accepted"), ("dat o", "E1062")] {
        for asked in [
            format!("plain(v: {given})"),
            format!("plain[Own](v: {given})"),
            format!("own_dat(o: {given})"),
        ] {
            assert_outcome(&asked, &guarded(&asked), expected);
        }
    }
}

/// The same call is judged alike as the guard and inside a literal.
/// REQ-OWN-0011
#[test]
fn a_guard_hands_over_an_owner_that_it_makes() {
    for asked in [
        "own_erg(o: made())",
        "own_erg(o: erg made())",
        "own_dat(o: dat made())",
        "own_dat(o: Own { s: Buffer[2], n: x, })",
        "flat_erg(f: Flat { n: x, })",
        "plain(v: made())",
        "plain[Own](v: made())",
        "held(h: Held.Full(made()))",
        "held(h: full(o: made()))",
        "own_dat(o: pair(o: made()).o)",
        "own_dat(o: pair(o: pair(o: made()).o).o)",
        "mixed(o: made(), seen: abs o)",
        "taken(self: dat made())",
    ] {
        assert_both_places(asked, "accepted");
    }
}

/// An owner that the guard makes does not give away what is held outside it, at any depth.
/// REQ-OWN-0011
#[test]
fn a_guard_hands_over_no_owner_that_takes_one_held_outside() {
    for asked in [
        "held(h: Held.Full(o))",
        "held(h: full(o: dat o))",
        "own_dat(o: pair(o: dat o).o)",
        "own_dat(o: pair(o: pair(o: erg o).o).o)",
        "own_dat(o: same(v: dat o))",
        "mixed(o: dat o, seen: abs made())",
        "taken(self: dat o)",
        "own_dat(o: held_outside.o)",
    ] {
        let source =
            guarded(asked).replace("erg f =", "erg held_outside = pair(o: made()); erg f =");
        assert_outcome(asked, &source, "E1062");
    }
    let payload = format!(
        "{DECLARED} verb main() -> Int {{ erg k = Held.Full(made()); \
         return case dat k {{ Held.Full(y) if own_dat(o: dat y) > 0 => 1, Held.Full(y) => y.n, \
         Held.Empty => 2, }}; }}"
    );
    assert_outcome("payload of the subject", &payload, "E1062");
}

/// What a role method makes for the guard is the guard's own, like what a verb makes: it is handed
/// over and a field of it is read, also when only the visit finds the type of the receiver.
/// REQ-OWN-0011, REQ-OWN-0038
/// GitHub issue #370
#[test]
fn a_guard_reads_and_hands_over_what_a_role_method_makes() {
    let declared = "role Turn { verb turned(abs self: Self) -> Own; verb passed(dat self: Self) -> Own; } \
         perform Turn for Own { verb turned(abs self: Own) -> Own { return made(); } \
         verb passed(dat self: Own) -> Own { return self; } } verb main()";
    for (asked, expected) in [
        ("turned(self: abs o).n", "accepted"),
        ("turned(self: abs turned(self: abs o)).n", "accepted"),
        ("own_dat(o: dat turned(self: abs o))", "accepted"),
        ("own_erg(o: turned(self: abs turned(self: abs o)))", "accepted"),
        ("own_dat(o: pair(o: turned(self: abs o)).o)", "accepted"),
        ("own_dat(o: dat passed(self: dat turned(self: abs o)))", "accepted"),
        ("own_dat(o: dat passed(self: dat o))", "E1062"),
        ("passed(self: dat o).n", "E1062"),
        ("turned(self: abs o).none", "E1031"),
    ] {
        let source = guarded(asked).replace("verb main()", declared);
        assert_outcome(asked, &source, expected);
    }
}
