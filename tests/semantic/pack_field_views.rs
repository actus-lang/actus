//! Views of the array fields of a pack (ADR-0042): one whose elements lie as those of an array is
//! observed as any place, one whose elements are bits only by a call, for as long as it runs.

/// A storage of bytes, and the number of its bits.
const BYTES: (&str, usize) = ("Array[u8, 40]", 320);

/// A storage that is one number, and the number of its bits.
const NUMBER: (&str, usize) = ("u128", 128);

/// The declarations and the statements of a form that keeps a view of the field `q.part` of the
/// `abs` participant `q`; `Items` stands for the type of the field.
const KEPT: &[(&str, &str)] = &[
    ("struct S { abs part: Items, }", "erg s = S { part: q.part, };"),
    ("struct S { abs part: Items, }", "erg s = S { part: (q.part), };"),
    (
        "struct S { abs part: Items, }",
        "erg s = S { part: if q.part[0] == 5 { q.part } else { q.part }, };",
    ),
    (
        "struct S { abs part: Items, }",
        "erg s = Option[S].None; for erg i in 0..2 { s = Option[S].Some(S { part: q.part, }); }",
    ),
    ("struct S { abs part: Items, } verb v(abs p: Q) -> S { return S { part: p.part, }; }", ""),
    (
        "struct S { abs part: Items, } verb hold(abs a: Items) -> S { return S { part: a, }; }",
        "erg s = hold(a: abs q.part);",
    ),
    ("struct G[T] { abs part: T, }", "erg s = G[Items] { part: q.part, };"),
    ("enum E { See(abs Items), Nope, }", "erg s = E.See(q.part);"),
    ("", "erg s = Option[abs Items].Some(q.part); see(o: abs s);"),
    (
        "verb v(abs p: Q) -> Result[abs Items, Int] { return Result[abs Items, Int].Ok(p.part); }",
        "",
    ),
    (
        "",
        "erg o = Option[abs Q].Some(q); case abs o { \
         Option.Some(p) => { erg s = Option[abs Items].Some(p.part); see(o: abs s); }, \
         Option.None => { }, };",
    ),
    ("", "abs w = ref if q.part[0] == 5 { q.part } else { q.part };"),
    ("", "case abs q.part { _ => { }, };"),
    ("verb v(abs p: Q) -> abs Items { return p.part; }", ""),
    ("verb first(abs a: Items) -> abs Items { return a; }", "abs w = ref first(a: abs q.part);"),
    (
        "verb keep[T](abs t: T) -> Option[abs T] { return Option[abs T].Some(t); }",
        "erg s = keep[Items](t: abs q.part); see(o: abs s);",
    ),
    (
        "role R { verb pick(abs self: Self, abs a: Items) -> Option[abs Items]; }",
        "} \
         verb pass(abs r: dynamic R, abs q: Q) { \
         erg s = pick(self: abs r, a: abs q.part); see(o: abs s);",
    ),
];

/// What `actus check` says of a program with the pack `Q`, whose field `part` is two numbers of
/// the type `number` at bit `first`: the code and the text that the error points at.
fn verdict(
    ((storage, bits), layout): ((&str, usize), &str),
    (number, first): (&str, usize),
    form: (&str, &str),
) -> Option<(String, String)> {
    let width: usize = number[1..].parse().expect("a width");
    let array = format!("Array[{number}, 2]");
    let filled = |text: &str| text.replace("Items", &array);
    let end = first + 2 * width;
    let source = format!(
        "pack Q {{ erg storage: {storage}; layout {layout}; fields {{ erg low: u{first} at 0; \
         erg part: {array} at {first}; erg rest: Array[u1, {}] at {end}; }} }} {} \
         verb go(abs q: Q) {{ {} }} verb main() {{ }} \
         verb see(abs o: Option[abs {array}]) {{ }}",
        bits - end,
        filled(form.0),
        filled(form.1),
    );
    let (tokens, errors) = actus::lexer::scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program =
        actus::parser::parse(tokens).unwrap_or_else(|error| panic!("{error:?}: {source}"));
    let error = actus::semantic::analyze(&program).err()?;
    let code = actus::diagnostics::semantic_diagnostic(&error).code().to_owned();
    Some((code, source[error.span.start..error.span.end].to_owned()))
}

/// Every form that keeps a view of a field whose elements are bits is rejected at the field: of
/// numbers that are no whole bytes, that begin inside a byte, or whose bytes have the other order,
/// and of numbers of several bytes at an address that is not aligned for them in every pack.
///
/// GitHub issue #344.
/// REQ-VIEW-0120
#[test]
fn no_view_of_the_bits_of_a_pack_is_kept() {
    let bits = [
        ((BYTES, "little"), ("u31", 32)),
        ((BYTES, "little"), ("u8", 5)),
        ((BYTES, "big"), ("u32", 32)),
        ((BYTES, "little"), ("u128", 32)),
        ((BYTES, "little"), ("u32", 32)),
        ((BYTES, "little"), ("u16", 40)),
        ((NUMBER, "little"), ("u32", 40)),
        ((NUMBER, "little"), ("u16", 8)),
    ];
    for form in KEPT {
        for (layout, part) in bits {
            let found = verdict(layout, part, *form);
            let (code, place) = found.unwrap_or_else(|| panic!("{layout:?} {part:?}: {form:?}"));
            assert_eq!(code, "E1174", "{layout:?} {part:?}: {form:?}");
            assert!(["q.part", "p.part"].contains(&place.as_str()), "{place}: {form:?}");
        }
    }
}

/// The same forms keep a view of a field whose elements lie as those of an array do.
///
/// GitHub issue #344.
/// REQ-VIEW-0120
#[test]
fn a_view_of_an_array_in_the_storage_is_kept() {
    let places = [
        ((NUMBER, "little"), ("u32", 32)),
        ((NUMBER, "little"), ("u16", 48)),
        ((BYTES, "little"), ("u8", 40)),
        ((BYTES, "big"), ("u8", 32)),
    ];
    for form in KEPT {
        for (layout, part) in places {
            assert_eq!(verdict(layout, part, *form), None, "{layout:?} {part:?}: {form:?}");
        }
    }
}

/// A pack that a call lends is the pack of its owner, so its fields are judged alike.
///
/// REQ-VIEW-0120, REQ-CG-0085
#[test]
fn the_bits_of_a_pack_that_a_call_lends_are_not_kept() {
    let lent = "struct S { abs part: Items, } verb lent(abs p: Q) -> abs Q { return p; } \
         verb tried(abs p: Q) -> Result[abs Q, Int] { return Result[abs Q, Int].Ok(p); }";
    let tried = format!(
        "{lent} verb t(abs q: Q) -> Result[Int, Int] {{ \
         erg s = S {{ part: tried(p: abs q)?.part, }}; return Result[Int, Int].Ok(0); }}"
    );
    for form in [(lent, "erg s = S { part: lent(p: abs q).part, };"), (tried.as_str(), "")] {
        let (code, _) = verdict((BYTES, "little"), ("u8", 5), form).expect("a kept view of bits");
        assert_eq!(code, "E1174", "{form:?}");
        assert_eq!(verdict((NUMBER, "little"), ("u32", 32), form), None, "{form:?}");
    }
}

/// What `actus check` says of a verb that does `action` with the packed struct `u`: the code and
/// the text that the error points at.
fn packed_verdict(action: &str) -> Option<(String, String)> {
    let source = format!(
        "meta repr(C) struct P {{ x: i64, y: i64, }} \
         meta repr(C) struct B {{ a: u8, b: Array[u8, 3], }} \
         meta repr(C) enum Side {{ Left, Right, }} \
         meta repr(C) enum E {{ Two(P), Nope, }} \
         meta repr(packed) struct U {{ k: u8, p: P, n: i64, b: B, s: Side, e: E, \
         r: Array[P, 2], w: Array[u32, 2], }} \
         struct Holder {{ erg u: U, }} struct Seen {{ abs p: P, }} \
         verb sum(abs p: P) -> i64 {{ return p.x +% p.y; }} \
         verb raise(ins p: P) {{ p.x = 1; }} \
         verb whole(abs p: P) -> abs P {{ return p; }} \
         verb go(abs u: U, abs h: Holder, ins lent: U, erg i: Int) {{ {action} }} \
         verb main() {{ }}"
    );
    let (tokens, errors) = actus::lexer::scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program =
        actus::parser::parse(tokens).unwrap_or_else(|error| panic!("{error:?}: {source}"));
    let error = actus::semantic::analyze(&program).err()?;
    let code = actus::diagnostics::semantic_diagnostic(&error).code().to_owned();
    Some((code, source[error.span.start..error.span.end].to_owned()))
}

/// Nothing keeps a view of a part of a packed struct, at any depth, whose type needs an address
/// that is aligned.
///
/// REQ-VIEW-0120
#[test]
fn no_view_of_an_unaligned_part_of_a_packed_struct_is_kept() {
    let kept = [
        ("abs v = ref u.p;", "u.p"),
        ("abs v = ref h.u.p;", "h.u.p"),
        ("abs v = ref u.r;", "u.r"),
        ("abs v = ref u.r[i];", "u.r[i]"),
        ("abs v = ref u.w;", "u.w"),
        ("abs v = ref if i == 1 { u.p } else { u.r[0] };", "u.p"),
        ("erg s = Seen { p: u.p, };", "u.p"),
        ("erg s = Option[abs P].Some(u.p);", "u.p"),
        ("println(int: whole(p: abs u.p).x);", "u.p"),
        ("case abs u.e { E.Two(p) => { }, E.Nope => { }, };", "u.e"),
    ];
    for (action, part) in kept {
        let found = packed_verdict(action);
        assert_eq!(found, Some(("E1174".to_owned(), part.to_owned())), "{action}");
    }
}

/// A call observes and borrows such a part for as long as it runs. The struct itself, a part of
/// single bytes and a part that is one word have what a view needs.
///
/// REQ-VIEW-0120
#[test]
fn a_packed_struct_and_its_bytes_and_words_are_viewed() {
    let accepted = [
        "println(int: sum(p: abs u.p));",
        "println(int: sum(p: abs u.r[i]));",
        "raise(p: ins lent.p);",
        "erg own = copy(value: abs u.w);",
        "abs v = ref h.u; println(int: v.p.x);",
        "abs v = ref u.b; println(int: v.a);",
        "abs v = ref u.b.b;",
        "abs v = ref u.n; println(int: v);",
        "abs v = ref u.p.x; println(int: v);",
        "abs v = ref u.s;",
    ];
    for action in accepted {
        assert_eq!(packed_verdict(action), None, "{action}");
    }
}
