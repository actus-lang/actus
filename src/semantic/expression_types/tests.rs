//! Unit tests of the records of what the nodes of a program hand over, on
//! tables built by hand: the rule that a record is written once, and the
//! faults of where records stand, of the types they hold and of the program
//! they were kept for. The faults of records that do not agree with the form
//! of their node are in `agreement_tests.rs`.

use crate::ast::{
    DeclarationId, DeclarationIdentity, Expr, HeldType, Holding, Node, NodeId, Owner, Place,
    Program, Stmt, TopLevelDecl, TypeId, TypeName,
};
use crate::lexer::SourceSpan;

use super::{Agreement, BodyTypes, NodeYield, ProgramTypes, TypeFault, TypeFaultKind};

/// The program `source` spells, parsed, and with its type names resolved when
/// `resolved` says so.
pub(super) fn parsed(source: &str, resolved: bool) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("source should parse");
    if resolved {
        crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    }
    program
}

pub(super) fn program(source: &str) -> Program {
    parsed(source, true)
}

/// A value of the builtin type `name`, held the way `holding` says.
pub(super) fn held(name: &str, holding: Holding) -> NodeYield {
    let written = TypeName::builtin(name, Vec::new(), holding.role(), SourceSpan::new(0, 0));
    NodeYield::Value(HeldType::of(&written).expect("a builtin type has an identity"))
}

/// An owned value of the builtin type `name`.
pub(super) fn owned(name: &str) -> NodeYield {
    held(name, Holding::Owned)
}

/// An owned value of the type of the parameter `name` of the verb `main`.
pub(super) fn parameter(program: &Program, name: &str) -> NodeYield {
    let verbs = program.declarations.iter().filter_map(|declaration| match declaration {
        TopLevelDecl::Verb(verb) if verb.name == "main" => Some(verb),
        _ => None,
    });
    let mut parameters = verbs.flat_map(|verb| &verb.params);
    let parameter = parameters.find(|parameter| parameter.name == name);
    let ty = &parameter.expect("`main` has the parameter").ty;
    NodeYield::Value(HeldType::of(ty).expect("the type of a parameter is resolved"))
}

pub(super) fn owner<'a>(program: &'a Program, name: &str) -> Owner<'a> {
    program.owners().find(|owner| owner.name == name).expect("the program has the owner")
}

/// The identities of the nodes of `owner` that `is_one` tells, in the order
/// the nodes are written.
pub(super) fn nodes(owner: &Owner<'_>, is_one: impl Fn(Node<'_>) -> bool) -> Vec<NodeId> {
    let mut found = Vec::new();
    owner.for_each_node(|node| found.extend(is_one(node).then(|| node.id())));
    found
}

/// The identity of the first node of `owner` that `is_the_node` tells.
pub(super) fn node(owner: &Owner<'_>, is_the_node: impl Fn(Node<'_>) -> bool) -> NodeId {
    *nodes(owner, is_the_node).first().expect("the owner has the node")
}

/// The identity of the first expression of `owner` that `is_the_expression` tells.
pub(super) fn expression(owner: &Owner<'_>, is_the_expression: impl Fn(&Expr) -> bool) -> NodeId {
    node(owner, |node| matches!(node, Node::Expression(found) if is_the_expression(found)))
}

/// The records of `owner` that hold `handed` for `node` and nothing else, kept.
fn one_record(owner: &Owner<'_>, node: NodeId, handed: NodeYield) -> ProgramTypes {
    let mut body = BodyTypes::default();
    body.record(node, handed);
    let mut types = ProgramTypes::default();
    types.keep(owner, body);
    types
}

pub(super) fn no_fault() -> Vec<TypeFault> {
    Vec::new()
}

/// Tells the expressions of one form.
pub(super) type ExpressionForm = fn(&Expr) -> bool;

pub(super) fn integer(owner: &Owner<'_>, literal: &str) -> NodeId {
    expression(owner, |found| matches!(found, Expr::Integer { value, .. } if value == literal))
}

pub(super) fn named(found: Node<'_>, expected: &str) -> bool {
    matches!(found, Node::Expression(Expr::Identifier { name, .. }) if name == expected)
}

/// REQ-CG-0050, REQ-CG-0052: whether the node is one that has a record, told
/// here by hand.
fn has_a_record(node: Node<'_>) -> bool {
    matches!(
        node,
        Node::Expression(_)
            | Node::Place(_)
            | Node::ForBinding(_)
            | Node::PatternBinding(_)
            | Node::Statement(Stmt::OwnerDecl { .. })
    )
}

/// The records of `owner`, kept: what `special` says for the nodes it knows,
/// an owned `Int` for every other node that has a record, and what `changes`
/// say in place of both, where `None` leaves the node without a record.
pub(super) fn records(
    owner: &Owner<'_>,
    special: impl Fn(Node<'_>) -> Option<NodeYield>,
    changes: &[(NodeId, Option<NodeYield>)],
) -> ProgramTypes {
    let mut body = BodyTypes::default();
    owner.for_each_node(|node| {
        let handed = match changes.iter().find(|(changed, _)| *changed == node.id()) {
            Some((_, handed)) => *handed,
            None => special(node).or_else(|| has_a_record(node).then(|| owned("Int"))),
        };
        handed.into_iter().for_each(|handed| body.record(node.id(), handed));
    });
    let mut types = ProgramTypes::default();
    types.keep(owner, body);
    types
}

pub(super) fn fault(owner: &Owner<'_>, node: NodeId, kind: TypeFaultKind) -> TypeFault {
    TypeFault { owner: owner.name.to_string(), node: Some(node), kind }
}

pub(super) fn disagreement(
    with: Agreement,
    recorded: NodeYield,
    required: NodeYield,
) -> TypeFaultKind {
    TypeFaultKind::Disagreement { with, recorded, required: Some(required) }
}

const ONE: &str = "verb main() -> Int { return 1; }";

/// REQ-CG-0050
#[test]
fn a_node_is_recorded_once_and_an_equal_second_record_is_accepted() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let one = integer(&main, "1");
    let mut body = BodyTypes::default();
    body.record(one, owned("Int"));
    body.record(one, owned("Int"));
    assert_eq!(body.yield_of(one), owned("Int"));
    assert!(body.contradictions().is_empty());

    let mut types = ProgramTypes::default();
    types.keep(&main, body.clone());
    types.keep(&main, body);
    assert_eq!(types.yield_of(main.id, one), owned("Int"));
    assert_eq!(types.faults(&program), no_fault());
}

/// REQ-CG-0050
#[test]
fn a_different_second_record_is_refused_and_reported_and_the_first_one_stays() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let one = integer(&main, "1");
    let refused = TypeFaultKind::Contradicts { recorded: owned("Int"), offered: owned("Bool") };

    let mut twice = BodyTypes::default();
    twice.record(one, owned("Int"));
    twice.record(one, owned("Bool"));
    assert_eq!(twice.yield_of(one), owned("Int"));
    let mut types = ProgramTypes::default();
    types.keep(&main, twice);
    assert_eq!(types.faults(&program), [fault(&main, one, refused)]);

    let mut kept_twice = one_record(&main, one, owned("Int"));
    let mut other = BodyTypes::default();
    other.record(one, owned("Bool"));
    kept_twice.keep(&main, other);
    assert_eq!(kept_twice.yield_of(main.id, one), owned("Int"));
    assert_eq!(kept_twice.faults(&program), [fault(&main, one, refused)]);
}

/// REQ-CG-0050
#[test]
#[should_panic(expected = "REQ-CG-0050")]
fn a_node_without_a_record_cannot_be_asked_what_it_hands_over() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let one = integer(&main, "1");
    records(&main, |_| None, &[(one, None)]).yield_of(main.id, one);
}

/// REQ-CG-0050
#[test]
#[should_panic(expected = "OwnerId { declaration: 0, method: None } has no record")]
fn a_node_of_an_owner_without_records_cannot_be_asked_what_it_hands_over() {
    let program = program(ONE);
    let main = owner(&program, "main");
    ProgramTypes::default().yield_of(main.id, integer(&main, "1"));
}

/// REQ-CG-0048, REQ-CG-0050
#[test]
fn the_record_of_an_operand_that_is_no_node_of_the_body_is_cut_when_the_owner_is_kept() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let operand = main.node_ids.clone().fresh();
    let mut body = BodyTypes::default();
    body.record(integer(&main, "1"), owned("Int"));
    body.record(operand, owned("Bool"));
    assert_eq!(body.yield_of(operand), owned("Bool"));

    let mut types = ProgramTypes::default();
    types.keep(&main, body);
    assert_eq!(types.body(main.id).and_then(|body| body.recorded(operand)), None);
    assert_eq!(types.faults(&program), no_fault());
}

const PLACES: &str = "enum Shape { Dot, Line(Int), } \
    verb main(abs shape: Shape, ins totals: Array[Int, 2]) -> Int { \
        for erg index: Int in 0..2 { totals[index] = index; } \
        erg length: Int = case shape { Shape.Dot => 0, Shape.Line(width) => width, }; \
        return length; \
    }";

/// What the nodes of `PLACES` hand over that is no `Int`.
fn places_records(program: &Program) -> impl Fn(Node<'_>) -> Option<NodeYield> {
    let (shape, totals) = (parameter(program, "shape"), parameter(program, "totals"));
    move |node| match node {
        node if named(node, "shape") => Some(shape),
        Node::Place(Place::Binding { .. }) => Some(totals),
        _ => None,
    }
}

/// REQ-CG-0050, REQ-CG-0052
#[test]
fn a_record_for_every_expression_place_and_participant_has_no_fault() {
    let program = program(PLACES);
    let main = owner(&program, "main");
    assert_eq!(records(&main, places_records(&program), &[]).faults(&program), no_fault());
}

/// REQ-CG-0050, REQ-CG-0052
#[test]
fn an_expression_a_place_and_a_participant_without_a_record_are_reported() {
    let program = program(PLACES);
    let main = owner(&program, "main");
    let forms: [fn(Node<'_>) -> bool; 6] = [
        |node| matches!(node, Node::Expression(Expr::Case { .. })),
        |node| matches!(node, Node::Place(Place::Index { .. })),
        |node| matches!(node, Node::Place(Place::Binding { .. })),
        |node| matches!(node, Node::ForBinding(_)),
        |node| matches!(node, Node::PatternBinding(_)),
        |node| matches!(node, Node::Statement(Stmt::OwnerDecl { .. })),
    ];
    for form in forms {
        let unrecorded = node(&main, form);
        let types = records(&main, places_records(&program), &[(unrecorded, None)]);
        let expected = [fault(&main, unrecorded, TypeFaultKind::Missing)];
        assert_eq!(types.faults(&program), expected);
    }
}

/// REQ-CG-0050
#[test]
fn a_record_on_a_node_that_has_none_is_reported() {
    let program = program(PLACES);
    let main = owner(&program, "main");
    let forms: [fn(Node<'_>) -> bool; 5] = [
        |node| matches!(node, Node::Block(_)),
        |node| matches!(node, Node::Statement(Stmt::ForRange { .. })),
        |node| matches!(node, Node::Statement(Stmt::Assignment { .. })),
        |node| matches!(node, Node::Branch(_)),
        |node| matches!(node, Node::Pattern(_)),
    ];
    for form in forms {
        let recorded = node(&main, form);
        let types = records(&main, places_records(&program), &[(recorded, Some(owned("Int")))]);
        let expected = [fault(&main, recorded, TypeFaultKind::Misplaced)];
        assert_eq!(types.faults(&program), expected);
    }
}

const UNJUDGED: &str = "struct Line { erg length: Int, } \
    role Sized { verb size(abs self: Self) -> Int; } \
    perform Sized for Line { verb size(abs self: Line) -> Int { return self.length; } } \
    pack Frame { erg storage: Array[u8, 2]; layout little; \
        fields { erg marker: u8 at 0; abs _reserved: u8 at 8 = 0; } }";

/// REQ-CG-0050
#[test]
fn an_owner_that_the_analysis_does_not_judge_has_no_record() {
    let mut program = program(UNJUDGED);
    let nothing_recorded = ProgramTypes::default();
    let method = owner(&program, "Sized for Line::size");
    let mut unrecorded = nodes(&method, |node| matches!(node, Node::Expression(_)));
    unrecorded.sort();
    let missing: Vec<TypeFault> =
        unrecorded.iter().map(|node| fault(&method, *node, TypeFaultKind::Missing)).collect();
    assert_eq!(missing.len(), 2);
    assert_eq!(nothing_recorded.faults(&program), missing);

    for declaration in &mut program.declarations {
        if let TopLevelDecl::Perform(perform) = declaration {
            perform.module_import = true;
        }
    }
    assert_eq!(nothing_recorded.faults(&program), no_fault());
    for name in ["Sized for Line::size", "Frame"] {
        let unjudged = owner(&program, name);
        let recorded = expression(&unjudged, |_| true);
        let types = one_record(&unjudged, recorded, owned("Int"));
        let misplaced = fault(&unjudged, recorded, TypeFaultKind::Misplaced);
        assert_eq!(types.faults(&program), [misplaced]);
    }
}

/// REQ-CG-0049, REQ-CG-0050
#[test]
fn a_recorded_type_that_names_no_declaration_at_any_depth_is_reported() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let one = integer(&main, "1");
    let intern = |identity, slots: &[HeldType]| HeldType {
        ty: TypeId::intern(DeclarationId::intern(identity), slots),
        holding: Holding::Owned,
    };
    let mystery = intern(DeclarationIdentity::Unknown { spelling: "Mystery".to_owned() }, &[]);
    let option = DeclarationIdentity::Builtin { name: "Option".to_owned() };
    for unknown in [mystery, intern(option, &[mystery])] {
        let types = records(&main, |_| None, &[(one, Some(NodeYield::Value(unknown)))]);
        assert_eq!(types.faults(&program), [fault(&main, one, TypeFaultKind::Unknown)]);
    }
}

/// REQ-CG-0049
#[test]
fn a_recorded_builtin_of_a_name_that_the_language_does_not_declare_is_reported() {
    let program = program(ONE);
    let main = owner(&program, "main");
    let one = integer(&main, "1");
    let intern = |name: &str, slots: &[HeldType]| HeldType {
        ty: TypeId::intern(
            DeclarationId::intern(DeclarationIdentity::Builtin { name: name.to_owned() }),
            slots,
        ),
        holding: Holding::Owned,
    };
    // The names of a declared type and of a type parameter, made builtin.
    for name in ["Page", "T"] {
        let made = intern(name, &[]);
        for unknown in [made, intern("Option", &[made])] {
            let types = records(&main, |_| None, &[(one, Some(NodeYield::Value(unknown)))]);
            assert_eq!(types.faults(&program), [fault(&main, one, TypeFaultKind::Unknown)]);
        }
    }
    let listed = intern("Option", &[intern("f64", &[])]);
    let types = records(&main, |_| None, &[(one, Some(NodeYield::Value(listed)))]);
    assert_eq!(types.faults(&program), no_fault());
}

const TWO_VERBS: &str = "verb first() -> Int { return 1; } verb main() -> Int { return 1; }";

/// REQ-CG-0053
#[test]
fn records_kept_where_the_program_has_no_owner_are_reported() {
    let (other, performed) = (program(TWO_VERBS), program(UNJUDGED));
    let program = program(ONE);
    let main = owner(&program, "main");
    let mut types = records(&main, |_| None, &[]);
    assert_eq!(types.faults(&program), no_fault());

    // The second verb of the other program stands where this program has no
    // declaration, and its method where this program has no `perform`.
    let elsewhere = owner(&other, "main");
    types.keep(&elsewhere, BodyTypes::default());
    let no_owner = |owner: &str| TypeFault {
        owner: owner.to_owned(),
        node: None,
        kind: TypeFaultKind::NoOwner,
    };
    assert_eq!(types.faults(&program), [no_owner("declaration 1")]);

    let method = owner(&performed, "Sized for Line::size");
    types.keep(&method, BodyTypes::default());
    let expected = [no_owner("declaration 1"), no_owner("method 0 of declaration 2")];
    assert_eq!(types.faults(&program), expected);
}

/// REQ-CG-0053
#[test]
fn records_kept_for_an_owner_with_other_nodes_are_reported() {
    let judged = program(ONE);
    let main = owner(&judged, "main");
    let types = records(&main, |_| None, &[]);
    assert_eq!(types.faults(&judged), no_fault());

    for source in ["verb main() -> Int { return 1 + 2; }", "verb main() { }"] {
        let other = program(source);
        let given = owner(&other, "main").node_ids.count();
        let places = main.node_ids.count();
        assert_ne!(places, given);
        let fault = TypeFault {
            owner: "main".to_owned(),
            node: None,
            kind: TypeFaultKind::OtherOwner { places, given },
        };
        assert_eq!(types.faults(&other), [fault]);
    }
}
