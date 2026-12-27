//! A `perform` block may hold a verb that its role does not declare. The types that such a verb
//! writes are judged as those of a free verb (REQ-TYPE-0098 in ADR-0014, GitHub issue #401).
use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "struct Page { n: Int, } struct Row[T] { n: T, } const COUNT: Usize = 2; \
role See { verb see(abs self: Self); } verb main() { } ";

/// The verb `further` as a free verb, beside the verb of a role and beside a drop contract.
fn places(further: &str) -> [String; 3] {
    [
        format!("{DECLARED}{further}"),
        format!("{DECLARED}perform See for Page {{ verb see(abs self: Page) {{ }} {further} }}"),
        format!("{DECLARED}perform Drop for Page {{ {further} verb drop(ins self: Page) {{ }} }}"),
    ]
}

/// REQ-TYPE-0098
/// GitHub issue #401
#[test]
fn a_further_verb_of_a_performance_names_types_like_a_free_verb() {
    for (ty, code) in [
        ("Nowhere", "E1023"),
        ("Option[Nowhere]", "E1023"),
        ("Self", "E1023"),
        ("See", "E1023"),
        ("COUNT", "E1023"),
        ("Option", "E1053"),
        ("Row", "E1053"),
        ("Page[Int]", "E1053"),
        ("Result[Int]", "E1053"),
        ("Array[Int, 0]", "E1083"),
        ("Region[Map]", "E1088"),
        ("Void", "E1141"),
        ("Arena", "E1076"),
        ("Int", "accepted"),
        ("Page", "accepted"),
        ("Row[Page]", "accepted"),
        ("Option[Buffer]", "accepted"),
        ("Array[Row[Int], COUNT]", "accepted"),
    ] {
        for role in ["erg", "dat", "abs", "ins"] {
            for further in [
                format!("verb more({role} k: {ty}) {{ }}"),
                format!("verb more(abs self: Page, erg n: Int, {role} k: {ty}) {{ }}"),
            ] {
                for source in places(&further) {
                    assert_outcome(&source, &source, code);
                }
            }
        }
    }
}

/// REQ-TYPE-0098
/// GitHub issue #401
#[test]
fn the_result_and_the_type_parameters_of_a_further_verb_are_judged_too() {
    for (further, code) in [
        ("verb more(dat k: Nowhere) -> Nowhere { return k; }", "E1023"),
        ("verb more(dat k: Row) -> Row { return k; }", "E1053"),
        ("verb more[T](erg k: T, erg n: U) { }", "E1052"),
        ("verb more[T](erg k: T, erg n: Row[T]) { }", "accepted"),
        ("verb more(dat k: Page) -> Page { return k; }", "accepted"),
    ] {
        for source in places(further) {
            assert_outcome(&source, &source, code);
        }
    }
}

/// The verb that the role declares takes the performer, also `Void`, which then stands for a type
/// parameter with the bound; a further verb of the same block names no parameter of that type.
///
/// REQ-TYPE-0098
/// GitHub issue #401
#[test]
fn a_verb_that_the_role_declares_takes_the_performer_void() {
    let block = |further: &str| {
        format!(
            "{DECLARED}verb count[T: See](erg n: Int) -> Int {{ return n; }} \
             verb use_it() -> Int {{ return count[Void](n: 3); }} \
             perform See for Void {{ verb see(abs self: Void) {{ }} {further} }}"
        )
    };
    assert_outcome("alone", &block(""), "accepted");
    assert_outcome("further", &block("verb more(erg k: Int) { }"), "accepted");
    assert_outcome("Void", &block("verb more(abs self: Void) { }"), "E1141");
}

/// `self` is the performer in every verb of a `perform` block, also in one that the role does not
/// declare, whatever its role is and wherever it stands.
/// REQ-TYPE-0101, REQ-TYPE-0032, REQ-TYPE-0089
/// GitHub issue #409
#[test]
fn a_further_verb_has_the_performer_as_its_receiver() {
    let performers = ["Page", "Row[Page]", "Row[abs Page]", "Row[Int]", "Cover"];
    for performer in performers {
        let blocks = |further: &str| {
            let types = format!("{DECLARED}struct Cover {{ n: Int, }} ");
            [
                format!(
                    "{types}perform See for {performer} {{ \
                     verb see(abs self: {performer}) {{ }} {further} }}"
                ),
                format!(
                    "{types}perform Drop for {performer} {{ {further} \
                     verb drop(ins self: {performer}) {{ }} }}"
                ),
            ]
        };
        for written in performers.iter().chain(&["Int", "Option[Page]", "Array[Page, 2]"]) {
            let code = if *written == performer { "accepted" } else { "E1059" };
            for role in ["abs", "ins", "erg", "dat"] {
                for further in [
                    format!("verb more({role} self: {written}) {{ }}"),
                    format!("verb more(erg n: Int, {role} self: {written}) {{ }}"),
                ] {
                    for source in blocks(&further) {
                        assert_outcome(&source, &source, code);
                    }
                }
            }
            for source in blocks(&format!("verb more(abs page: {written}) {{ }}")) {
                assert_outcome(&source, &source, "accepted");
            }
        }
    }
}
