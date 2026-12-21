//! Unit tests of the AST module: the identities of the nodes of a declaration and interned types.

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

mod interned_types {
    use crate::ast::{
        DeclarationIdentity, DeclarationPath, HeldType, Holding, Role, TypeId, TypeName,
        UninternedType,
    };
    use crate::lexer::SourceSpan;

    fn at(start: usize) -> SourceSpan {
        SourceSpan::new(start, start + 1)
    }

    fn builtin(name: &str, arguments: Vec<TypeName>, role: Option<Role>) -> TypeName {
        TypeName::builtin(name, arguments, role, at(0))
    }

    /// The declared type `pkg::store::Page`, spelled `spelling` at `span`.
    fn page(spelling: &str, role: Option<Role>, span: SourceSpan) -> TypeName {
        let identity =
            DeclarationIdentity::Declaration(DeclarationPath::decoded("pkg", "store", "Page"));
        TypeName::resolved(identity, spelling, Vec::new(), role, span)
    }

    /// REQ-CG-0049
    #[test]
    fn one_type_has_one_identity_whatever_spells_it() {
        let short = HeldType::of(&page("Page", None, at(3))).expect("resolved");
        let qualified = HeldType::of(&page("store::Page", None, at(40))).expect("resolved");

        assert_eq!(short, qualified);
        assert_eq!(short.ty.canonical_key(), "pkg::store::Page");
        assert_ne!(short.ty, HeldType::of(&builtin("Int", Vec::new(), None)).expect("resolved").ty);
    }

    /// REQ-CG-0049
    #[test]
    fn a_role_belongs_to_the_holder_and_never_to_the_type() {
        let owned = HeldType::of(&page("Page", None, at(0))).expect("resolved");
        let observed = HeldType::of(&page("Page", Some(Role::Abs), at(0))).expect("resolved");
        let lent = HeldType::of(&page("Page", Some(Role::Ins), at(0))).expect("resolved");

        assert_eq!(owned.ty, observed.ty);
        assert_eq!(owned.ty, lent.ty);
        assert_eq!(
            [owned.holding, observed.holding, lent.holding],
            [Holding::Owned, Holding::Observed, Holding::Lent]
        );
    }

    /// REQ-CG-0049
    #[test]
    fn the_role_of_a_slot_tells_two_types_apart() {
        let option = |role| builtin("Option", vec![page("Page", role, at(7))], None);
        let owning = HeldType::of(&option(None)).expect("resolved");
        let observing = HeldType::of(&option(Some(Role::Abs))).expect("resolved");

        assert_ne!(owning.ty, observing.ty);
        assert_eq!(observing.holding, Holding::Owned);
        assert_eq!(observing.ty.arguments()[0].holding, Holding::Observed);
        assert_eq!(observing.ty.arguments()[0].ty, owning.ty.arguments()[0].ty);
        assert_eq!(observing.ty.canonical_key(), "builtin::Option[abs pkg::store::Page]");
    }

    /// REQ-CG-0049
    #[test]
    fn a_written_type_and_its_identity_name_the_same_type() {
        let capacity = TypeName::constant("4", "4", at(30));
        let parameter = TypeName::resolved(
            DeclarationIdentity::generic_parameter("pkg::store::first", "T"),
            "T",
            Vec::new(),
            Some(Role::Abs),
            at(20),
        );
        let element = builtin("Option", vec![parameter], None);
        let written = builtin("Array", vec![element, capacity], Some(Role::Ins));

        let held = HeldType::of(&written).expect("resolved");
        let again = held.type_name(at(90));

        assert_eq!(again, written);
        assert_eq!(again.spelling(), "ins Array[Option[abs T], 4]");
        assert_eq!(HeldType::of(&again), Ok(held));
        assert_eq!(TypeId::intern(held.ty.declaration(), held.ty.arguments()), held.ty);
    }

    /// REQ-CG-0049
    #[test]
    fn a_name_without_a_declaration_has_no_identity() {
        let unresolved = TypeName::unresolved("Mystery", Vec::new(), None, at(12));
        let inside = builtin("Option", vec![unresolved.clone()], None);
        let expected = UninternedType::Unresolved { name: "Mystery".to_owned(), span: at(12) };

        assert_eq!(HeldType::of(&unresolved), Err(expected.clone()));
        assert_eq!(HeldType::of(&inside), Err(expected));
    }

    /// REQ-CG-0049
    #[test]
    fn a_slot_never_acts_or_hands_over() {
        for role in [Role::Erg, Role::Dat] {
            let written = builtin("Option", vec![page("Page", Some(role.clone()), at(9))], None);

            assert_eq!(
                HeldType::of(&written),
                Err(UninternedType::RoleOfAnAction { role, span: at(9) })
            );
        }
    }
}
