//! Moves are tracked per field path (ADR-0016, ADR-0046 2.2): moving one field
//! of an owner leaves its other fields usable, while the owner as a whole is
//! partially moved and cannot be used, moved or moved from again.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{CleanupAction, OwnershipState, SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Cfg { erg a: Buffer, erg b: Buffer, } \
struct Inner { erg a: Buffer, erg b: Buffer, } struct Outer { erg inner: Inner, erg z: Buffer, } \
verb sink(dat x: Buffer) { drop(x); } verb take(dat x: Cfg) { drop(x); } \
verb take_inner(dat x: Inner) { drop(x); } verb length(abs x: Buffer) -> Int { return 1; } \
verb length_cfg(abs x: Cfg) -> Int { return 1; } ";

fn analyze_body(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let source = format!("{PRELUDE}{body}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

const CFG: &str = "erg c: Cfg = Cfg { a: Buffer[1], b: Buffer[1], }; ";
const OUTER: &str =
    "erg c: Outer = Outer { inner: Inner { a: Buffer[1], b: Buffer[1], }, z: Buffer[1], }; ";

/// REQ-OWN-0022
#[test]
fn accepts_moving_disjoint_fields_of_one_owner() {
    for (label, body) in [
        ("two fields", format!("verb main() {{ {CFG} sink(x: dat c.a); sink(x: dat c.b); }}")),
        ("reverse order", format!("verb main() {{ {CFG} sink(x: dat c.b); sink(x: dat c.a); }}")),
        (
            "dat parameter owner",
            "verb f(dat c: Cfg) { sink(x: dat c.a); sink(x: dat c.b); }".to_owned(),
        ),
        (
            "nested siblings",
            format!(
                "verb main() {{ {OUTER} sink(x: dat c.inner.a); sink(x: dat c.inner.b); sink(x: dat c.z); }}"
            ),
        ),
        (
            "view of a field that stayed",
            format!("verb main() {{ {CFG} sink(x: dat c.a); erg n: Int = length(x: abs c.b); }}"),
        ),
    ] {
        analyze_body(&body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-OWN-0022
#[test]
fn keeps_the_owner_partially_moved_with_the_exact_paths() {
    let model = analyze_body(&format!(
        "verb main() {{ {CFG} sink(x: dat c.a); }} verb nested() {{ {OUTER} sink(x: dat c.inner.a); sink(x: dat c.z); }}"
    ))
    .expect("accepted");
    let owners: Vec<_> = model
        .bindings
        .iter()
        .filter(|binding| binding.name == "c")
        .map(|binding| binding.ownership.clone())
        .collect();
    assert_eq!(owners[0], OwnershipState::PartiallyMoved { fields: vec!["a".to_owned()] });
    assert_eq!(
        owners[1],
        OwnershipState::PartiallyMoved { fields: vec!["inner.a".to_owned(), "z".to_owned()] }
    );
}

#[test]
fn rejects_whole_use_and_repeated_moves_after_a_partial_move() {
    for (label, tail) in [
        ("same field twice", "sink(x: dat c.a);"),
        ("read the moved field", "erg n: Int = length(x: abs c.a);"),
        ("move the whole owner", "take(x: dat c);"),
        ("view the whole owner", "erg n: Int = length_cfg(x: abs c);"),
    ] {
        let error = analyze_body(&format!("verb main() {{ {CFG} sink(x: dat c.a); {tail} }}"))
            .expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::UseAfterMove { name } if name == "c"),
            "{label}: {error:?}"
        );
    }
}

/// REQ-OWN-0009
#[test]
fn rejects_overlapping_nested_paths() {
    for (label, first, second) in [
        ("parent after child", "sink(x: dat c.inner.a);", "take_inner(x: dat c.inner);"),
        ("child after parent", "take_inner(x: dat c.inner);", "sink(x: dat c.inner.a);"),
        ("same child twice", "sink(x: dat c.inner.a);", "sink(x: dat c.inner.a);"),
    ] {
        let error =
            analyze_body(&format!("verb main() {{ {OUTER} {first} {second} }}")).expect_err(label);
        assert!(matches!(&error, SemanticErrorKind::UseAfterMove { name } if name == "c"));
    }
}

/// REQ-CLEAN-0001, REQ-CLEAN-0019
#[test]
fn drops_a_partially_moved_owner_with_its_remaining_fields_only() {
    let model = analyze_body(&format!("verb main() {{ {CFG} sink(x: dat c.a); drop(c); }}"))
        .expect("dropping the rest of a partially moved owner is valid");
    let main_drop = model.explicit_drops.last().expect("an explicit drop");
    assert_eq!(main_drop.moved_fields, vec!["a".to_owned()]);
    assert!(model.cleanup_plans.iter().all(|plan| {
        plan.actions.iter().all(|action| {
            !matches!(action, CleanupAction::DropBinding { binding_index }
                if *binding_index == main_drop.binding_index)
        })
    }));
    let error =
        analyze_body(&format!("verb main() {{ {CFG} sink(x: dat c.a); drop(c); drop(c); }}"))
            .expect_err("a dropped owner cannot be dropped again");
    assert!(matches!(error, SemanticErrorKind::DoubleDrop { .. }));
}

/// REQ-OWN-0027
#[test]
fn rejects_a_join_of_branches_that_leave_different_field_paths_moved() {
    for (label, owner, branches, found) in [
        (
            "if, a different field in each branch",
            CFG,
            "if flag { sink(x: dat c.a); } else { sink(x: dat c.b); }",
            "partly moved",
        ),
        ("if, a field in one branch only", CFG, "if flag { sink(x: dat c.a); }", "still owned"),
        (
            "case, a field in one arm only",
            CFG,
            "case flag { true => { sink(x: dat c.a); }, false => {}, };",
            "still owned",
        ),
        (
            "if, a nested field in one branch and its sibling in the other",
            OUTER,
            "if flag { sink(x: dat c.inner.a); } else { sink(x: dat c.inner.b); }",
            "partly moved",
        ),
    ] {
        let error = analyze_body(&format!("verb main(erg flag: Bool) {{ {owner} {branches} }}"))
            .expect_err(label);
        assert!(
            matches!(&error, SemanticErrorKind::BranchStateMismatch { name, expected, found: other, .. }
                if name == "c" && expected == "partly moved" && other == found),
            "{label}: {error:?}"
        );
    }
}

/// REQ-OWN-0027
#[test]
fn joins_branches_that_move_the_same_field_path() {
    let model = analyze_body(&format!(
        "verb main(erg flag: Bool) {{ {CFG} \
         if flag {{ sink(x: dat c.a); }} else {{ sink(x: dat c.a); }} }}"
    ))
    .expect("branches that agree on the moved path join");
    let owner = model.bindings.iter().find(|binding| binding.name == "c").expect("owner");
    assert_eq!(owner.ownership, OwnershipState::PartiallyMoved { fields: vec!["a".to_owned()] });
    analyze_body(&format!(
        "verb main(erg flag: Bool) {{ {CFG} \
         if flag {{ sink(x: dat c.a); }} else {{ sink(x: dat c.a); }} sink(x: dat c.b); }}"
    ))
    .expect("the field that no branch moved stays usable after the join");
}

/// A field that a partly moved owner still holds can be observed, by a binding, by a holder and
/// as the source of a view that a verb returns, and the owner is frozen meanwhile.
///
/// REQ-VIEW-0101
#[test]
fn a_field_that_stays_can_be_viewed() {
    let verbs = "struct Seen { abs b: Buffer, n: Int, } \
verb whole(abs x: Inner) -> abs Inner { return x; } ";
    let run = |body: &str| {
        analyze_body(&format!(
            "{verbs} verb run(dat o: Outer) {{ sink(x: dat o.inner.a); {body} }} verb main() {{ }}"
        ))
    };
    for body in [
        "abs v = ref o.inner.b; length(x: abs v);",
        "abs v = ref o.z; length(x: abs v);",
        "erg s = Seen { b: o.inner.b, n: 1, }; length(x: abs s.b);",
    ] {
        run(body).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
    let left = run("abs v = ref o.inner.a;").expect_err("the field left");
    assert!(matches!(left, SemanticErrorKind::UseAfterMove { .. }), "{left:?}");
    let around = run("abs v = ref o.inner;").expect_err("a part of it left");
    assert!(matches!(around, SemanticErrorKind::UseAfterMove { .. }), "{around:?}");
    let frozen = run("abs v = ref o.z; sink(x: dat o.inner.b); length(x: abs v);");
    let frozen = frozen.expect_err("the owner is frozen");
    assert!(matches!(frozen, SemanticErrorKind::FieldBorrowConflict { .. }), "{frozen:?}");
}
