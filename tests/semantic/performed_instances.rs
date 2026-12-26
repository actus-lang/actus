//! A role is performed for a type with what its type arguments hold (ADR-0014, GitHub issue
//! #383): `Hold[Page]` owns its page and `Hold[abs Page]` observes the page of another owner, so
//! each has a performance of its own.
use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "struct Page { b: Buffer, n: Int, } struct Hold[T] { v: T, } \
role See { verb see(abs self: Self) -> Int; } \
role Take { verb take(dat self: Self) -> Int; } \
verb mk() -> Page { return Page { b: Buffer[4], n: 1, }; } \
verb look[T: See](abs t: T) -> Int { return see(self: abs t); } \
verb show(abs t: dynamic See) -> Int { return see(self: abs t); } ";

/// `perform See for TARGET`, its receiver written with the type `receiver`.
fn see(target: &str, receiver: &str) -> String {
    format!("perform See for {target} {{ verb see(abs self: {receiver}) -> Int {{ return 1; }} }} ")
}

/// Checks `statement` in `main`, where `owns` is a `Hold[Page]` and `seen` is a `Hold[abs Page]`,
/// after the declarations `performed`.
fn assert_statement(performed: &str, statement: &str, expected: &str) {
    let source = format!(
        "{DECLARED}{performed}verb main() -> Int {{ erg p = mk(); \
         erg owns = Hold[Page] {{ v: mk(), }}; erg seen = Hold[abs Page] {{ v: p, }}; \
         {statement} return 0; }}"
    );
    assert_outcome(&format!("{performed}: {statement}"), &source, expected);
}

/// REQ-TYPE-0089, REQ-TYPE-0028
/// GitHub issue #383
#[test]
fn a_type_that_owns_and_one_that_observes_have_performances_of_their_own() {
    let (owning, observing) =
        (see("Hold[Page]", "Hold[Page]"), see("Hold[abs Page]", "Hold[abs Page]"));
    let both = format!("{owning}{observing}");
    let calls = ["see(self: abs #)", "look(t: abs #)", "show(t: abs #)"];
    for (performed, holder, answers) in [
        (&both, "owns", ["accepted"; 3]),
        (&both, "seen", ["accepted"; 3]),
        (&owning, "owns", ["accepted"; 3]),
        (&observing, "seen", ["accepted"; 3]),
        (&owning, "seen", ["E1069", "E1054", "E1116"]),
        (&observing, "owns", ["E1069", "E1054", "E1116"]),
    ] {
        for (call, expected) in calls.iter().zip(answers) {
            let statement = format!("println(int: {});", call.replace('#', holder));
            assert_statement(performed, &statement, expected);
        }
    }
    for again in [&owning, &observing] {
        assert_statement(&format!("{again}{again}"), "", "E1156");
    }
}

/// The receiver of a performed method holds what the type holds that the role is performed for: a
/// page that is only observed is not handed over as an owned one.
/// REQ-TYPE-0089, REQ-TYPE-0032
/// GitHub issue #383
#[test]
fn a_performed_receiver_holds_what_its_type_holds() {
    for (target, receiver, expected) in [
        ("Hold[abs Page]", "Hold[abs Page]", "accepted"),
        ("Hold[abs Page]", "Hold[Page]", "E1059"),
        ("Hold[Page]", "Hold[abs Page]", "E1059"),
        ("Hold[Option[abs Page]]", "Hold[Option[Page]]", "E1059"),
    ] {
        assert_statement(&see(target, receiver), "", expected);
        let taken = format!(
            "perform Take for {target} {{ verb take(dat self: {receiver}) -> Int {{ return 1; }} }} "
        );
        assert_statement(&taken, "", expected);
        let contract =
            format!("perform Drop for {target} {{ verb drop(ins self: {receiver}) {{ }} }} ");
        assert_statement(&contract, "", expected);
    }
}
