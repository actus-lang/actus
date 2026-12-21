//! Unit tests of the AST module: the identities of the nodes of a declaration.

use super::{
    BinaryOp, ConstantDecl, Expr, NodeId, NodeIdentityFault, NodeIdentityFaultKind, NodeIds,
    Program, Stmt, TopLevelDecl, TypeName,
};
use crate::lexer::SourceSpan;

fn span() -> SourceSpan {
    SourceSpan::new(0, 1)
}

fn literal(id: NodeId) -> Expr {
    Expr::Integer { value: "1".to_owned(), suffix: None, span: span(), id }
}

/// A program with the one constant `SUM`, whose value is `left + right` with the identity `id`
/// and whose identities are `node_ids`.
fn sum_program(left: Expr, right: Expr, id: NodeId, node_ids: NodeIds) -> Program {
    let initializer = Expr::Binary {
        left: Box::new(left),
        operator: BinaryOp::Add,
        right: Box::new(right),
        span: span(),
        id,
    };
    let constant = ConstantDecl {
        is_open: false,
        doc: None,
        name: "SUM".to_owned(),
        ty: TypeName::builtin("Int", Vec::new(), None, span()),
        initializer,
        node_ids,
        span: span(),
        identity: None,
    };
    Program { file_metadata: Vec::new(), declarations: vec![TopLevelDecl::Constant(constant)] }
}

fn fault(id: NodeId, kind: NodeIdentityFaultKind) -> NodeIdentityFault {
    NodeIdentityFault { owner: "SUM".to_owned(), id, kind }
}

/// REQ-CG-0048
#[test]
fn nodes_with_identities_of_their_own_have_no_fault() {
    let mut node_ids = NodeIds::default();
    let (left, right, sum) = (node_ids.fresh(), node_ids.fresh(), node_ids.fresh());
    let program = sum_program(literal(left), literal(right), sum, node_ids);
    assert_eq!(program.node_identity_faults(), Vec::new());
}

/// REQ-CG-0048
#[test]
fn an_identity_that_two_nodes_of_an_owner_share_is_reported() {
    let mut node_ids = NodeIds::default();
    let (shared, sum) = (node_ids.fresh(), node_ids.fresh());
    let program = sum_program(literal(shared), literal(shared), sum, node_ids);
    let expected = vec![fault(shared, NodeIdentityFaultKind::Shared(2))];
    assert_eq!(program.node_identity_faults(), expected);
}

/// REQ-CG-0048
#[test]
fn an_identity_that_the_owner_did_not_give_is_reported() {
    let mut node_ids = NodeIds::default();
    let (left, right) = (node_ids.fresh(), node_ids.fresh());
    let mut another_owner = node_ids.clone();
    let foreign = another_owner.fresh();
    let program = sum_program(literal(left), literal(right), foreign, node_ids);
    let expected = vec![fault(foreign, NodeIdentityFaultKind::NotGiven)];
    assert_eq!(program.node_identity_faults(), expected);
}

fn parse_source(source: &str) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    crate::parser::parse(tokens).expect("source should parse")
}

/// REQ-CG-0048
#[test]
fn a_renumbered_copy_shares_no_identity_with_what_it_was_copied_from() {
    let mut program = parse_source(
        "enum Shape { Dot, Line(Int), } \
         verb measure(abs shape: Shape, ins total: Array[Int, 2]) -> Int { \
             for erg index: Int in 0..2 { total[index] = total[index] + 1; } \
             if total[0] > 1 { total[1] += 2; } else { total[0] = 0; } \
             return case shape { Shape.Dot => 0, Shape.Line(length) => length, _ => -1, }; \
         }",
    );
    let TopLevelDecl::Verb(verb) = &mut program.declarations[1] else { panic!("expected verb") };
    let mut copy = verb.body.clone();
    copy.renumber(&mut verb.node_ids);
    verb.body.statements.push(Stmt::Block(copy));
    assert_eq!(program.node_identity_faults(), Vec::new());
}
