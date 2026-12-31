//! An element or a field whose slot is written with `abs` observes a participant that another
//! owner keeps (ADR-0046). It observes what is stored in it, and what is read of it makes no owner.
use crate::explicit_receiver_parity::{assert_outcome, outcome};

const PRELUDE: &str = "struct Page { b: Buffer, n: Int, } struct Hold[T] { erg v: T, } \
     enum Fault { Bad, } verb mk() -> Page { return Page { b: Buffer[4], n: 1, }; } \
     verb see(abs p: Page) -> Int { return p.n; } ";

/// The places that hold a view, as a parameter and as the expression that reads one.
const PARTS: [(&str, &str); 5] = [
    ("abs xs: Array[abs Page, 2]", "xs[0]"),
    ("abs xs: Array[Array[abs Page, 2], 2]", "xs[0][1]"),
    ("abs h: Hold[abs Page]", "h.v"),
    ("abs h: Hold[Array[abs Page, 2]]", "h.v[1]"),
    ("abs xs: Array[Hold[abs Page], 2]", "xs[1].v"),
];

/// How a part is written: alone, and as an arm of a conditional.
const FORMS: [&str; 3] =
    ["PART", "if c == 1 { PART } else { PART }", "case c { 1 => PART, _ => PART, }"];

/// What makes an owner of `VALUE`: the result of the verb, its body, and the code.
const OWNERS: [(&str, &str, &str); 5] = [
    ("Int", "erg z: Page = VALUE; return z.n;", "E1027"),
    ("Int", "erg z = VALUE; return z.n;", "E1027"),
    ("Int", "erg z = mk(); z = VALUE; return z.n;", "E1027"),
    ("Int", "erg own = Array[Page, 1](); own[0] = VALUE; return own[0].n;", "E1087"),
    ("Page", "return VALUE;", "E1026"),
];

fn program(parameters: &str, result: &str, body: &str) -> String {
    format!(
        "{PRELUDE} verb act({parameters}, erg c: Int) -> {result} {{ {body} }} \
         verb main() -> Int {{ return 0; }}"
    )
}

/// REQ-OWN-0127
#[test]
fn no_owner_is_made_of_a_part_that_only_observes() {
    for (parameters, part) in PARTS {
        for form in FORMS {
            for (result, body, code) in OWNERS {
                let body = body.replace("VALUE", &form.replace("PART", part));
                let source = program(parameters, result, &body);
                assert_outcome(&source, &source, code);
            }
        }
    }
}

/// The payload of a declared `Result` is a part like every other.
/// REQ-OWN-0127
#[test]
fn a_verb_returns_no_result_that_it_only_observes() {
    let body = "return h.v;";
    let source = program("abs h: Hold[abs Result[Int, Fault]]", "Result[Int, Fault]", body);
    assert_outcome(&source, &source, "E1026");
}

/// REQ-OWN-0127
#[test]
fn a_part_that_only_observes_is_read_and_observed_where_it_is() {
    for (parameters, part) in PARTS {
        for (result, body) in [
            ("Int", "return PART.n;"),
            ("Int", "return buffer_length(buffer: abs PART.b);"),
            ("Int", "return see(p: abs PART);"),
        ] {
            let source = program(parameters, result, &body.replace("PART", part));
            assert_outcome(&source, &source, "accepted");
        }
    }
}

/// A `Hold[abs Page]` that a verb owns: a second owner of its page was released twice.
/// REQ-OWN-0127
#[test]
fn the_holder_of_a_view_gives_its_page_to_no_owner() {
    let program = |body: &str| program("dat h: Hold[abs Page]", "Int", body);
    assert_eq!(outcome(&program("return h.v.n;")), "accepted");
    assert_eq!(outcome(&program("erg z: Page = h.v; return z.n;")), "E1027");
    assert_eq!(outcome(&program("erg z = mk(); z = h.v; return z.n;")), "E1027");
}

/// The statement that stores in an element of `xs`, which was lent.
const STORED: [&str; 6] = [
    "erg n = mk(); xs[1] = n;",
    "erg n = mk(); xs[1] = ref n;",
    "erg n = mk(); erg m = mk(); xs[1] = if c == 1 { n } else { m };",
    "xs[1] = mk();",
    "xs[1] = given;",
    "xs[1] = seen;",
];

/// GitHub issue #357: an element of the type `abs Page` observes what is stored in it, as an
/// element of the type `Option[abs Page]` does.
/// REQ-VIEW-0121, REQ-VIEW-0104
#[test]
fn a_lent_array_of_views_keeps_no_view_of_a_participant_of_the_verb() {
    for (array, element) in [
        ("Array[abs Page, 2]", "xs[1]"),
        ("Array[Array[abs Page, 2], 2]", "xs[0][1]"),
        ("Hold[Array[abs Page, 2]]", "xs.v[1]"),
    ] {
        for body in STORED {
            let body = format!("{} return 0;", body.replace("xs[1]", element));
            let parameters = format!("ins xs: {array}, dat given: Page, abs seen: Page");
            let source = program(&parameters, "Int", &body);
            assert_outcome(&source, &source, "E1018");
        }
    }
    let twin = "erg n = mk(); xs[1] = Option[abs Page].Some(n); return 0;";
    let source = program("ins xs: Array[Option[abs Page], 2]", "Int", twin);
    assert_outcome(&source, &source, "E1018");
}

/// What a participant that was lent holds may be stored in another element of it.
/// REQ-VIEW-0121, REQ-VIEW-0104
#[test]
fn a_lent_array_of_views_keeps_what_its_own_views_observe() {
    let source = program("ins xs: Array[abs Page, 2]", "Int", "xs[1] = xs[0]; return 0;");
    assert_outcome(&source, &source, "accepted");
    let parameters = "ins xs: Array[abs Page, 2], abs ys: Array[abs Page, 2]";
    let source = program(parameters, "Int", "xs[1] = ys[0]; return 0;");
    assert_outcome(&source, &source, "E1018");
}

/// The element observes its value, so the value stays with its owner, is frozen, and outlives the
/// array.
/// REQ-VIEW-0121, REQ-VIEW-0023, REQ-VIEW-0024
#[test]
fn the_value_of_an_element_that_is_a_view_stays_with_its_owner() {
    for (result, body, code) in [
        ("Int", "erg n = mk(); erg xs = given; xs[1] = n; return n.n;", "accepted"),
        ("Int", "erg n = mk(); erg xs = given; xs[1] = n; drop(n); return 0;", "E1009"),
        ("Int", "erg xs = given; { erg n = mk(); xs[1] = n; } return 0;", "E1018"),
        ("Array[abs Page, 2]", "erg n = mk(); erg xs = given; xs[1] = n; return xs;", "E1018"),
    ] {
        let source = program("dat given: Array[abs Page, 2]", result, body);
        assert_outcome(&source, &source, code);
    }
}

/// A verb whose parameter `v` is a `ROLE v: T`, and one that infers `T` from another argument.
const TAKERS: [(&str, &str); 3] = [
    ("verb take[T](ROLE v: T) -> Int { return 1; }", "take[abs Page](v: GIVEN)"),
    (
        "verb take[T](abs a: Option[T], ROLE v: T) -> Int { return 1; }",
        "take(a: abs held, v: GIVEN)",
    ),
    (
        "verb take[T](ROLE v: T) -> Hold[T] { return Hold[T] { v: v, }; }",
        "take[abs Page](v: GIVEN).v.n",
    ),
];

/// Every form of an owner: the ways to write `p` and `k.v` with their role, and what nothing holds.
const OWNERS_GIVEN: [&str; 6] =
    ["ROLE p", "ROLE k.v", "mk()", "ROLE mk()", "(mk())", "Page { b: Buffer[2], n: 5, }"];

fn call_program(verb: &str, call: &str, role: &str, given: &str) -> String {
    let (verb, given) = (verb.replace("ROLE", role), given.replace("ROLE", role));
    let call = call.replace("GIVEN", &given);
    let body = format!(
        "erg p = mk(); erg k = Hold[Page] {{ v: mk(), }}; erg r = mk(); \
         erg held = Option[abs Page].Some(r); \
         erg got = {call}; return case held {{ Option.Some(z) => z.n + got, Option.None => 0, }};"
    );
    format!("{PRELUDE} {verb} verb main() -> Int {{ {body} }}")
}

/// The slot only observes, so no participant would release the owner: it was lost, or leaked.
///
/// GitHub issue #361.
/// REQ-OWN-0128
#[test]
fn an_owner_is_handed_to_no_parameter_that_only_observes() {
    for (verb, call) in TAKERS {
        for role in ["dat", "erg"] {
            for given in OWNERS_GIVEN {
                let source = call_program(verb, call, role, given);
                assert_eq!(outcome(&source), "E1025", "{source}");
            }
        }
    }
}

/// GitHub issue #361: the owner is found where the call is a part of something else, in a
/// generic verb and in the value of a `return`.
/// REQ-OWN-0128
#[test]
fn an_owner_for_a_parameter_that_only_observes_is_found_at_every_place() {
    let same = "verb same[T](dat v: T) -> T { return v; }";
    for verb in [
        "verb act(dat p: Page) -> Int { return see(p: abs same[abs Page](v: dat p)); }",
        "verb act(dat p: Page) -> Hold[abs Page] { return Hold[abs Page] { v: same[abs Page](v: dat p), }; }",
        "verb act(dat p: Page) -> Result[abs Page, Fault] { return Ok(same[abs Page](v: dat p)); }",
        "verb act(dat p: Page) -> Option[abs Page] { return Option[abs Page].Some(same[abs Page](v: dat p)); }",
        "verb act[T](dat t: T) -> Int { drop(same[abs T](v: dat t)); return 0; }",
        "verb act[T](dat t: Array[T, 2]) -> Int { drop(same[abs Array[T, 2]](v: dat t)); return 0; }",
    ] {
        let source = format!("{PRELUDE} {same} {verb} verb main() -> Int {{ return 0; }}");
        assert_eq!(outcome(&source), "E1025", "{source}");
    }
}

/// REQ-OWN-0128
#[test]
fn an_owner_is_handed_to_a_parameter_that_owns_it() {
    for (verb, call) in [TAKERS[0], TAKERS[2]] {
        for given in OWNERS_GIVEN {
            let source = call_program(verb, &call.replace("abs Page", "Page"), "dat", given);
            assert_eq!(outcome(&source), "accepted", "{source}");
        }
    }
}

/// What a generic verb does with the payload `v` of the type `T`, and whether it hands it on.
const USES: [(&str, bool); 9] = [
    ("take(v: dat v)", true),
    ("take[T](v: dat v)", true),
    ("keep(v: erg v)", true),
    ("look(v: abs same(v: dat v))", true),
    ("eat(self: dat v)", true),
    ("look(v: abs v)", false),
    ("look[abs T](v: abs v)", false),
    ("meet(self: abs v)", false),
    ("whole(g: dat Option[T].Some(v))", false),
];

/// A verb that hands on the payload of its option, one that hands its option to it, and `main`,
/// which gives the type that `CALL` names.
fn handing_program(handed: &str, body: &str) -> String {
    format!(
        "{PRELUDE} role Eat {{ verb eat(dat self: Self) -> Int; verb meet(abs self: Self) -> Int; }} \
         perform Eat for Page {{ verb eat(dat self: Page) -> Int {{ return self.n; }} \
         verb meet(abs self: Page) -> Int {{ return self.n; }} }} \
         verb take[T](dat v: T) -> Int {{ return 1; }} verb keep[T](erg v: T) -> Int {{ return 1; }} \
         verb look[T](abs v: T) -> Int {{ return 1; }} verb same[T](dat v: T) -> T {{ return v; }} \
         verb whole[T](dat g: Option[T]) -> Int {{ return 1; }} \
         verb first[T: Eat](dat g: Option[T]) -> Int {{ \
         return case dat g {{ Option.Some(v) => {handed}, Option.None => 0, }}; }} \
         verb through[A, B: Eat](abs a: A, dat g: Option[B]) -> Int {{ return first(g: dat g); }} \
         verb main() -> Int {{ erg p = mk(); {body} }}"
    )
}

/// The verb has a view, and nothing that a new owner could take.
///
/// GitHub issue #371.
/// REQ-OWN-0129
#[test]
fn a_verb_hands_no_view_to_a_new_owner() {
    for call in [
        "return first[abs Page](g: dat Option[abs Page].Some(p));",
        "return first(g: dat Option[abs Page].Some(p));",
        "return through[Int, abs Page](a: abs p.n, g: dat Option[abs Page].Some(p));",
        "return through(a: abs p, g: dat Option[abs Page].Some(p));",
    ] {
        for (handed, is_handed_on) in USES {
            let source = handing_program(handed, call);
            let expected = if is_handed_on { "E1025" } else { "accepted" };
            assert_eq!(outcome(&source), expected, "{source}");
        }
    }
}

/// What a generic verb does with the payload `v` of the type `T` that only an owner can do.
const OWNING_USES: [&str; 12] = [
    "{ erg h = v; look(v: abs h); }",
    "{ erg h: T = v; 1; }",
    "{ erg h = if true { v } else { v }; 1; }",
    "{ loop { erg h = v; break; } 1; }",
    "{ erg h = v; h = same(v: dat h); 1; }",
    "{ drop(v); 1; }",
    "{ drop(same(v: dat v)); 1; }",
    "lend(v: ins v)",
    "lend[T](v: ins v)",
    "feed(self: ins v)",
    "{ erg h = Hold[T] { v: v, }; 1; }",
    "{ println(int: whole(g: dat Option[Hold[T]].Some(Hold[T] { v: v, }))); 1; }",
];

/// What the verbs of [`OWNING_USES`] need beside the ones of [`handing_program`].
const OWNING_VERBS: &str = "verb lend[T](ins v: T) -> Int { return 1; }
    role Feed { verb feed(ins self: Self) -> Int; }
    perform Feed for Page { verb feed(ins self: Page) -> Int { return self.n; } } ";

fn owning_program(used: &str, body: &str) -> String {
    let program = handing_program(used, body).replace("[T: Eat]", "[T: Eat + Feed]");
    program.replace("B: Eat]", "B: Eat + Feed]").replacen(
        "role Eat",
        &format!("{OWNING_VERBS} role Eat"),
        1,
    )
}

/// The verb has a view, which it can neither own nor lend: it is another participant's.
///
/// GitHub issue #377.
/// REQ-OWN-0129
#[test]
fn a_verb_owns_drops_and_lends_no_view() {
    for used in OWNING_USES {
        for call in [
            "return first[abs Page](g: dat Option[abs Page].Some(p));",
            "return through(a: abs p, g: dat Option[abs Page].Some(p));",
        ] {
            let source = owning_program(used, call);
            assert_eq!(outcome(&source), "E1025", "{source}");
        }
        let source = owning_program(used, "return first(g: dat Option[Page].Some(p));");
        assert_eq!(outcome(&source), "accepted", "{source}");
    }
}

/// A verb assigns, returns and lends on what it was given: a view is assigned to no owner and is
/// returned as none, and what the caller lends can be lent on.
///
/// GitHub issue #377.
/// REQ-OWN-0129
#[test]
fn a_verb_assigns_and_returns_no_view_as_an_owner() {
    let verbs = "verb set[T](ins o: T, dat g: Option[T]) -> Int { case dat g { Option.Some(v) => { o = v; }, Option.None => { }, }; return 1; }
        verb put[T](dat a: Option[T], dat b: Option[T]) -> Int { case dat a { Option.Some(o) => { case dat b { Option.Some(v) => { o = v; }, Option.None => { }, }; }, Option.None => { }, }; return 1; }
        verb open_up[T](dat g: Option[T]) -> T { case dat g { Option.Some(v) => { return v; }, Option.None => { loop { } }, }; }
        verb chosen[T](dat g: Option[T]) -> T { return case dat g { Option.Some(v) => v, Option.None => { loop { } }, }; }
        verb lend[T](ins v: T) -> Int { return 1; }
        verb lend_on[T](ins v: T) -> Int { return lend(v: ins v); }";
    for (call, code) in [
        ("return set[TYPE](o: ins q, g: dat Option[TYPE].Some(p));", "E1025"),
        ("return put[TYPE](a: dat Option[TYPE].Some(q), b: dat Option[TYPE].Some(p));", "E1025"),
        ("erg r = open_up[TYPE](g: dat Option[TYPE].Some(p)); return r.n;", "E1025"),
        ("erg r = chosen(g: dat Option[TYPE].Some(p)); return r.n;", "E1025"),
        ("return lend_on[TYPE](v: ins p);", "accepted"),
    ] {
        for (given, expected) in [("abs Page", code), ("Page", "accepted")] {
            let body = call.replace("TYPE", given);
            let source = format!(
                "{PRELUDE} {verbs} verb main() -> Int {{ erg p = mk(); erg q = mk(); {body} }}"
            );
            assert_eq!(outcome(&source), expected, "{source}");
        }
    }
}

/// GitHub issue #371: the types that own their value, and a view for a type parameter that the
/// verb does not hand on.
/// REQ-OWN-0129
#[test]
fn a_verb_hands_on_what_it_owns() {
    for call in [
        "return first(g: dat Option[Page].Some(p));",
        "return through(a: abs p, g: dat Option[Page].Some(mk()));",
        "return through[abs Page, Page](a: abs p, g: dat Option[Page].Some(mk()));",
    ] {
        for (handed, _) in USES {
            let source = handing_program(handed, call);
            assert_eq!(outcome(&source), "accepted", "{source}");
        }
    }
}

/// REQ-OWN-0128
#[test]
fn a_participant_is_observed_by_a_parameter_of_a_type_written_with_abs() {
    for given in ["abs p", "ref p", "abs mk()", "abs v"] {
        let source = format!(
            "{PRELUDE} verb look[T](abs v: T) -> Int {{ return 1; }} verb main() -> Int {{ \
             erg p = mk(); abs v: Page = ref p; return look[abs Page](v: {given}) + p.n; }}"
        );
        assert_eq!(outcome(&source), "accepted", "{source}");
    }
}

/// The element of an array that the verb owns takes no owner that nobody holds, as an `abs` field
/// and an `abs` payload take none.
///
/// GitHub issue #361.
/// REQ-VIEW-0098, REQ-VIEW-0121
#[test]
fn an_element_that_is_a_view_takes_no_fresh_owner() {
    for (array, element) in [
        ("Array[abs Page, 2]", "ys[1]"),
        ("Array[Array[abs Page, 2], 2]", "ys[0][1]"),
        ("Hold[Array[abs Page, 2]]", "ys.v[1]"),
    ] {
        for (value, code) in [
            ("mk()", "E1160"),
            ("ref mk()", "E1160"),
            ("Page { b: Buffer[2], n: 1, }", "E1160"),
            ("if c == 1 { n } else { mk() }", "E1160"),
            ("if c == 1 { n } else { m }", "accepted"),
        ] {
            let body =
                format!("erg n = mk(); erg m = mk(); erg ys = xs; {element} = {value}; return 0;");
            let source = program(&format!("dat xs: {array}"), "Int", &body);
            assert_outcome(&source, &source, code);
        }
    }
}
