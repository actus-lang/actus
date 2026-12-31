//! Unit tests of the agreement of the records with the forms of the nodes
//! (REQ-CG-0054), on tables built by hand: a node whose value is taken hands
//! over a value, and a view, a cast, a comparison, a `!` and the arms of a
//! conditional have the record their form requires.

use crate::ast::Holding::{Lent, Observed};
use crate::ast::{Expr, Node, Owner, Place, Program, Stmt};

use super::NodeYield::Nothing;
use super::tests::{
    ExpressionForm, disagreement, expression, fault, held, integer, named, no_fault, node, nodes,
    owned, owner, parameter, parsed, program, records,
};
use super::{Agreement, NodeYield, TypeFaultKind};

const LEAVES: NodeYield = NodeYield::Leaves { named: None };

const VALUES: &str = "verb quiet() { } \
    verb main(abs flag: Bool, ins totals: Array[Int, 2]) -> Int { \
        quiet(); \
        erg total: Int = 1 + 2; \
        totals[3] = 4; \
        erg bound: Int = case total { 5 if flag => 6, _ => 7, }; \
        if flag { return bound; } \
        return 0; \
    }";

/// REQ-CG-0051, REQ-CG-0054
#[test]
fn a_node_that_hands_over_nothing_where_a_value_is_taken_is_reported() {
    let program = program(VALUES);
    let main = owner(&program, "main");
    let (flag, totals) = (parameter(&program, "flag"), parameter(&program, "totals"));
    let special = |node: Node<'_>| match node {
        Node::Expression(Expr::Call { .. }) => Some(Nothing),
        Node::Place(Place::Binding { .. }) => Some(totals),
        node if named(node, "flag") => Some(flag),
        _ => None,
    };
    assert_eq!(records(&main, special, &[]).faults(&program), no_fault());

    let flags = nodes(&main, |node| named(node, "flag"));
    let (guard, condition) = (flags[0], flags[1]);
    let operands = [
        integer(&main, "2"),
        expression(&main, |found| matches!(found, Expr::Binary { .. })),
        integer(&main, "3"),
        integer(&main, "4"),
        node(&main, |node| named(node, "total")),
        guard,
        condition,
        node(&main, |node| named(node, "bound")),
    ];
    for operand in operands {
        let types = records(&main, special, &[(operand, Some(Nothing))]);
        let expected = [fault(&main, operand, TypeFaultKind::ValueExpected)];
        assert_eq!(types.faults(&program), expected);
    }
}

/// An argument of a constructor is a value that the constructor takes; a slot that holds nothing
/// has no argument, so no argument hands over nothing.
/// REQ-CG-0054, REQ-TYPE-0057
#[test]
fn an_argument_of_a_constructor_that_hands_over_nothing_is_reported() {
    let program = program(
        "enum Held { Full(Int), Empty, } \
         verb main() -> Int { erg held: Held = Held.Full(8); return 0; }",
    );
    let main = owner(&program, "main");
    let special = |_: Node<'_>| None;
    assert_eq!(records(&main, special, &[]).faults(&program), no_fault());

    let argument = integer(&main, "8");
    let types = records(&main, special, &[(argument, Some(Nothing))]);
    let expected = [fault(&main, argument, TypeFaultKind::ValueExpected)];
    assert_eq!(types.faults(&program), expected);
}

const FORMS: &str = "verb main(abs count: Int, abs flag: Bool) -> Bool { \
        abs seen: Int = ref count; \
        erg small: u8 = seen as u8; \
        erg below: Bool = count < 3; \
        return !flag; \
    }";

/// What the nodes of `FORMS` hand over that is no `Int`.
fn forms_records(node: Node<'_>) -> Option<NodeYield> {
    match node {
        Node::Statement(Stmt::OwnerDecl { name, .. }) if name == "small" => Some(owned("u8")),
        Node::Expression(Expr::Cast { .. }) => Some(owned("u8")),
        Node::Statement(Stmt::OwnerDecl { name, .. }) if name == "below" => Some(owned("Bool")),
        Node::Expression(Expr::Binary { .. } | Expr::Unary { .. }) => Some(owned("Bool")),
        node if named(node, "flag") => Some(owned("Bool")),
        _ => None,
    }
}

/// REQ-CG-0050, REQ-CG-0052, REQ-CG-0054
#[test]
fn a_record_that_the_form_of_its_node_does_not_allow_is_reported() {
    let program = program(FORMS);
    let main = owner(&program, "main");
    assert_eq!(records(&main, forms_records, &[]).faults(&program), no_fault());

    let (int, boolean, byte) = (owned("Int"), owned("Bool"), owned("u8"));
    let inner = |recorded| disagreement(Agreement::Inner, recorded, int);
    let forms: [(ExpressionForm, NodeYield, TypeFaultKind); 4] = [
        (|found| matches!(found, Expr::Borrow { .. }), LEAVES, inner(LEAVES)),
        (
            |found| matches!(found, Expr::Cast { .. }),
            int,
            disagreement(Agreement::CastTarget, int, byte),
        ),
        (
            |found| matches!(found, Expr::Binary { .. }),
            int,
            disagreement(Agreement::Bool, int, boolean),
        ),
        (
            |found| matches!(found, Expr::Unary { .. }),
            byte,
            disagreement(Agreement::Bool, byte, boolean),
        ),
    ];
    for (form, recorded, kind) in forms {
        let changed = expression(&main, form);
        let types = records(&main, forms_records, &[(changed, Some(recorded))]);
        assert_eq!(types.faults(&program), [fault(&main, changed, kind)]);
    }
}

/// A cast, a comparison and a `!` make a value, so it is owned, and a view has the record of
/// the expression inside it: the place says that it only observes, and the record does not say
/// it again. A record of the right type that is held another way is a fault.
///
/// REQ-CG-0052, REQ-CG-0054
#[test]
fn a_record_of_the_required_type_that_is_held_another_way_is_reported() {
    let program = program(FORMS);
    let main = owner(&program, "main");
    let forms: [(ExpressionForm, Agreement, NodeYield, NodeYield); 4] = [
        (
            |found| matches!(found, Expr::Borrow { .. }),
            Agreement::Inner,
            held("Int", Observed),
            owned("Int"),
        ),
        (
            |found| matches!(found, Expr::Cast { .. }),
            Agreement::CastTarget,
            held("u8", Observed),
            owned("u8"),
        ),
        (
            |found| matches!(found, Expr::Binary { .. }),
            Agreement::Bool,
            held("Bool", Lent),
            owned("Bool"),
        ),
        (
            |found| matches!(found, Expr::Unary { .. }),
            Agreement::Bool,
            held("Bool", Observed),
            owned("Bool"),
        ),
    ];
    for (form, with, recorded, required) in forms {
        let changed = expression(&main, form);
        let types = records(&main, forms_records, &[(changed, Some(recorded))]);
        let kind = disagreement(with, recorded, required);
        assert_eq!(types.faults(&program), [fault(&main, changed, kind)]);
    }
}

/// REQ-CG-0049, REQ-CG-0051, REQ-CG-0054
#[test]
fn a_cast_and_a_comparison_that_control_leaves_agree_and_a_cast_to_no_type_does_not() {
    let program = program(FORMS);
    let main = owner(&program, "main");
    let forms: [ExpressionForm; 2] =
        [|found| matches!(found, Expr::Cast { .. }), |found| matches!(found, Expr::Binary { .. })];
    for form in forms {
        let left = expression(&main, form);
        let types = records(&main, forms_records, &[(left, Some(LEAVES))]);
        assert_eq!(types.faults(&program), no_fault());
    }

    let unresolved = parsed(FORMS, false);
    let main = owner(&unresolved, "main");
    let cast = expression(&main, |found| matches!(found, Expr::Cast { .. }));
    let with = Agreement::CastTarget;
    let kind = TypeFaultKind::Disagreement { with, recorded: owned("u8"), required: None };
    let faults = records(&main, forms_records, &[]).faults(&unresolved);
    assert_eq!(faults, [fault(&main, cast, kind)]);
}

const ARMS: &str = "enum Shape { Dot, Line(Int), } \
    verb main(abs flag: Bool, abs shape: Shape) -> Int { \
        erg picked: Int = if flag { 1 } else if flag { 2 } else { return 3; }; \
        erg width: Int = case shape { Shape.Dot => 4, Shape.Line(length) => { length; } }; \
        case shape { Shape.Dot => 5, Shape.Line(length) => 6, }; \
        return picked + width; \
    }";

/// What the nodes of `ARMS` hand over that is no `Int`.
fn arms_records(program: &Program, main: &Owner<'_>) -> impl Fn(Node<'_>) -> Option<NodeYield> {
    let (flag, shape) = (parameter(program, "flag"), parameter(program, "shape"));
    let dropped = nodes(main, |node| matches!(node, Node::Expression(Expr::Case { .. })))[1];
    move |node| match node {
        node if named(node, "flag") => Some(flag),
        node if named(node, "shape") => Some(shape),
        // No place receives the value of the `case` that is a statement.
        Node::Expression(found) if found.id() == dropped => Some(Nothing),
        _ => None,
    }
}

/// REQ-CG-0050, REQ-CG-0051, REQ-CG-0054
#[test]
fn the_value_of_an_arm_that_stays_is_the_value_of_its_conditional() {
    let program = program(ARMS);
    let main = owner(&program, "main");
    let ifs = nodes(&main, |node| matches!(node, Node::Expression(Expr::If { .. })));
    let nested = ifs[1];
    let special = arms_records(&program, &main);
    assert_eq!(records(&main, &special, &[]).faults(&program), no_fault());

    let arms = [
        (integer(&main, "1"), owned("Bool")),
        (nested, Nothing),
        (integer(&main, "4"), Nothing),
        (node(&main, |node| named(node, "length")), owned("Bool")),
    ];
    for (arm, recorded) in arms {
        let types = records(&main, &special, &[(arm, Some(recorded))]);
        let kind = disagreement(Agreement::Conditional, recorded, owned("Int"));
        assert_eq!(types.faults(&program), [fault(&main, arm, kind)]);
    }
    // An arm that leaves, the value returned in an arm, and an arm of a
    // conditional whose value no place receives are not compared.
    let apart = [
        (integer(&main, "1"), LEAVES),
        (integer(&main, "3"), owned("Bool")),
        (integer(&main, "5"), owned("Bool")),
    ];
    for (arm, recorded) in apart {
        let types = records(&main, &special, &[(arm, Some(recorded))]);
        assert_eq!(types.faults(&program), no_fault());
    }
}

/// An `if` or a `case` that hands over a value is one participant for the place that receives
/// it, so an arm holds its value the way the conditional does.
///
/// REQ-CG-0052, REQ-CG-0054
#[test]
fn an_arm_that_holds_its_value_another_way_than_its_conditional_is_reported() {
    let program = program(ARMS);
    let main = owner(&program, "main");
    let special = arms_records(&program, &main);
    let arms =
        [integer(&main, "1"), integer(&main, "4"), node(&main, |node| named(node, "length"))];
    for arm in arms {
        let recorded = held("Int", Observed);
        let types = records(&main, &special, &[(arm, Some(recorded))]);
        let kind = disagreement(Agreement::Conditional, recorded, owned("Int"));
        assert_eq!(types.faults(&program), [fault(&main, arm, kind)]);
    }
}

/// A conditional only observes when one of its arms does, and not when each arm makes an owner.
///
/// REQ-CG-0054, REQ-CG-0085
#[test]
fn a_conditional_is_held_as_its_arms_say_together() {
    let program = program(ARMS);
    let main = owner(&program, "main");
    let special = arms_records(&program, &main);
    let ifs = nodes(&main, |node| matches!(node, Node::Expression(Expr::If { .. })));
    let (choice, nested, arm) = (ifs[0], ifs[1], integer(&main, "1"));
    let (seen, made) = (held("Int", Observed), owned("Int"));
    let beside = records(&main, &special, &[(choice, Some(seen)), (arm, Some(seen))]);
    assert_eq!(beside.faults(&program), no_fault());

    let alone = records(&main, &special, &[(choice, Some(seen))]);
    let kind = || disagreement(Agreement::Conditional, made, seen);
    let expected = [fault(&main, arm, kind()), fault(&main, nested, kind())];
    assert_eq!(alone.faults(&program), expected);
}

const QUIET: &str = "verb quiet() { } ";
const ENDS_AT_ITS_BODY: &str = "verb leave(abs flag: Bool) { \
        case flag { true => { quiet(); }, false => { quiet(); }, }; \
    }";
const RETURNS_A_VALUE: &str =
    "verb pick(abs flag: Bool) -> Int { return case flag { true => 1, false => 2, }; }";

/// A `return` names the value that it hands to the caller, so it takes the value of the `case`
/// that it names: a record that says the `case` hands over nothing is a fault. The `case`
/// that is a statement of a verb that returns nothing hands over nothing, and that is no fault.
///
/// REQ-CG-0054, REQ-OWN-0108
#[test]
fn a_return_takes_the_value_that_it_names() {
    let special = |node: Node<'_>| match node {
        Node::Expression(Expr::Call { .. }) => Some(Nothing),
        node if named(node, "flag") => Some(owned("Bool")),
        _ => None,
    };
    let is_case = |found: &Expr| matches!(found, Expr::Case { .. });

    let leaving = program(&format!("{QUIET}{ENDS_AT_ITS_BODY}"));
    let leave = owner(&leaving, "leave");
    let statement = expression(&leave, is_case);
    let types = records(&leave, special, &[(statement, Some(Nothing))]);
    assert_eq!(types.faults(&leaving), no_fault());

    let picking = program(RETURNS_A_VALUE);
    let pick = owner(&picking, "pick");
    let returned = expression(&pick, is_case);
    let types = records(&pick, special, &[(returned, Some(Nothing))]);
    let expected = [fault(&pick, returned, TypeFaultKind::ValueExpected)];
    assert_eq!(types.faults(&picking), expected);
}

const PLACES: &str = "verb main(ins totals: Array[Int, 2]) -> Int { \
    erg total: Int = 1; totals[0] = 2; for erg step: Int in 3..4 { erg seen: Int = step; } \
    return 0; }";

/// The value of an owner, an assigned value and both bounds of a range.
/// REQ-CG-0054
#[test]
fn a_value_of_another_type_than_the_place_that_receives_it_is_reported() {
    let program = program(PLACES);
    let main = owner(&program, "main");
    let totals = parameter(&program, "totals");
    let special = |node: Node<'_>| match node {
        Node::Place(Place::Binding { .. }) => Some(totals),
        _ => None,
    };
    assert_eq!(records(&main, special, &[]).faults(&program), no_fault());

    let (int, wide) = (owned("Int"), owned("u64"));
    for literal in ["1", "2", "3", "4"] {
        let received = integer(&main, literal);
        let types = records(&main, special, &[(received, Some(wide))]);
        let kind = disagreement(Agreement::Place, wide, int);
        assert_eq!(types.faults(&program), [fault(&main, received, kind)]);
    }
}
