//! Unit tests of the AST module: the identities of the nodes of a declaration and interned types.

use super::{
    BinaryOp, ConstantDecl, Expr, Node, NodeId, NodeIdentityFault, NodeIdentityFaultKind, NodeIds,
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

/// REQ-CG-0048
#[test]
fn every_node_of_an_owner_is_met_once_in_the_form_it_is_written_in() {
    let program = parse_source(
        "enum Shape { Dot, Line(Int), } \
         verb measure(abs shape: Shape, ins total: Array[Int, 2]) -> Int { \
             for erg index: Int in 0..2 { total[index] = 1; } \
             loop { break; } \
             return case shape { Shape.Dot => 0, Shape.Line(length) => length, }; \
         }",
    );
    let owner = program.owners().next().expect("the verb owns nodes");
    let mut met = Vec::new();
    owner.for_each_node(|node| {
        let form = match node {
            Node::Block(_) => "block",
            Node::Statement(_) => "statement",
            Node::ForBinding(_) => "for binding",
            Node::Place(_) => "place",
            Node::Expression(_) => "expression",
            Node::Branch(_) => "branch",
            Node::Pattern(_) => "pattern",
            Node::PatternBinding(_) => "pattern binding",
        };
        met.push((form, node.id()));
    });
    let forms: Vec<&str> = met.iter().map(|(form, _)| *form).collect();
    let body = ["block", "statement", "for binding", "expression", "expression"];
    let assignment = ["block", "statement", "place", "place", "expression", "expression"];
    let ending = ["block", "statement", "statement", "expression", "expression"];
    let dot = ["branch", "pattern", "expression"];
    let line = ["branch", "pattern", "pattern binding", "expression"];
    assert_eq!(forms, [&body[..], &assignment, &ending, &dot, &line].concat());
    let mut identities: Vec<NodeId> = met.iter().map(|(_, id)| *id).collect();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), met.len());
    let given: Vec<NodeId> = owner.node_ids.given().collect();
    assert_eq!(given.len(), owner.node_ids.count());
    assert!(identities.iter().all(|id| given.contains(id)));
}

/// REQ-CG-0048
#[test]
fn a_fault_in_a_method_or_a_pack_is_reported_under_that_owner() {
    let mut program = parse_source(OWNERS_SOURCE);
    for declaration in &mut program.declarations {
        match declaration {
            TopLevelDecl::Perform(perform) if perform.role_name == "Sized" => {
                perform.methods[1].node_ids = NodeIds::default();
            }
            TopLevelDecl::Pack(pack) => pack.node_ids = NodeIds::default(),
            _ => {}
        }
    }
    let faults = program.node_identity_faults();
    let mut owners: Vec<&str> = faults.iter().map(|fault| fault.owner.as_str()).collect();
    owners.dedup();
    assert_eq!(owners, ["Sized for Line::half", "Frame"]);
    assert!(faults.iter().all(|fault| fault.kind == NodeIdentityFaultKind::NotGiven));
}

/// A program with every kind of declaration that owns nodes, between declarations that own none.
const OWNERS_SOURCE: &str = "const LIMIT: Int = 3 + 4; \
     struct Line { erg length: Int, } \
     verb first() -> Int { return 1; } \
     role Sized { verb size(abs self: Self) -> Int; verb half(abs self: Self) -> Int; } \
     perform Sized for Line { \
         verb size(abs self: Line) -> Int { return self.length; } \
         verb half(abs self: Line) -> Int { return self.length / 2; } \
     } \
     pack Frame { erg storage: Array[u8, 2]; layout little; \
         fields { erg marker: u8 at 0; abs _reserved: u8 at 8 = 0; } } \
     enum Shape { Dot, } \
     const FLOOR: Int = 0; \
     verb last() -> Int { return LIMIT; } \
     perform Drop for Line { verb drop(ins self: Line) { } }";

mod owners {
    use super::{OWNERS_SOURCE, parse_source};
    use crate::ast::{NodeIds, OwnerBody, OwnerId, TopLevelDecl};

    fn kind(body: OwnerBody<'_>) -> &'static str {
        match body {
            OwnerBody::Verb(_) => "verb",
            OwnerBody::Method { .. } => "method",
            OwnerBody::Constant(_) => "constant",
            OwnerBody::Pack(_) => "pack",
        }
    }

    /// REQ-CG-0048
    #[test]
    fn every_verb_method_constant_and_pack_is_an_owner_once_in_declaration_order() {
        let program = parse_source(OWNERS_SOURCE);
        let owners: Vec<(String, &str)> =
            program.owners().map(|owner| (owner.name.into_owned(), kind(owner.body))).collect();
        let expected = [
            ("LIMIT", "constant"),
            ("first", "verb"),
            ("Sized for Line::size", "method"),
            ("Sized for Line::half", "method"),
            ("Frame", "pack"),
            ("FLOOR", "constant"),
            ("last", "verb"),
            ("Drop for Line::drop", "method"),
        ];
        let expected: Vec<(String, &str)> =
            expected.into_iter().map(|(name, kind)| (name.to_owned(), kind)).collect();
        assert_eq!(owners, expected);
    }

    /// REQ-CG-0048
    #[test]
    fn an_owner_holds_the_declaration_it_names_and_its_identities() {
        let program = parse_source(OWNERS_SOURCE);
        let mut written: Vec<(&str, &NodeIds)> = Vec::new();
        for declaration in &program.declarations {
            match declaration {
                TopLevelDecl::Verb(verb) => written.push((&verb.name, &verb.node_ids)),
                TopLevelDecl::Constant(constant) => {
                    written.push((&constant.name, &constant.node_ids));
                }
                TopLevelDecl::Pack(pack) => written.push((&pack.name, &pack.node_ids)),
                TopLevelDecl::Perform(perform) => {
                    let methods = perform.methods.iter();
                    written.extend(methods.map(|method| (method.name.as_str(), &method.node_ids)));
                }
                _ => {}
            }
        }
        let owners: Vec<_> = program.owners().collect();
        assert_eq!(owners.len(), written.len());
        for (owner, (name, node_ids)) in owners.iter().zip(written) {
            let declared = match owner.body {
                OwnerBody::Verb(verb) | OwnerBody::Method { method: verb, .. } => {
                    (verb.name.as_str(), &verb.node_ids)
                }
                OwnerBody::Constant(constant) => (constant.name.as_str(), &constant.node_ids),
                OwnerBody::Pack(pack) => (pack.name.as_str(), &pack.node_ids),
            };
            assert_eq!(declared.0, name);
            assert!(std::ptr::eq(declared.1, node_ids), "{name} is another declaration");
            assert!(std::ptr::eq(owner.node_ids, node_ids), "{name} has other identities");
        }
    }

    /// REQ-CG-0048
    #[test]
    fn owners_are_ordered_the_way_they_are_declared_and_keep_their_place() {
        let program = parse_source(OWNERS_SOURCE);
        let ids: Vec<OwnerId> = program.owners().map(|owner| owner.id).collect();
        assert_eq!(ids.len(), 8);
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "not in declaration order: {ids:?}");

        let mut rewritten = program.clone();
        for declaration in &mut rewritten.declarations {
            if let TopLevelDecl::Verb(verb) = declaration {
                let mut copy = verb.body.clone();
                copy.renumber(&mut verb.node_ids);
                verb.body.statements.push(crate::ast::Stmt::Block(copy));
            }
        }
        let again: Vec<OwnerId> = rewritten.owners().map(|owner| owner.id).collect();
        assert_eq!(again, ids);
    }

    /// REQ-CG-0048
    #[test]
    fn a_declaration_without_nodes_is_no_owner() {
        let program = parse_source(
            "struct Line { erg length: Int, } enum Shape { Dot, } \
             role Sized { verb size(abs self: Self) -> Int; }",
        );
        assert_eq!(program.owners().count(), 0);
    }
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

    /// A type or a type parameter that a program names `Void` holds something.
    /// REQ-CG-0033, REQ-TYPE-0057, REQ-TYPE-0058
    #[test]
    fn only_the_type_of_the_language_holds_nothing() {
        assert!(builtin("Void", Vec::new(), None).holds_nothing());
        assert!(TypeName::unresolved("Void", Vec::new(), None, at(0)).holds_nothing());
        assert!(!builtin("Int", Vec::new(), None).holds_nothing());
        let path = DeclarationPath::decoded("pkg", "store", "Void");
        let declared = DeclarationIdentity::Declaration(path);
        assert!(!TypeName::resolved(declared, "Void", Vec::new(), None, at(0)).holds_nothing());
        let parameter = DeclarationIdentity::generic_parameter("f", "Void");
        assert!(!TypeName::resolved(parameter, "Void", Vec::new(), None, at(0)).holds_nothing());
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

    /// REQ-TYPE-0053
    #[test]
    fn only_a_declaration_and_a_type_parameter_have_a_name_that_the_program_gave() {
        let declared =
            DeclarationIdentity::Declaration(DeclarationPath::decoded("pkg", "store", "Usize"));
        let parameter = DeclarationIdentity::generic_parameter("pkg::store::count", "Int");

        assert_eq!(declared.declared_name(), Some("Usize"));
        assert_eq!(parameter.declared_name(), Some("Int"));
        for named_by_the_language in [
            DeclarationIdentity::Builtin { name: "Usize".to_owned() },
            DeclarationIdentity::constant("4"),
            DeclarationIdentity::Unknown { spelling: "Usize".to_owned() },
        ] {
            assert_eq!(named_by_the_language.declared_name(), None, "{named_by_the_language:?}");
        }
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
    fn a_name_that_no_declaration_has_has_no_identity_at_any_depth() {
        let unknown = |span| {
            let identity = DeclarationIdentity::Unknown { spelling: "Mystery".to_owned() };
            TypeName::resolved(identity, "Mystery", Vec::new(), None, span)
        };
        let inside = builtin("Option", vec![unknown(at(12))], None);
        let deeper =
            builtin("Array", vec![inside.clone(), TypeName::constant("4", "4", at(30))], None);
        let expected =
            UninternedType::NamesNoDeclaration { name: "Mystery".to_owned(), span: at(12) };

        assert_eq!(HeldType::of(&unknown(at(12))), Err(expected.clone()));
        assert_eq!(HeldType::of(&inside), Err(expected.clone()));
        assert_eq!(HeldType::of(&deeper), Err(expected));
    }

    /// REQ-CG-0049
    #[test]
    fn a_builtin_of_a_name_that_the_language_does_not_declare_has_no_identity_at_any_depth() {
        let made = |name: &str| {
            let identity = DeclarationIdentity::Builtin { name: name.to_owned() };
            TypeName::resolved(identity, name, Vec::new(), None, at(12))
        };
        for name in ["Page", "T"] {
            let inside = builtin("Option", vec![made(name)], None);
            let expected =
                UninternedType::NamesNoDeclaration { name: name.to_owned(), span: at(12) };

            assert_eq!(HeldType::of(&made(name)), Err(expected.clone()));
            assert_eq!(HeldType::of(&inside), Err(expected));
            assert!(!DeclarationIdentity::Builtin { name: name.to_owned() }.names_a_declaration());
        }
        for name in ["f64", "Box", "Map"] {
            assert!(HeldType::of(&made(name)).is_ok(), "{name}");
            assert!(DeclarationIdentity::Builtin { name: name.to_owned() }.names_a_declaration());
        }
    }

    /// REQ-CG-0049
    #[test]
    fn the_one_list_names_the_builtin_types_and_no_other() {
        let builtin = [
            "Int",
            "Bool",
            "String",
            "Buffer",
            "Array",
            "Map",
            "VolatileAddress",
            "VolatileWriteAddress",
            "Option",
            "Result",
            "SerializationError",
            "Arena",
            "Region",
            "Boxed",
            "Box",
            "Usize",
            "Void",
            "f32",
            "f64",
            "u1",
            "u8",
            "u7",
            "u128",
            "i64",
            "i128",
        ];
        let other = ["Page", "Mystery", "Self", "T", "u0", "u129", "i0", "f16", "Float", "int", ""];

        for name in builtin {
            assert!(crate::ast::names_builtin_type(name), "{name}");
        }
        for name in other {
            assert!(!crate::ast::names_builtin_type(name), "{name}");
            assert!(!crate::ast::language_declares_type(name), "{name}");
        }
        assert!(!crate::ast::language_declares_type("Box"));
        assert!(crate::ast::language_declares_type("Boxed"));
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
