//! What ends an arena, and what may outlive it (ADR-0030, ADR-0130): an arena
//! that is replaced, lent, given to a verb, held by a value of any type or
//! made by a turn of a loop, and the values that are placed in it.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "struct Box1 { erg n: Node, k: Int, } enum Kind { One(Node), Two, } struct Node { value: Int, } \
struct Owner { erg bytes: Buffer, n: Int, } \
struct Hv { erg a: Arena[64], } \
struct Seen { abs node: Node, } \
struct Deep { erg held: Option[Hv], n: Int, } \
enum Kept { Whole(Hv), Nothing, } \
verb node(erg n: Int) -> Node { return Node { value: n, }; } \
verb owner(erg n: Int) -> Owner { return Owner { bytes: Buffer[1], n: n, }; } \
verb look(abs n: Node) -> abs Node { return n; } \
verb same[T](dat t: T) -> T { return t; } \
verb put[T](ins place: T, dat value: T) { place = value; } \
verb poke[T](ins place: T) {} \
verb lend(ins a: Arena[64]) {} \
verb take(dat a: Arena[64]) {} \
verb pass(dat a: Arena[64]) -> Arena[64] { return a; } \
verb beside(dat a: Arena[64], abs n: Node) {} \
verb after(dat n: Node, dat a: Arena[64]) {} \
verb shown(dat a: Arena[64], dat s: Seen) {} ";

/// The code and the message of the first error of `source`, or nothing.
fn error_of(source: &str) -> Option<String> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    let error = analyze(&program).err()?;
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    Some(format!("{} {}", diagnostic.code(), diagnostic.message()))
}

const PLACED: &str = "erg a = Arena[64](); erg x = place(arena: ins a, value: dat node(n: 1)); ";

fn in_main(body: &str) -> Option<String> {
    error_of(&format!("{PRELUDE}verb main() {{ erg c = 1; {body} }}"))
}

fn accepts(bodies: &[&str]) {
    for body in bodies {
        assert_eq!(in_main(body), None, "{body}");
    }
}

fn rejects(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        let found = in_main(body).unwrap_or_else(|| panic!("accepted: {body}"));
        assert!(found.contains(expected), "{body}: {found}");
    }
}

fn rejects_verbs(cases: &[(&str, &str)]) {
    for (verb, expected) in cases {
        let source = format!("{PRELUDE}{verb} verb main() {{}}");
        let found = error_of(&source).unwrap_or_else(|| panic!("accepted: {verb}"));
        assert!(found.contains(expected), "{verb}: {found}");
    }
}

/// REQ-CLEAN-0068, REQ-OWN-0044
#[test]
fn a_value_placed_in_a_replaced_arena_is_not_read() {
    let released = "E1079 `x` is used after arena `a`";
    let of_holder = "E1079 `x` is used after arena `h`";
    rejects(&[
        (&format!("{PLACED}a = Arena[64](); println(int: x.value);"), released),
        (&format!("{PLACED}drop(a); a = Arena[64](); println(int: x.value);"), released),
        (&format!("{PLACED}take(a: dat a); a = Arena[64](); println(int: x.value);"), released),
        (&format!("{PLACED}a = pass(a: dat a); println(int: x.value);"), released),
        (&format!("{PLACED}if c == 1 {{ a = Arena[64](); }} println(int: x.value);"), released),
        (&format!("{PLACED}erg y = x; a = Arena[64](); println(int: y.value);"), "E1079 `y`"),
        (
            &format!(
                "{PLACED}erg y = if c == 1 {{ x }} else {{ x }}; a = Arena[64](); println(int: y.value);"
            ),
            "E1079 `y`",
        ),
        (
            "erg h = Hv { a: Arena[64](), }; erg x = place(arena: ins h.a, value: dat node(n: 1)); \
             h.a = Arena[64](); println(int: x.value);",
            of_holder,
        ),
    ]);
    accepts(&[
        &format!(
            "{PLACED}a = Arena[64](); erg y = place(arena: ins a, value: dat node(n: 2)); println(int: y.value);"
        ),
        &format!("{PLACED}a = Arena[64](); x = node(n: 2); println(int: x.value);"),
        &format!("{PLACED}if c == 1 {{ a = Arena[64](); }} else {{ println(int: x.value); }}"),
        &format!("{PLACED}erg b = a; a = Arena[64](); println(int: x.value); drop(b);"),
        &format!("{PLACED}erg n = x.value; a = Arena[64](); println(int: n);"),
        &format!("{PLACED}erg y = same(t: dat x); a = Arena[64](); println(int: y.value);"),
    ]);
}

/// A placed value that is copied into another one, a field, a payload or an element, is no
/// longer in its arena, and the arena may end while the copy lives.
///
/// REQ-OWN-0103
#[test]
fn a_value_copied_out_of_its_arena_outlives_it() {
    for copy in [
        "erg y = Option[Node].Some(x); a = Arena[64](); \
         println(int: case abs y { Option.Some(n) => n.value, Option.None => 0, });",
        "erg y = Box1 { n: x, k: 1, }; drop(a); println(int: y.n.value);",
        "erg y = Box1 { n: node(n: 0), k: 1, }; y.n = x; a = Arena[64](); println(int: y.n.value);",
        "erg y = Array[Option[Node], 2](); y[1] = Option[Node].Some(x); drop(a); \
         println(int: case abs y[1] { Option.Some(n) => n.value, Option.None => 0, });",
        "erg y = Kind.One(x); a = Arena[64](); println(int: case abs y { Kind.One(n) => n.value, Kind.Two => 0, });",
    ] {
        assert_eq!(in_main(&format!("{PLACED}{copy}")), None, "{copy}");
    }
    let returned = "verb f() -> Option[Node] { erg a = Arena[64](); \
        erg x = place(arena: ins a, value: dat node(n: 1)); return Option[Node].Some(x); }";
    assert_eq!(error_of(&format!("{PRELUDE}{returned} verb main() {{}}")), None);
}

/// GitHub issue #356: an element that is given a placed value holds a copy, also when the array
/// outlives the arena or the arms of the value lie in two arenas. An element that is a view, or
/// that holds one, observes the value where it lies and does not outlive its arena.
///
/// REQ-OWN-0103
#[test]
fn an_element_takes_the_copy_of_a_placed_value() {
    accepts(&[
        "erg y = Array[Node, 2](); if c == 1 { erg a = Arena[64](); \
         erg x = place(arena: ins a, value: dat node(n: 1)); y[1] = x; } println(int: y[1].value);",
        "erg y = Array[Array[Node, 2], 2](); for erg i in 0..2 { erg a = Arena[64](); \
         y[i][1] = place(arena: ins a, value: dat node(n: i)); } println(int: y[1][1].value);",
        "erg y = Array[Node, 2](); erg a = Arena[64](); erg b = Arena[64](); \
         erg x = place(arena: ins a, value: dat node(n: 1)); erg z = place(arena: ins b, value: dat node(n: 2)); \
         y[1] = if c == 1 { x } else { z }; drop(a); drop(b); println(int: y[1].value);",
    ]);
    let lent = "verb f(ins y: Array[Node, 2]) { erg a = Arena[64](); \
        erg x = place(arena: ins a, value: dat node(n: 1)); y[1] = x; }";
    assert_eq!(error_of(&format!("{PRELUDE}{lent} verb main() {{}}")), None);
    rejects(&[
        (
            "erg y = Array[Node, 2](); if c == 1 { erg a = Arena[64](); \
             erg x = place(arena: ins a, value: dat node(n: 1)); y[1] = x; println(int: x.value); }",
            "E1005",
        ),
        (
            "erg y = Array[Option[Seen], 2](); if c == 1 { erg a = Arena[64](); \
             erg x = place(arena: ins a, value: dat node(n: 1)); \
             y[1] = Option[Seen].Some(Seen { node: x, }); }",
            "E1018",
        ),
    ]);
    rejects_verbs(&[
        (
            "verb f(ins y: Array[abs Node, 2]) { erg a = Arena[64](); \
             erg x = place(arena: ins a, value: dat node(n: 1)); y[1] = x; }",
            "E1077",
        ),
        (
            "verb f(ins y: Array[Seen, 2]) { erg a = Arena[64](); \
             erg x = place(arena: ins a, value: dat node(n: 1)); y[1] = Seen { node: x, }; }",
            "E1018",
        ),
    ]);
}

/// REQ-CLEAN-0068, REQ-OWN-0015
#[test]
fn a_turn_of_a_loop_ends_the_arena_for_the_next_one() {
    rejects(&[
        (
            &format!(
                "{PLACED}for erg i: Int in 0..3 {{ println(int: x.value); a = Arena[64](); }}"
            ),
            "E1079 `x`",
        ),
        (
            &format!(
                "{PLACED}for erg i: Int in 0..3 {{ if i == 1 {{ a = Arena[64](); continue; }} println(int: x.value); }}"
            ),
            "E1079 `x`",
        ),
        (
            &format!(
                "{PLACED}for erg i: Int in 0..3 {{ if i == 1 {{ a = Arena[64](); break; }} }} println(int: x.value);"
            ),
            "E1079 `x`",
        ),
    ]);
    accepts(&[
        &format!(
            "{PLACED}for erg i: Int in 0..3 {{ x = place(arena: ins a, value: dat node(n: i)); println(int: x.value); a = Arena[64](); }}"
        ),
        &format!(
            "{PLACED}for erg i: Int in 0..3 {{ if i == 1 {{ a = Arena[64](); break; }} println(int: x.value); }}"
        ),
        &format!("{PLACED}for erg i: Int in 0..3 {{ a = Arena[64](); }}"),
    ]);
}

/// REQ-CLEAN-0099
#[test]
fn an_arena_lives_after_a_branch_when_every_path_keeps_an_owner() {
    let two = |body: &str| {
        format!(
            "erg k = 1; erg one = Arena[64](); erg x = place(arena: ins one, value: dat node(n: 1)); \
             erg a = Arena[64](); {body}"
        )
    };
    let read = "println(int: x.value);";
    for body in [
        "if k == 2 { a = one; } else { one = Arena[64](); }",
        "if k == 2 { a = one; } else { drop(one); }",
        "if k == 2 { a = one; } else { take(a: dat one); }",
        "if k == 2 { a = one; }",
        "case k { 2 => { a = one; }, _ => { drop(one); }, };",
        "erg b = case k { 2 => one, _ => { drop(one); Arena[64](); }, };",
        "if k == 2 { erg t = a; a = one; one = t; } drop(one);",
        "if k == 2 { erg t = a; a = one; one = t; } drop(a);",
        "if k == 2 { x = place(arena: ins a, value: dat node(n: 2)); } drop(a);",
        "if k == 1 { } else { x = place(arena: ins a, value: dat node(n: 2)); } drop(one);",
    ] {
        rejects(&[(&two(&format!("{body} {read}")), "E1079 `x`")]);
    }
    for body in [
        "if k == 2 { a = one; } else { a = one; }",
        "if k == 2 { erg t = a; a = one; one = t; }",
        "if k == 2 { x = place(arena: ins a, value: dat node(n: 2)); }",
        "erg b = case k { 2 => one, _ => one, };",
        "loop { x = place(arena: ins a, value: dat node(n: 2)); break; } drop(one);",
    ] {
        accepts(&[&two(&format!("{body} {read}"))]);
    }
    accepts(&[&two("if k == 2 { a = one; } else { drop(one); } \
         erg y = place(arena: ins a, value: dat node(n: 2)); println(int: y.value);")]);
    let leaves = format!(
        "{PRELUDE}verb main() -> Int {{ {} }}",
        two("if k == 2 { a = one; return 3; } println(int: x.value); return 0;")
    );
    assert_eq!(error_of(&leaves), None);
}

/// A value lives after the join where the arena that it lies in on each path has an owner, also
/// when that is another arena on every path: one that is emptied and filled again.
///
/// REQ-CLEAN-0099
#[test]
fn a_value_that_a_path_places_again_lives_with_its_new_arena() {
    let refill = "a = Arena[64](); x = place(arena: ins a, value: dat node(n: 2));";
    for branch in [
        format!("if c == 2 {{ {refill} }}"),
        format!("if c == 2 {{ }} else {{ {refill} }}"),
        format!("case c {{ 2 => {{ {refill} }}, _ => {{ }}, }};"),
        format!("for erg i: Int in 0..3 {{ if i == c {{ {refill} }} }}"),
        format!("for erg i: Int in 0..3 {{ if i == c {{ {refill} break; }} }}"),
        format!(
            "for erg i: Int in 0..3 {{ if i == c {{ {refill} continue; }} println(int: x.value); }}"
        ),
        format!("loop {{ {refill} if c == 1 {{ break; }} }}"),
    ] {
        accepts(&[
            &format!("{PLACED}{branch} println(int: x.value);"),
            &format!("{PLACED}{branch} abs v = ref x; println(int: v.value);"),
        ]);
        rejects(&[
            (&format!("{PLACED}{branch} a = Arena[64](); println(int: x.value);"), "E1079 `x`"),
            (&format!("{PLACED}{branch} drop(a); println(int: x.value);"), "E1079 `x`"),
        ]);
    }
}

/// What a turn finds is what the turns before it left: a value lies in an arena that this turn or
/// an earlier one ended, although the first turn finds it in another.
///
/// REQ-CLEAN-0099, REQ-CLEAN-0068
#[test]
fn a_later_turn_finds_a_value_where_an_earlier_one_placed_it() {
    let two = |body: &str| format!("{PLACED}erg b = Arena[64](); {body}");
    let place = "x = place(arena: ins b, value: dat node(n: 2));";
    rejects(&[
        (
            &two(&format!(
                "for erg i: Int in 0..3 {{ b = Arena[64](); println(int: x.value); {place} }}"
            )),
            "E1079 `x`",
        ),
        (
            &two(&format!(
                "for erg i: Int in 0..3 {{ b = Arena[64](); if c == 2 {{ {place} }} }} println(int: x.value);"
            )),
            "E1079 `x`",
        ),
        (
            &two(&format!(
                "loop {{ b = Arena[64](); if c == 2 {{ break; }} {place} }} println(int: x.value);"
            )),
            "E1079 `x`",
        ),
    ]);
    accepts(&[
        &two(&format!(
            "for erg i: Int in 0..3 {{ println(int: x.value); b = Arena[64](); {place} }} println(int: x.value);"
        )),
        &two(&format!(
            "for erg i: Int in 0..3 {{ b = Arena[64](); {place} for erg j: Int in 0..2 {{ continue; }} println(int: x.value); }}"
        )),
        &two(&format!("loop {{ {place} break; }} drop(a); println(int: x.value);")),
    ]);
}

/// REQ-VIEW-0041, REQ-VIEW-0075
#[test]
fn every_view_of_a_placed_value_keeps_its_arena() {
    let live = |name: &str| format!("E1079 cannot move or drop arena `a` while reference `{name}`");
    for view in ["abs v = ref look(n: abs x);", "abs v = ref x;"] {
        for end in ["drop(a);", "take(a: dat a);", "a = Arena[64]();"] {
            rejects(&[(&format!("{PLACED}{view} {end} println(int: v.value);"), &live("v"))]);
        }
    }
    rejects(&[
        (
            &format!(
                "{PLACED}erg h = Option[abs Node].Some(x); drop(a); \
                println(int: case abs h {{ Option.Some(n) => n.value, Option.None => 0, }});"
            ),
            &live("h"),
        ),
        (
            "erg a = Arena[64](); erg x = place(arena: ins a, value: dat Option[Node].Some(node(n: 1))); \
             case dat x { Option.Some(n) => { take(a: dat a); println(int: n.value); }, \
             Option.None => { take(a: dat a); }, };",
            "E1079 `n` is used after arena `a`",
        ),
    ]);
}

/// REQ-OWN-0100
#[test]
fn an_arena_does_not_end_before_an_owner_that_is_placed_in_it() {
    let live = "E1079 cannot move or drop arena `a` while reference `x` is live";
    let placed = "erg a = Arena[64](); erg x = place(arena: ins a, value: dat owner(n: 1)); ";
    for end in [
        "drop(a);",
        "take(a: dat a);",
        "a = Arena[64]();",
        "erg o = Option[Arena[64]].Some(a); drop(o);",
    ] {
        rejects(&[(&format!("{placed}{end}"), live)]);
        accepts(&[&format!("{placed}drop(x); {end}"), &format!("{PLACED}{end}")]);
    }
    accepts(&[
        &format!("{placed}erg b = a; println(int: x.n);"),
        &format!("{placed}lend(a: ins a); println(int: x.n);"),
    ]);
}

/// REQ-OWN-0101
#[test]
fn a_verb_does_not_get_an_arena_beside_a_value_placed_in_it() {
    let live = "E1079 cannot move or drop arena `a` while reference";
    rejects(&[
        (&format!("{PLACED}beside(a: dat a, n: abs x);"), live),
        (&format!("{PLACED}after(n: dat x, a: dat a);"), live),
        (&format!("{PLACED}erg s = Seen {{ node: x, }}; shown(a: dat a, s: dat s);"), live),
    ]);
    accepts(&["erg a = Arena[64](); erg n = node(n: 1); beside(a: dat a, n: abs n);"]);
}

/// REQ-VIEW-0117
#[test]
fn an_arena_that_is_lent_is_not_replaced() {
    let lent = "E1079 cannot replace arena `a`, which is lent with `ins`";
    rejects_verbs(&[
        ("verb f(ins a: Arena[64]) { a = Arena[64](); }", lent),
        ("verb f(ins a: Array[Option[Hv], 2], dat h: Hv) { a[0] = Option[Hv].Some(h); }", lent),
    ]);
    let generic =
        "E1079 `a` holds an arena and cannot be lent with `ins` to the generic verb `put`";
    rejects(&[
        ("erg a = Arena[64](); erg b = Arena[64](); put(place: ins a, value: dat b);", generic),
        (
            "erg a = Hv { a: Arena[64](), }; erg b = Hv { a: Arena[64](), }; put(place: ins a, value: dat b);",
            generic,
        ),
    ]);
    accepts(&["erg a = Arena[64](); poke(place: ins a); lend(a: ins a);"]);
}

/// REQ-OWN-0042, REQ-OWN-0001
#[test]
fn an_arena_in_a_value_of_any_type_stays_in_its_verb() {
    let local = "E1077";
    rejects_verbs(&[
        (
            "verb f() -> Option[Arena[64]] { erg o = Option[Arena[64]].Some(Arena[64]()); return o; }",
            local,
        ),
        ("verb f() -> Kept { erg k = Kept.Whole(Hv { a: Arena[64](), }); return k; }", local),
        (
            "verb f() -> Deep { erg d = Deep { held: Option[Hv].Some(Hv { a: Arena[64](), }), n: 1, }; return d; }",
            local,
        ),
        (
            "verb f(erg c: Int) -> Hv { return if c == 1 { erg h = Hv { a: Arena[64](), }; h } else { Hv { a: Arena[64](), } }; }",
            local,
        ),
    ]);
}

/// REQ-OWN-0102
#[test]
fn an_arena_of_a_turn_stays_in_the_turn() {
    let turn = "E1077";
    rejects(&[
        (
            "erg o = Option[Hv].None; for erg i: Int in 0..2 { o = Option[Hv].Some(Hv { a: Arena[64](), }); } drop(o);",
            turn,
        ),
        (
            "erg h = Hv { a: Arena[64](), }; for erg i: Int in 0..2 { h = Hv { a: Arena[64](), }; }",
            turn,
        ),
        (
            "erg a = Arena[64](); erg b = Arena[64](); for erg i: Int in 0..2 { drop(b); b = a; a = Arena[64](); }",
            turn,
        ),
        (
            "erg a = Arena[64](); for erg i: Int in 0..2 { erg t = Arena[64](); a = pass(a: dat t); }",
            turn,
        ),
    ]);
    accepts(&[
        "erg a = Arena[64](); for erg i: Int in 0..2 { a = Arena[64](); }",
        "erg a = Arena[64](); for erg i: Int in 0..2 { drop(a); a = Arena[64](); }",
        "erg h = Hv { a: Arena[64](), }; for erg i: Int in 0..2 { h.a = Arena[64](); }",
        "for erg i: Int in 0..2 { erg h = Hv { a: Arena[64](), }; h = Hv { a: Arena[64](), }; }",
    ]);
}

/// REQ-OWN-0099
#[test]
fn an_array_constructor_makes_no_arena() {
    let zeroed = "E1166";
    rejects(&[
        ("erg h = Array[Arena[64], 2]();", zeroed),
        ("erg h = Array[Hv, 2]();", zeroed),
        ("erg h = Array[Kept, 2]();", zeroed),
    ]);
    accepts(&["erg h = Array[Option[Hv], 2](); h[0] = Option[Hv].Some(Hv { a: Arena[64](), });"]);
}

/// REQ-VIEW-0034, REQ-VIEW-0074
#[test]
fn an_arena_is_not_placed_in_another() {
    rejects(&[(
        "erg a = Arena[256](); erg x = place(arena: ins a, value: dat Hv { a: Arena[64](), });",
        "E1078",
    )]);
}

/// What an action does after its first participant was named: it ends the arena `a`, or `b`.
const ENDS: &str = "case c { 1 => { a = Arena[64](); 0; }, _ => 1, }";
const ENDS_OTHER: &str = "case c { 1 => { b = Arena[64](); 0; }, _ => 1, }";

/// The error of `action` with a value `x` placed in `a`, where `END` stands for a part that ends
/// an arena.
fn after_ending(end: &str, action: &str) -> Option<String> {
    let declared = "struct Pair { abs node: Node, n: Int, } enum Both { Two(abs Node, Int), Nil, } \
        struct Text { abs bytes: Buffer, erg n: Int, } \
        verb seen(abs n: Node, erg k: Int) -> Int { return n.value + k; } \
        verb lent(ins n: Node, erg k: Int) -> Int { return n.value + k; } \
        verb given(dat n: Node, erg k: Int) -> Int { return n.value + k; } \
        verb owned(erg n: Node, erg k: Int) -> Int { return n.value + k; } \
        verb added(erg n: Int, erg k: Int) -> Int { return n + k; } \
        verb read(abs p: Pair, erg k: Int) -> Int { return p.node.value + k; } ";
    let main = "erg b = Arena[64](); erg bytes = Buffer[2]; \
        erg t = place(arena: ins a, value: Text { bytes: bytes, n: 1, });";
    let body = format!("{PLACED}{main} {}", action.replace("END", end));
    error_of(&format!(
        "{PRELUDE}{declared}verb go(erg c: Int) -> Int {{ {body} return 0; }} verb main() {{}}"
    ))
}

/// GitHub issue #314: a later argument ended the arena of an earlier participant.
/// REQ-VIEW-0119, REQ-OWN-0123
#[test]
fn a_participant_lies_in_a_living_arena_when_the_action_acts() {
    for (action, name) in [
        ("println(int: seen(n: abs x, k: END));", "x"),
        ("println(int: lent(n: ins x, k: END));", "x"),
        ("println(int: given(n: dat x, k: END));", "x"),
        ("println(int: owned(n: erg x, k: END));", "x"),
        ("println(int: read(p: abs Pair { node: x, n: 1, }, k: END));", "x"),
        (
            "abs v = ref raw_slice(buffer: abs t.bytes, start: 0, length: END); println(int: v[0] as Int);",
            "t",
        ),
        ("println(int: t.bytes[END] as Int);", "t"),
        ("x.value = END;", "x"),
        ("x.value += END;", "x"),
    ] {
        let expected = format!("E1079 `{name}` is used after arena `a`");
        let found = after_ending(ENDS, action).unwrap_or_else(|| panic!("accepted: {action}"));
        assert!(found.contains(&expected), "{action}: {found}");
        assert_eq!(after_ending(ENDS_OTHER, action), None, "{action}");
    }
    for action in [
        "println(int: added(n: x.value, k: END));",
        "println(int: x.value + END);",
        "x = node(n: END); println(int: x.value);",
        "a = Arena[64](); x = node(n: END); println(int: x.value);",
    ] {
        assert_eq!(after_ending(ENDS, action), None, "{action}");
    }
}

/// GitHub issue #313: no binding holds the views of a value that is still under construction.
/// REQ-VIEW-0119
#[test]
fn a_value_under_construction_keeps_the_arenas_that_its_parts_observe() {
    let live = |name: &str| format!("E1079 cannot move or drop arena `a` while reference `{name}`");
    for (action, name) in [
        ("erg p = Pair { node: x, n: END, };", "x"),
        ("erg p = Pair { node: look(n: abs x), n: END, };", "x"),
        ("erg p = Both.Two(x, END);", "x"),
        ("erg h = Text { bytes: t.bytes, n: END, };", "t"),
    ] {
        let found = after_ending(ENDS, action).unwrap_or_else(|| panic!("accepted: {action}"));
        assert!(found.contains(&live(name)), "{action}: {found}");
        assert_eq!(after_ending(ENDS_OTHER, action), None, "{action}");
    }
    let leaves = "case c { 1 => { a = Arena[64](); return 1; }, _ => 1, }";
    assert_eq!(after_ending(leaves, "erg p = Pair { node: x, n: END, };"), None);
    assert_eq!(after_ending(leaves, "println(int: seen(n: abs x, k: END));"), None);
    let plain = "erg p = Box1 { n: x, k: END, }; println(int: p.n.value);";
    assert_eq!(after_ending(ENDS, plain), None, "a copy lies in no arena");
}

/// GitHub issue #308: the arena ended in a later turn than the one that left a view in a place
/// outside the loop.
/// REQ-VIEW-0075
#[test]
fn a_view_of_an_earlier_turn_keeps_its_arena() {
    let turns = |stored: &str, action: &str| {
        let body = format!(
            "erg b = Arena[64](); erg h = Hv {{ a: Arena[64](), }}; \
             erg y = place(arena: ins h.a, value: dat node(n: 2)); \
             {PLACED}erg kept = Option[abs Node].None; \
             loop {{ if c == 2 {{ {action} println(int: case abs kept {{ Option.Some(n) => n.value, \
             Option.None => 0, }}); break; }} kept = Option[abs Node].Some({stored}); c += 1; }}"
        );
        in_main(&body)
    };
    for (stored, action, arena) in [
        ("x", "a = Arena[64]();", "a"),
        ("x", "drop(a);", "a"),
        ("x", "take(a: dat a);", "a"),
        ("x", "erg other = a;", "a"),
        ("look(n: abs x)", "drop(a);", "a"),
        ("x", "loop { a = Arena[64](); break; }", "a"),
        ("y", "h.a = Arena[64]();", "h"),
        ("y", "erg other = h.a;", "h"),
        ("y", "drop(h);", "h"),
    ] {
        let found = turns(stored, action).unwrap_or_else(|| panic!("accepted: {action}"));
        let expected = format!("E1079 cannot move or drop arena `{arena}` while reference `kept`");
        assert!(found.contains(&expected), "{action}: {found}");
        let forgets = format!("kept = Option[abs Node].None; {action}");
        assert_eq!(turns(stored, &forgets), None, "{forgets}");
    }
    for action in
        ["b = Arena[64]();", "drop(h);", "erg z = place(arena: ins a, value: dat node(n: 3));"]
    {
        assert_eq!(turns("x", action), None, "{action}");
    }
}

/// GitHub issue #312: the value of a placement ended the arena that it is placed in.
/// REQ-OWN-0125
#[test]
fn a_placement_finds_the_arena_that_it_was_lent() {
    let placing = |place: &str, end: &str| {
        in_main(&format!(
            "erg a = Arena[64](); erg b = Arena[64](); erg h = Hv {{ a: Arena[64](), }}; \
             erg x = place(arena: ins {place}, value: node(n: case c {{ 1 => {{ {end} 1; }}, _ => 2, }})); \
             println(int: x.value);"
        ))
    };
    for (place, end, code) in [
        ("a", "a = Arena[64]();", "E1065"),
        ("a", "if c == 1 { a = Arena[64](); }", "E1065"),
        ("a", "drop(a); a = Arena[64]();", "E1065"),
        ("h.a", "h.a = Arena[64]();", "E1065"),
        ("h.a", "h = Hv { a: Arena[64](), };", "E1065"),
        ("a", "drop(a);", "E1016"),
        ("a", "take(a: dat a);", "E1016"),
        ("a", "erg other = a;", "E1016"),
        ("h.a", "drop(h);", "E1016"),
    ] {
        let found = placing(place, end).unwrap_or_else(|| panic!("accepted: {place} {end}"));
        assert!(found.starts_with(code), "{place} {end}: {found}");
    }
    for end in [
        "b = Arena[64]();",
        "drop(h);",
        "lend(a: ins a);",
        "erg y = place(arena: ins a, value: node(n: 3)); println(int: y.value);",
        "erg t = Arena[64](); erg y = place(arena: ins t, value: node(n: 3)); println(int: y.value);",
    ] {
        assert_eq!(placing("a", end), None, "{end}");
    }
    accepts(&["erg a = Arena[64](); loop { erg x = place(arena: ins a, value: node(n: case c { \
         1 => { a = Arena[64](); break; }, _ => 2, })); println(int: x.value); break; }"]);
}

/// GitHub issue #318: an owner whose resource has left still kept the arena of its value alive.
/// REQ-OWN-0100
#[test]
fn an_owner_keeps_an_arena_for_what_it_still_holds() {
    let ends = |left: &str| {
        let declared = "struct Two { erg p: Owner, erg q: Owner, n: Int, } \
            struct Pair[T] { erg one: T, n: Int, } \
            verb both() -> Two { return Two { p: owner(n: 1), q: owner(n: 2), n: 3, }; }";
        error_of(&format!(
            "{PRELUDE}{declared} verb main() {{ erg a = Arena[64](); \
             erg o = place(arena: ins a, value: dat owner(n: 1)); \
             erg t = place(arena: ins a, value: dat both()); \
             erg g = place(arena: ins a, value: dat Pair[Buffer] {{ one: Buffer[1], n: 1, }}); \
             {left} a = Arena[64](); }}"
        ))
    };
    let given = "erg b1 = o.bytes; erg b2 = g.one;";
    for left in [
        format!("{given} erg p = t.p; erg q = t.q;"),
        format!("{given} erg p = t.p.bytes; erg q = t.q.bytes;"),
        format!("{given} drop(t);"),
    ] {
        assert_eq!(ends(&left), None, "{left}");
    }
    for (left, name) in [
        ("erg b2 = g.one; drop(t);".to_owned(), "o"),
        ("erg b1 = o.bytes; drop(t);".to_owned(), "g"),
        (format!("{given} erg p = t.p;"), "t"),
        (format!("{given} erg p = t.p; erg q = t.q.n;"), "t"),
    ] {
        let found = ends(&left).unwrap_or_else(|| panic!("accepted: {left}"));
        assert!(found.contains(&format!("while reference `{name}`")), "{left}: {found}");
    }
}

/// An arena that comes back is ended by what ends it afterwards, and one that was replaced before it
/// came back has ended.
///
/// REQ-CLEAN-0099
#[test]
fn an_arena_that_came_back_ends_like_any_other() {
    let after =
        |end: &str| in_main(&format!("{PLACED} erg b = Arena[64](); {end} println(int: x.value);"));
    for end in ["b = a; a = b;", "if c == 1 { b = a; a = b; }", "b = a; a = Arena[64](); a = b;"] {
        assert_eq!(after(end), None, "{end}");
    }
    for end in [
        "b = a; a = b; a = Arena[64]();",
        "b = a; a = b; drop(a);",
        "b = a; b = Arena[64](); a = b;",
        "b = a; if c == 1 { a = b; }",
    ] {
        let found = after(end).unwrap_or_else(|| panic!("accepted: {end}"));
        assert!(found.starts_with("E1079"), "{end}: {found}");
    }
}
