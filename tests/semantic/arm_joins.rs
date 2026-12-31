//! What the arms of an `if` and of a `case` hand over is joined by one rule: both conditionals of
//! one program are judged alike.
use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Page { n: Int, } struct Leaf { b: Buffer, } \
     verb page(erg n: Int) -> Page { return Page { n: n, }; } \
     verb leaf(erg n: Int) -> Leaf { return Leaf { b: Buffer[n], }; } \
     verb byte() -> u8 { return 7u8; } verb unit() -> Void { } verb note() { } \
     verb observed(abs p: Page) -> Result[abs Page, Int] { return Result[abs Page, Int].Ok(p); } \
     struct Shown { abs page: Page, } struct Kept { erg page: Page, } struct Plain { page: Page, } \
     verb seen(abs p: Page) -> abs Page { return p; } verb eaten(dat p: Page) -> Int { return p.n; } ";

/// Judges the body `body` of a verb twice: `CHOOSE<A | B>` in it is an `if` whose arms are `A` and
/// `B`, and a `case` whose arms are these blocks.
fn assert_joined(body: &str, expected: &str) {
    let (before, choice) = body.split_once("CHOOSE<").expect("the body has a conditional");
    let (arms, after) = choice.split_once(">").expect("the conditional ends");
    let (first, other) = arms.split_once(" | ").expect("the conditional has two arms");
    for conditional in [
        format!("if c {{ {first}; }} else {{ {other}; }}"),
        format!("case c {{ true => {{ {first}; }}, false => {{ {other}; }}, }}"),
    ] {
        let source = format!(
            "{PRELUDE} verb act(erg c: Bool, abs p: Page, abs pages: Array[abs Page, 2]) \
             -> Result[Int, Int] {{ {before}{conditional}{after} }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(&source, &source, expected);
    }
}

/// An owner, a number, a view of an element and what an `if` in an arm chooses.
/// REQ-CG-0081, REQ-TYPE-0059, REQ-TYPE-0061
#[test]
fn a_conditional_hands_over_what_its_arms_agree_on() {
    for body in [
        "erg x = CHOOSE<page(n: 1) | page(n: 2)>; return Result[Int, Int].Ok(x.n);",
        "erg x = CHOOSE<byte() | byte()>; erg y: u8 = x; return Result[Int, Int].Ok(y as Int);",
        "erg x: u8 = CHOOSE<byte() | 3>; return Result[Int, Int].Ok(x as Int);",
        "erg x: u8 = CHOOSE<3 | 4>; return Result[Int, Int].Ok(x as Int);",
        "erg x: f32 = CHOOSE<1.5 | 2.5>; erg y: f32 = x; return Result[Int, Int].Ok(0);",
        "erg x = CHOOSE<3 | return Result[Int, Int].Ok(4)>; erg y: Int = x; return Result[Int, Int].Ok(y);",
        "erg x: u8 = CHOOSE<if c { byte(); } else { 3; } | 4>; return Result[Int, Int].Ok(x as Int);",
        "erg x = CHOOSE<leaf(n: 1) | if c { leaf(n: 2); } else { leaf(n: 3); }>; \
         return Result[Int, Int].Ok(buffer_length(buffer: abs x.b));",
        "erg o = Option[abs Page].Some(CHOOSE<pages[0] | pages[1]>); \
         return Result[Int, Int].Ok(case abs o { Option.Some(q) => q.n, Option.None => 0, });",
    ] {
        assert_joined(body, "accepted");
    }
}

/// REQ-CG-0081, REQ-TYPE-0059, REQ-TYPE-0054
#[test]
fn arms_that_hand_over_two_types_do_not_agree() {
    for (body, code) in [
        ("erg x = CHOOSE<byte() | 3>; return Result[Int, Int].Ok(0);", "E1025"),
        ("erg x = CHOOSE<page(n: 1) | leaf(n: 1)>; return Result[Int, Int].Ok(0);", "E1025"),
        ("erg x: u8 = CHOOSE<byte() | 300>; return Result[Int, Int].Ok(0);", "E1068"),
        ("erg x: Int = CHOOSE<byte() | byte()>; return Result[Int, Int].Ok(0);", "E1027"),
        (
            "erg x = CHOOSE<if c { 1; } else { \"a\"; } | 2>; return Result[Int, Int].Ok(0);",
            "E1025",
        ),
        ("erg x = CHOOSE<if c { 1; } else { } | 2>; return Result[Int, Int].Ok(0);", "E1025"),
    ] {
        assert_joined(body, code);
    }
}

/// The type parameter `Page` of the verb is no `Page` that the program declares.
/// REQ-CG-0081, REQ-TYPE-0081
#[test]
fn a_type_parameter_with_the_name_of_a_type_is_another_type_in_an_arm() {
    for conditional in [
        "if true { page(n: 1) } else { x }",
        "case 1 { 1 => page(n: 1), _ => x, }",
        "case 1 { 1 => { if true { page(n: 1); } else { x; } }, _ => page(n: 2), }",
    ] {
        let source = |parameter: &str| {
            format!(
                "{PRELUDE} verb act[{parameter}](dat x: {parameter}) -> Int \
                 {{ erg y = {conditional}; return 1; }} \
                 verb main() -> Int {{ return act(x: dat 7); }}"
            )
        };
        assert_outcome("a parameter", &source("Page"), "E1025");
        assert_outcome("another name", &source("T"), "E1025");
    }
}

/// The value of a `case` that a statement holds is received by nobody. The call of a verb that
/// hands nothing over stands beside any arm. A value beside a value of another type does not, and
/// how the two are held makes no difference to a statement that only observes them.
/// REQ-TYPE-0060, REQ-CG-0085
#[test]
fn an_action_that_hands_nothing_over_stands_beside_any_arm() {
    for (arms, expected) in [
        ("true => unit(), false => 6,", "accepted"),
        ("true => 6, false => unit(),", "accepted"),
        ("true => unit(), false => \"a\",", "accepted"),
        ("true => unit(), false => note(),", "accepted"),
        ("true => note(), false => 6,", "accepted"),
        ("true => { byte(); }, false => 6,", "accepted"),
        ("true => observed(p: abs p)?, false => page(n: 2),", "accepted"),
        ("true => 6, false => \"a\",", "E1025"),
        ("true => byte(), false => 6,", "E1025"),
    ] {
        let source = format!(
            "{PRELUDE} verb act(erg c: Bool, abs p: Page) -> Result[Int, Int] \
             {{ case c {{ {arms} }}; return Result[Int, Int].Ok(0); }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(arms, &source, expected);
    }
}

/// A view that an element holds, beside a name, a field, a payload, the result of a call and a value
/// that the arm makes. Where the value is only read, every arm lends a participant.
/// REQ-CG-0081, REQ-CG-0085
#[test]
fn a_place_that_observes_takes_a_view_beside_any_arm_of_its_type() {
    let others = ["p", "h.page", "q", "seen(p: abs p)", "page(n: 2)", "o.page"];
    for other in others {
        for arms in [format!("pages[0] | {other}"), format!("{other} | pages[0]")] {
            for place in [
                format!("abs x = ref CHOOSE<{arms}>; println(int: x.n);"),
                format!("erg x = Shown {{ page: CHOOSE<{arms}>, }}; println(int: x.page.n);"),
                format!("erg x = Option[abs Page].Some(CHOOSE<{arms}>); drop(x);"),
                format!("println(int: (CHOOSE<{arms}>).n);"),
            ] {
                assert_joined(&observing(&place), "accepted");
            }
        }
    }
}

/// The body of a verb that has a holder, an owner and a payload, and then the statement `place`.
fn observing(place: &str) -> String {
    format!(
        "erg h = Shown {{ page: p, }}; erg o = Kept {{ page: page(n: 4), }}; \
         erg e = observed(p: abs p); \
         case abs e {{ Result.Ok(q) => {{ {place} }}, Result.Err(_) => {{}}, }}; \
         return Result[Int, Int].Ok(o.page.n + h.page.n);"
    )
}

/// A place that owns has nothing to own when an arm only lends its participant, and a lent array
/// keeps no view of a participant that ends with the verb.
/// REQ-CG-0085, REQ-VIEW-0059, REQ-VIEW-0091, REQ-VIEW-0121
#[test]
fn a_place_that_owns_takes_no_view_from_a_call_or_an_arm() {
    for view in
        ["seen(p: abs p)", "CHOOSE<seen(p: abs p) | pages[0]>", "CHOOSE<seen(p: abs p) | p>"]
    {
        for (place, code) in [
            ("erg x = VIEW;", "E1019"),
            ("erg x = page(n: 1); x = VIEW;", "E1019"),
            ("erg x = Kept { page: VIEW, };", "E1019"),
            ("erg x = Plain { page: VIEW, };", "E1019"),
            ("erg x = Kept { page: page(n: 1), }; x.page = VIEW;", "E1019"),
            ("erg x = Option[Page].Some(VIEW);", "E1019"),
            ("erg x = Array[Page, 2](); x[0] = VIEW;", "E1019"),
            ("erg x = eaten(p: dat VIEW);", "E1010"),
        ] {
            let body = format!("{} return Result[Int, Int].Ok(0);", place.replace("VIEW", view));
            match view.contains("CHOOSE") {
                true => assert_joined(&body, code),
                false => assert_joined(&format!("erg z = CHOOSE<1 | 2>; {body}"), code),
            }
        }
    }
    for value in ["seen(p: abs own)", "if c { seen(p: abs own) } else { pages[1] }"] {
        let source = format!(
            "{PRELUDE} verb act(erg c: Bool, ins pages: Array[abs Page, 2]) -> Int \
             {{ erg own = page(n: 1); pages[0] = {value}; return 0; }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(value, &source, "E1018");
    }
}
