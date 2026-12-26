//! What a payload slot, a field and an element take (ADR-0148).
use crate::explicit_receiver_parity::assert_outcome;

const DECLARED: &str = "struct Page { b: Buffer, n: Int, } struct Eye { abs p: Page, } \
    struct Own { p: Page, } enum Bad { Bad, } enum Seen { A(abs Page), Z, } enum Kept { A(Page), Z, } \
    enum SeenOk { A(Result[abs Page, Bad]), Z, } enum KeptOk { A(Result[Page, Bad]), Z, } \
    enum SeenSome { A(Option[abs Page]), Z, } \
    verb see(abs p: Page) -> abs Page { return p; }";

/// The code of a participant that a contextual `Ok` does not take: it is judged as the argument of a
/// call.
fn contextual(code: &'static str) -> &'static str {
    if code == "E1043" { "E1025" } else { code }
}

/// A payload that observes takes every participant of its type, and one that owns takes an owner,
/// for the enum of a program, for `Option` and for a `Result` in a payload alike.
/// REQ-TYPE-0087
#[test]
fn a_payload_slot_takes_a_participant_as_it_is_declared() {
    let observing = [
        "Seen.A({})",
        "SeenSome.A(Option[abs Page].Some({}))",
        "Option[abs Page].Some({})",
        "Result[abs Page, Bad].Ok({})",
    ];
    let owning = ["Kept.A({})", "Result[Page, Bad].Ok({})", "Option[Page].Some({})"];
    for (participant, observed, owned) in [
        ("page", "accepted", "accepted"),
        ("bound", "accepted", "E1019"),
        ("eye.p", "accepted", "E1010"),
        ("own.p", "accepted", "E1010"),
        ("payload", "accepted", "E1019"),
        ("views[0]", "accepted", "E1043"),
        ("see(p: abs other)", "accepted", "E1019"),
        ("Page { b: Buffer[1], n: 2, }", "E1160", "accepted"),
        ("7", "E1043", "E1043"),
    ] {
        let slots = observing.map(|slot| (slot, observed)).into_iter();
        let slots = slots.chain(owning.map(|slot| (slot, owned)));
        for (slot, expected) in slots.chain([
            ("SeenOk.A(Ok({}))", contextual(observed)),
            ("KeptOk.A(Ok({}))", contextual(owned)),
        ]) {
            let made = slot.replace("{}", participant);
            let source = format!(
                "{DECLARED} verb keep(abs views: Array[abs Page, 2]) {{ \
                    erg page = Page {{ b: Buffer[1], n: 1, }}; erg other = Page {{ b: Buffer[1], n: 1, }}; \
                    abs bound = ref other; erg eye = Eye {{ p: other, }}; \
                    erg own = Own {{ p: Page {{ b: Buffer[1], n: 1, }}, }}; \
                    erg seen = Seen.A(other); \
                    println(int: bound.n + eye.p.n + own.p.n + views[1].n + other.n); \
                    case abs seen {{ Seen.A(payload) => {{ println(int: payload.n); \
                        erg made = {made}; drop(made); }}, Seen.Z => {{}}, }}; }} \
                verb main() {{ }}"
            );
            let source = match participant {
                "page" => source,
                _ => source.replace("erg page = Page { b: Buffer[1], n: 1, };", ""),
            };
            assert_outcome(&made, &source, expected);
        }
    }
}

/// A float literal without a suffix takes the type of the field, the payload or the element that
/// receives it; one with a suffix and an integer literal do not.
/// REQ-TYPE-0087, REQ-CG-0058
#[test]
fn a_float_literal_takes_the_type_of_its_slot() {
    for (literal, taken) in
        [("1.5", true), ("1.5f32", true), ("1.5f64", false), ("1", false), ("-1.5", false)]
    {
        for (place, rejected) in [
            (
                "erg made = Ratio { x: {}, }; println(int: if made.x == 0.5f32 { 1 } else { 2 });",
                "E1033",
            ),
            (
                "erg made = Ratio { x: 0.5f32, }; made.x = {}; println(int: if made.x == 0.5f32 { 1 } else { 2 });",
                "E1033",
            ),
            ("erg made = Part.A({}); drop(made);", "E1043"),
            ("erg made = PartOk.A(Ok({})); drop(made);", "E1025"),
            ("erg made = Option[f32].Some({}); drop(made);", "E1043"),
            (
                "erg made = Array[f32, 2](); made[1] = {}; println(int: if made[1] == 0.5f32 { 1 } else { 2 });",
                "E1087",
            ),
        ] {
            let body = place.replace("{}", literal);
            let source = format!(
                "struct Ratio {{ x: f32, }} enum Bad {{ Bad, }} enum Part {{ A(f32), Z, }} \
                enum PartOk {{ A(Result[f32, Bad]), Z, }} verb main() {{ {body} }}"
            );
            assert_outcome(&body, &source, if taken { "accepted" } else { rejected });
        }
    }
}

/// A participant of a type parameter that has the name of a declared type fills no field and no
/// payload of the declared type.
/// REQ-TYPE-0081, REQ-TYPE-0087
#[test]
fn a_type_parameter_with_the_name_of_a_type_fills_no_slot_of_that_type() {
    for (parameters, rejected) in [("", None), ("[Page]", Some(())), ("[T]", None)] {
        for (made, code) in [
            ("Own { p: x, }", "E1033"),
            ("Kept.A(x)", "E1043"),
            ("KeptOk.A(Ok(x))", "E1025"),
            ("Seen.A(x)", "E1043"),
        ] {
            let source = format!(
                "{DECLARED} verb ask{parameters}(dat x: Page) {{ erg made = {made}; drop(made); }} \
                verb main() {{ }}"
            );
            let expected = rejected.map_or("accepted", |()| code);
            assert_outcome(&format!("ask{parameters}: {made}"), &source, expected);
        }
    }
}
