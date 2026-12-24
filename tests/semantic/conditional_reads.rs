//! A read of a conditional value belongs to its arms (ADR-0133): what the read
//! does to an owner that an arm names is checked in that arm.

use crate::explicit_receiver_parity::assert_outcome;

/// `body` in a verb that owns `p` and `q` and only observes `a` and `b`.
fn in_verb(body: &str) -> String {
    format!(
        "struct Row {{ count: Int, erg t: Buffer, }} \
         role Weigh {{ verb weigh(abs self: Self) -> Int; verb wrap(dat self: Self) -> Int; }} \
         perform Weigh for Row {{ verb weigh(abs self: Row) -> Int {{ return self.count; }} \
         verb wrap(dat self: Row) -> Int {{ return self.count; }} }} \
         verb row(erg n: Int) -> Row {{ return Row {{ count: n, t: Buffer[n], }}; }} \
         verb run(abs a: Row, abs b: Row, erg k: Int) -> Int {{ \
         erg p = row(n: 1); erg q = row(n: 2); {body} return p.count + q.count; }}"
    )
}

/// REQ-CG-0036
#[test]
fn a_read_of_a_conditional_is_checked_in_the_arm_that_it_belongs_to() {
    for (body, expected) in [
        ("erg n = (case k { 1 => p, _ => q, }).count;", "accepted"),
        ("erg n = (case k { 1 => a, _ => b, }).count;", "accepted"),
        ("erg n = 1 + (if k == 1 { p } else { row(n: 3) }).count;", "accepted"),
        ("erg t = (if k == 1 { row(n: 3) } else { row(n: 4) }).t;", "accepted"),
        // A field that is taken leaves the owner that only one arm names.
        ("erg t = (case k { 1 => p, _ => q, }).t;", "E1061"),
        ("erg t = (if k == 1 { p } else { row(n: 3) }).t;", "E1061"),
        // A conditional is no participant that a role is written for, whatever its arms name.
        ("erg n = weigh(self: abs (if k == 1 { p } else { q }));", "E1016"),
        ("erg n = wrap(self: dat (if k == 1 { p } else { q }));", "E1010"),
        ("abs c = ref if k == 1 { p } else { q }; erg n = weigh(self: abs c);", "accepted"),
        // What the verb only observes holds its field.
        ("erg t = (case k { 1 => a, _ => b, }).t;", "E1010"),
        ("erg t = (if k == 1 { a } else { row(n: 3) }).t;", "E1010"),
    ] {
        assert_outcome(body, &in_verb(body), expected);
    }
}

/// A part of a `case` whose arms are blocks is read as a part of the `case` whose arms are the
/// expressions that end the blocks: the two spellings have one verdict, at every depth.
///
/// REQ-CG-0036, REQ-TYPE-0060
#[test]
fn a_read_belongs_to_the_value_that_ends_a_block_arm() {
    let q_or = |arm: &str, rest: &str| format!("(case k {{ 1 => {arm}, _ => {rest}, }})");
    let spellings = [
        ("p", vec!["{ p; }", "{ if k == 1 { p; } else { q; } }"]),
        ("a", vec!["{ a; }", "{ case k { 1 => { a; }, _ => { b; }, }; }"]),
        ("row(n: 3)", vec!["{ row(n: 3); }", "{ erg made = row(n: 3); made; }"]),
        ("case k { 1 => p, _ => q, }", vec!["case k { 1 => { p; }, _ => { q; }, }"]),
        (
            "if k == 1 { p } else { q }",
            vec!["if k == 1 { case k { 1 => { p; }, _ => q, } } else { q }"],
        ),
    ];
    for (bare, blocks) in spellings {
        for (read, use_of) in [
            ("count", "erg n: Int = READ;"),
            ("count", "erg n = 1 + READ;"),
            ("count", "erg n = 0; n = READ; if READ > 1 { n = 2; }"),
            ("t", "erg t = READ;"),
            ("t", "abs t = ref READ;"),
        ] {
            let with = |arm: &str, rest: &str| {
                in_verb(&use_of.replace("READ", &format!("{}.{read}", q_or(arm, rest))))
            };
            let expected = crate::explicit_receiver_parity::outcome(&with(bare, "q"));
            for block in &blocks {
                let label = format!("{use_of} of {block}.{read}");
                assert_outcome(&label, &with(block, "{ q; }"), &expected);
            }
        }
    }
    let observed = "erg n = (case k { 1 => { p; }, _ => { q; }, }).count;";
    assert_outcome(observed, &in_verb(observed), "accepted");
    let taken = "erg t = (case k { 1 => { p; }, _ => { q; }, }).t;";
    assert_outcome(taken, &in_verb(taken), "E1061");
}

/// An index that acts is written once, so the value is chosen before it, and the arms leave what
/// it changes in one state: an arm that still holds what the other released releases it where
/// it ends, before its value.
/// REQ-CG-0044, REQ-CG-0036, REQ-OWN-0111
#[test]
fn a_value_is_chosen_before_an_index_that_acts() {
    let arrays = "erg m = Array[Int, 2](); erg n = Array[Int, 2]();";
    let index = "if k < 5 { p = row(n: 4); 1 } else { p = row(n: 5); 0 }";
    for (chosen, expected) in [
        ("if k == 1 { drop(p); m } else { n }", "accepted"),
        ("if k == 1 { drop(p); m } else { drop(p); n }", "accepted"),
        ("if k == 1 { m } else { n }", "accepted"),
    ] {
        let body = format!("{arrays} erg read = ({chosen})[{index}];");
        assert_outcome(&body, &in_verb(&body), expected);
    }
}

/// A field and a payload take the owner that they name where they are written, whatever a later
/// part does to it and whether that part has a `?`.
///
/// REQ-OWN-0094
#[test]
fn a_literal_takes_what_it_names_where_it_is_written() {
    let source = |body: &str| {
        format!(
            "struct Row {{ erg t: Buffer, }} struct Pair {{ erg row: Row, n: Int, }} \
             enum Cell {{ Both(Row, Int), }} \
             verb tried(abs r: Row) -> Result[Int, Int] {{ return Ok(1); }} \
             verb told(abs r: Row) -> Int {{ return 1; }} \
             verb run() -> Result[Int, Int] {{ erg p = Row {{ t: Buffer[1], }}; {body} return Ok(1); }} \
             verb main() {{}}"
        )
    };
    for later in ["told(r: abs p)", "tried(r: abs p)?"] {
        for literal in
            ["Pair { row: p, n: LATER, }", "Cell.Both(p, LATER)", "Pair { row: p, n: 1 + LATER, }"]
        {
            let literal = literal.replace("LATER", later);
            let body = format!("erg made = {literal}; drop(made);");
            assert_outcome(&body, &source(&body), "E1005");
        }
        let before = format!("erg made = Pair {{ n: {later}, row: p, }}; drop(made);");
        assert_outcome(&before, &source(&before), "accepted");
    }
}
