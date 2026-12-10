//! The result of a verb declared `-> abs` is a view of its `abs` parameter, never an owner
//! (ADR-0021): it is held only by an `abs` binding, and it is never dropped, stored in an owner,
//! handed over, lent or returned as an owned value (bug #199). An owner is never initialized
//! from a `ref` borrow of another value either (bug #200).

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{CleanupAction, SemanticErrorKind, analyze};

use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Owned { erg b: Buffer, } struct Pair { erg data: Buffer, } \
verb sub(abs input: Buffer) -> abs Buffer { return input; } \
verb same(abs pair: Pair) -> abs Pair { return pair; } \
role Viewer { verb head(abs self: Self) -> abs Buffer; } \
perform Viewer for Pair { verb head(abs self: Pair) -> abs Buffer { return self.data; } } \
verb eat(dat b: Buffer) {} verb fill(ins b: Buffer) {} ";

/// A program whose `main` owns `buffer` and `pair` and runs `body`, where `VIEW` in `body`
/// stands for the `abs` result of `sub` on `buffer`.
fn in_main(body: &str) -> String {
    let body = body.replace("VIEW", "sub(input: abs buffer)");
    format!(
        "{PRELUDE}verb main() {{ erg buffer = Buffer[4]; \
         erg pair = Pair {{ data: Buffer[2], }}; {body} }}"
    )
}

fn assert_each(cases: &[(&str, &str)]) {
    for (body, expected) in cases {
        assert_outcome(body, &in_main(body), expected);
    }
}

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let source = in_main(body);
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("the program should parse");
    analyze(&program).map_err(|error| error.kind)
}

/// REQ-VIEW-0059, REQ-OWN-0055, BUG-0199
#[test]
fn an_erg_binding_of_an_abs_result_is_rejected() {
    assert_each(&[
        ("erg view = VIEW; drop(view);", "E1019"),
        ("erg view: Buffer = VIEW; println(int: view[0]);", "E1019"),
        ("erg view = ref VIEW; println(int: view[0]);", "E1019"),
        ("erg copy = same(pair: abs pair); drop(copy);", "E1019"),
        ("erg first = head(self: abs pair); drop(first);", "E1019"),
    ]);
}

/// REQ-VIEW-0059, REQ-CLEAN-0063, BUG-0199
#[test]
fn an_abs_result_is_never_dropped() {
    assert_each(&[
        ("drop(VIEW);", "E1008"),
        ("drop(head(self: abs pair));", "E1008"),
        ("abs view = ref VIEW; drop(view);", "E1008"),
    ]);
}

/// REQ-VIEW-0059, REQ-CLEAN-0063, BUG-0199
#[test]
fn an_abs_result_read_in_place_plans_no_release() {
    for body in ["println(int: VIEW[0]);", "VIEW;", "println(int: head(self: abs pair)[0]);"] {
        let model = analyze_main(body).expect("reading a view in place is accepted");
        assert!(
            model.temporary_releases.is_empty(),
            "{body}: a view is not released: {:?}",
            model.temporary_releases
        );
    }
}

/// REQ-VIEW-0059, REQ-OWN-0055, BUG-0199
#[test]
fn an_abs_result_is_not_stored_as_an_owner() {
    assert_each(&[
        ("erg other = Buffer[1]; other = VIEW; drop(other);", "E1019"),
        ("erg held = Owned { b: VIEW, }; drop(held);", "E1019"),
        ("erg held = Owned { b: Buffer[1], }; held.b = VIEW; drop(held);", "E1019"),
        ("erg maybe = Option[Buffer].Some(VIEW); drop(maybe);", "E1019"),
    ]);
}

/// REQ-VIEW-0059, REQ-VIEW-0067, REQ-VIEW-0068, BUG-0199
#[test]
fn an_abs_result_is_neither_handed_over_nor_lent() {
    assert_each(&[
        ("erg view = VIEW; eat(b: dat view);", "E1019"),
        ("erg view = VIEW; fill(b: ins view);", "E1019"),
        ("eat(b: dat VIEW);", "E1010"),
        ("fill(b: ins VIEW);", "E1016"),
    ]);
}

/// REQ-VIEW-0059, REQ-DIAG-0005, BUG-0199
#[test]
fn a_role_method_result_handed_over_is_named_as_an_abs_result() {
    match analyze_main("eat(b: dat head(self: abs pair));") {
        Err(SemanticErrorKind::InvalidDatArgument { name }) => {
            assert_eq!(name, "abs result of head");
        }
        other => panic!("expected an invalid dat argument, found {other:?}"),
    }
}

/// REQ-VIEW-0069, BUG-0199
#[test]
fn the_source_of_an_abs_result_stays_frozen() {
    assert_each(&[
        ("erg view = VIEW; drop(buffer); println(int: view[0]);", "E1019"),
        ("abs view = ref VIEW; drop(buffer); println(int: view[0]);", "E1009"),
        ("abs view = ref VIEW; println(int: view[0]);", "accepted"),
    ]);
}

/// REQ-VIEW-0059, REQ-OWN-0055, BUG-0199
#[test]
fn an_abs_result_is_not_returned_as_an_owned_value() {
    for (label, declaration, expected) in [
        (
            "plain verb",
            "verb f(abs input: Buffer) -> Buffer { return sub(input: abs input); }",
            "E1018",
        ),
        (
            "role method",
            "verb f(abs pair: Pair) -> Buffer { return head(self: abs pair); }",
            "E1018",
        ),
        (
            "through ref",
            "verb f(abs input: Buffer) -> Buffer { return ref sub(input: abs input); }",
            "E1018",
        ),
        (
            "as abs",
            "verb f(abs input: Buffer) -> abs Buffer { return sub(input: abs input); }",
            "accepted",
        ),
    ] {
        let source = format!("{PRELUDE}{declaration} verb main() {{ }}");
        assert_outcome(label, &source, expected);
    }
}

/// REQ-OWN-0005, REQ-VIEW-0002, BUG-0200
#[test]
fn an_owner_is_not_initialized_from_a_borrow() {
    assert_each(&[
        ("erg view = ref buffer; drop(view);", "E1019"),
        ("erg view = ref buffer; println(int: view[0]);", "E1019"),
        ("erg view: Buffer = ref buffer; drop(view);", "E1019"),
        ("erg other = Buffer[1]; other = ref buffer; drop(other);", "E1019"),
        ("erg held = Owned { b: ref buffer, }; drop(held);", "E1019"),
        ("erg count = 1; erg other = ref count; println(int: other);", "E1019"),
        ("abs view = ref buffer; println(int: view[0]);", "accepted"),
    ]);
}

/// A view derived from a view in the caller borrows the same root owner, and the exit list of
/// the scope ends both borrows and releases the owner once; neither view is released.
///
/// REQ-CLEAN-0064
#[test]
fn a_view_derived_from_a_view_ends_without_a_second_owned_drop() {
    let model = analyze_main(
        "abs outer = ref VIEW; abs inner = ref sub(input: abs outer); println(int: inner[0]);",
    )
    .expect("a view of a view is accepted");
    let index = |name: &str| model.bindings.iter().position(|binding| binding.name == name);
    let (buffer, outer, inner) = (index("buffer"), index("outer"), index("inner"));
    assert!(outer.is_some() && inner.is_some(), "{:?}", model.bindings);
    assert_eq!(model.borrows.len(), 2, "{:?}", model.borrows);
    assert!(model.borrows.iter().all(|borrow| borrow.owner == "buffer"), "{:?}", model.borrows);
    let actions = || model.cleanup_plans.iter().flat_map(|scope| &scope.actions);
    let owned = |action: &CleanupAction| match action {
        CleanupAction::DropBinding { binding_index }
        | CleanupAction::DropRemainingFields { binding_index, .. }
        | CleanupAction::ReleaseHeldValue { binding_index } => Some(*binding_index),
        _ => None,
    };
    let released = actions().filter_map(owned).collect::<Vec<_>>();
    assert_eq!(released.iter().filter(|index| Some(**index) == buffer).count(), 1, "{released:?}");
    assert!(
        released.iter().all(|index| Some(*index) != outer && Some(*index) != inner),
        "{released:?}"
    );
    for borrow in &model.borrows {
        let ended = actions().filter(|action| {
            matches!(action, CleanupAction::EndBorrow { borrow_id } if *borrow_id == borrow.id)
        });
        assert_eq!(ended.count(), 1, "borrow {} ends once", borrow.id);
    }
}
