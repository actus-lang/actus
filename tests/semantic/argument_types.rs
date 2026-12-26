//! An argument is compared with its parameter by its type and not by how the type is written
//! (ADR-0148).
use crate::explicit_receiver_parity::assert_outcome;

/// A capacity is the number that it counts, however a program writes it, for an argument and for
/// the receiver of a role method.
/// REQ-TYPE-0081
#[test]
fn a_capacity_is_its_number_for_an_argument_and_a_receiver() {
    for (written, expected) in [("16", "accepted"), ("016", "accepted"), ("17", "rejected")] {
        for (call, rejected) in [("total(b: abs b)", "E1025"), ("tell(self: abs b)", "E1069")] {
            let source = format!(
                "struct Box[N: Usize] {{ n: Int, }} role Tell {{ verb tell(abs self: Self) -> Int; }} \
                perform Tell for Box[16] {{ verb tell(abs self: Box[16]) -> Int {{ return self.n; }} }} \
                verb total(abs b: Box[16]) -> Int {{ return b.n; }} \
                verb main() -> Int {{ erg b = Box[{written}] {{ n: 3, }}; return {call}; }}"
            );
            let expected = if expected == "rejected" { rejected } else { expected };
            assert_outcome(&format!("Box[{written}] in {call}"), &source, expected);
        }
    }
}

/// A participant of a type parameter that has the name of a declared type is no participant of the
/// declared type, whichever role it is handed over with.
/// REQ-TYPE-0081
#[test]
fn a_type_parameter_with_the_name_of_a_type_is_no_argument_of_that_type() {
    for (parameters, expected) in [("", "accepted"), ("[Page]", "E1025"), ("[T]", "accepted")] {
        for call in ["eat(p: dat x)", "own(p: erg x)", "see(p: abs x)"] {
            let source = format!(
                "struct Page {{ n: Int, }} verb eat(dat p: Page) -> Int {{ return p.n; }} \
                verb own(erg p: Page) -> Int {{ return p.n; }} \
                verb see(abs p: Page) -> Int {{ return p.n; }} \
                verb ask{parameters}(dat x: Page) -> Int {{ return {call}; }} \
                verb main() -> Int {{ return 0; }}"
            );
            assert_outcome(&format!("ask{parameters}: {call}"), &source, expected);
        }
    }
}

/// A parameter `dynamic Count` asks what performs the role by the type of the argument, for the
/// number that an action of the language gives like for any other: an `Int` that performs the role
/// is still a scalar, for which no dynamic object stands.
/// REQ-TYPE-0049, REQ-TYPE-0085
#[test]
fn a_dynamic_parameter_is_given_what_performs_its_role() {
    for (argument, expected) in [
        ("abs page", "accepted"),
        ("abs plain", "E1116"),
        ("abs number", "E1147"),
        ("buffer_length(buffer: abs bytes)", "E1147"),
        ("true", "E1116"),
    ] {
        let source = format!(
            "struct Page {{ n: Int, }} struct Plain {{ n: Int, }} \
            role Count {{ verb count(abs self: Self) -> Int; }} \
            perform Count for Int {{ verb count(abs self: Int) -> Int {{ return self; }} }} \
            perform Count for Page {{ verb count(abs self: Page) -> Int {{ return self.n; }} }} \
            verb once(abs of: dynamic Count) -> Int {{ return count(self: abs of); }} \
            verb total(abs of: dynamic Count) -> Int {{ return once(of: abs of); }} \
            verb main() -> Int {{ erg page = Page {{ n: 1, }}; erg plain = Plain {{ n: 1, }}; \
                erg number = 3; erg bytes = Buffer[2]; \
                println(int: page.n + plain.n + number + buffer_length(buffer: abs bytes)); \
                return total(of: {argument}); }}"
        );
        assert_outcome(argument, &source, expected);
    }
}
