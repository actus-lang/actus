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

/// A second contract would define the end of an owner twice. What makes two types here is what
/// makes them for a performance of any role.
/// REQ-CLEAN-0104
/// GitHub issue #391
#[test]
fn a_type_has_one_drop_contract() {
    let contract = |target: &str| {
        format!("perform Drop for {target} {{ verb drop(ins self: {target}) {{ }} }} ")
    };
    for (first, second, expected) in [
        ("Page", "Page", "E1156"),
        ("Side", "Side", "E1156"),
        ("Hold[Int]", "Hold[Int]", "E1156"),
        ("Hold[abs Page]", "Hold[abs Page]", "E1156"),
        ("Hold[Array[Int, TWO]]", "Hold[Array[Int, 2]]", "E1156"),
        ("Page", "Side", "accepted"),
        ("Hold[Int]", "Hold[Bool]", "accepted"),
        ("Hold[Page]", "Hold[abs Page]", "accepted"),
        ("Hold[Array[Int, 3]]", "Hold[Array[Int, 2]]", "accepted"),
    ] {
        let declared = "enum Side { Left, Right, } const TWO: Int = 2; ";
        let contracts = format!("{}{}", contract(first), contract(second));
        assert_statement(&format!("{declared}{contracts}"), "", expected);
    }
}

/// The one type that a contract is for, and the methods of its block, are asked what those of any
/// other role are asked: the two columns are one.
/// REQ-CLEAN-0105
/// GitHub issue #395
#[test]
fn a_drop_contract_is_judged_as_any_performance() {
    let declared = "struct Two[A, B] { n: Int, } enum Side { Left, Right, } \
                    role Look { verb gaze(ins self: Self); } ";
    for (target, expected) in [
        ("Page", "accepted"),
        ("Hold[Int]", "accepted"),
        ("Hold[Hold[Int]]", "accepted"),
        ("Hold[T]", "E1023"),
        ("Hold[Hold[T]]", "E1023"),
        ("Hold[Nowhere]", "E1023"),
        ("Nowhere", "E1023"),
        ("T", "E1023"),
        ("Self", "E1023"),
        ("Look", "E1023"),
        ("Hold", "E1053"),
        ("Hold[Hold]", "E1053"),
        ("Hold[Int, Int]", "E1053"),
        ("Two[Int]", "E1053"),
        ("Page[Int]", "E1053"),
        ("Side[Int]", "E1053"),
    ] {
        for (role, method) in [("Look", "gaze"), ("Drop", "drop")] {
            let performed = format!(
                "{declared}perform {role} for {target} {{ verb {method}(ins self: {target}) {{ }} }} "
            );
            assert_statement(&performed, "", expected);
        }
    }
}

/// A block gives each method one body, so an owner never has two ends to choose from. Another verb
/// of the block is no second end.
/// REQ-CLEAN-0105
/// GitHub issue #395
#[test]
fn a_drop_contract_has_one_method_of_each_name() {
    let drop = "verb drop(ins self: Page) { }";
    let more = "verb more(abs self: Page) -> Int { return 5; }";
    for (methods, expected) in [
        (format!("{drop} {drop}"), "E1057"),
        (format!("{more} {drop} {more}"), "E1057"),
        (format!("verb drop(abs self: Page) {{ }} {drop}"), "E1057"),
        (format!("{drop} {more}"), "accepted"),
        (format!("{more} {drop}"), "accepted"),
        (drop.to_owned(), "accepted"),
        (more.to_owned(), "E1058"),
    ] {
        assert_statement(&format!("perform Drop for Page {{ {methods} }} "), "", expected);
    }
}

/// The language declares `Drop`: a second role of the name is one too many, whatever it asks for and
/// whether or not something performs it. The name of a type is no name of a role.
/// REQ-CLEAN-0106
/// GitHub issue #396
#[test]
fn no_unit_declares_the_role_that_ends_an_owner() {
    let contract = "perform Drop for Page { verb drop(ins self: Page) { } } ";
    for (declared, expected) in [
        ("role Drop { verb drop(ins self: Self); } ", "E1055"),
        ("role Drop { verb go(abs self: Self) -> Int; } ", "E1055"),
        ("role Drop { } ", "E1055"),
        ("role Dropped { verb drop(ins self: Self); } ", "accepted"),
        ("struct Drop { n: Int, } ", "accepted"),
        ("enum Drop { Now, Later, } ", "accepted"),
        ("", "accepted"),
    ] {
        assert_statement(declared, "", expected);
        assert_statement(&format!("{declared}{contract}"), "", expected);
    }
    let bound = "role Drop { verb drop(ins self: Self); } verb f[T: Drop](abs t: T) { } ";
    assert_statement(bound, "", "E1055");
}

/// What two slots of one shape hold, once as an owner and once as an observer.
const HOLDINGS: [(&str, &str); 7] = [
    ("Option[Page]", "Option[abs Page]"),
    ("Hold[Page]", "Hold[abs Page]"),
    ("Result[Page, Int]", "Result[abs Page, Int]"),
    ("Result[Int, Page]", "Result[Int, abs Page]"),
    ("Array[Page, 2]", "Array[abs Page, 2]"),
    ("Hold[Option[Page]]", "Hold[Option[abs Page]]"),
    ("Option[Hold[Page]]", "Option[Hold[abs Page]]"),
];

/// Performs a role that declares `declared` with a method that has `performed` in its place, once
/// as a parameter and once as the result.
fn assert_performed_slot(declared: &str, performed: &str, expected: &str) {
    let parameter = format!(
        "{DECLARED}role Meet {{ verb meet(abs self: Self, abs o: {declared}) -> Int; }} \
         perform Meet for Page {{ verb meet(abs self: Page, abs o: {performed}) -> Int \
         {{ return 1; }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(&format!("{declared} met by {performed}"), &parameter, expected);
    let result = format!(
        "{DECLARED}role Give {{ verb give(abs self: Self) -> {declared}; }} \
         verb never(abs p: Page) -> {performed} {{ return never(p: abs p); }} \
         perform Give for Page {{ verb give(abs self: Page) -> {performed} \
         {{ return never(p: abs self); }} }} verb main() -> Int {{ return 0; }}"
    );
    assert_outcome(&format!("{declared} given as {performed}"), &result, expected);
}

/// A caller of the role knows what the role declares and nothing else, so a performed method holds
/// the same in every slot of its parameters and of its result.
/// REQ-TYPE-0090
/// GitHub issue #388
#[test]
fn a_performed_method_holds_what_the_role_declares() {
    for (owns, observes) in HOLDINGS {
        assert_performed_slot(owns, observes, "E1059");
        assert_performed_slot(observes, owns, "E1059");
        assert_performed_slot(owns, owns, "accepted");
        assert_performed_slot(observes, observes, "accepted");
    }
}
