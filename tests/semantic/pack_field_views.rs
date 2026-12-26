//! Views of the array fields of a pack (ADR-0042): one whose elements lie as those of an array is
//! observed as any place, one whose elements are bits only by a call, for as long as it runs.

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
    layout: &str,
    (number, first): (&str, usize),
    form: (&str, &str),
) -> Option<(String, String)> {
    let width: usize = number[1..].parse().expect("a width");
    let array = format!("Array[{number}, 2]");
    let filled = |text: &str| text.replace("Items", &array);
    let end = first + 2 * width;
    let source = format!(
        "pack Q {{ erg storage: Array[u8, 40]; layout {layout}; fields {{ erg low: u{first} at 0; \
         erg part: {array} at {first}; erg rest: Array[u1, {}] at {end}; }} }} {} \
         verb go(abs q: Q) {{ {} }} verb main() {{ }} \
         verb see(abs o: Option[abs {array}]) {{ }}",
        320 - end,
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
/// and of 16 bytes that no machine has to reach where they lie.
///
/// GitHub issue #344.
/// REQ-VIEW-0120
#[test]
fn no_view_of_the_bits_of_a_pack_is_kept() {
    let bits = [
        ("little", ("u31", 32)),
        ("little", ("u8", 5)),
        ("big", ("u32", 32)),
        ("little", ("u128", 32)),
    ];
    for form in KEPT {
        for (layout, part) in bits {
            let found = verdict(layout, part, *form);
            let (code, place) = found.unwrap_or_else(|| panic!("{layout} {part:?}: {form:?}"));
            assert_eq!(code, "E1174", "{layout} {part:?}: {form:?}");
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
    let places = [("little", ("u32", 32)), ("little", ("u32", 40)), ("big", ("u8", 32))];
    for form in KEPT {
        for (layout, part) in places {
            assert_eq!(verdict(layout, part, *form), None, "{layout} {part:?}: {form:?}");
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
        let (code, _) = verdict("little", ("u8", 5), form).expect("a kept view of bits");
        assert_eq!(code, "E1174", "{form:?}");
        assert_eq!(verdict("little", ("u32", 32), form), None, "{form:?}");
    }
}
