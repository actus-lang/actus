//! What a body holds, how it reads, and the rules that every body keeps. Each rejected body is
//! the valid one with one thing changed.

use crate::ast::{
    BinaryOp, DeclarationId, DeclarationIdentity, DispatchMode, HeldType, Holding, Role, TypeId,
};
use crate::lexer::SourceSpan;
use crate::modules::aggregation::registry::provider_declaration_id;
use crate::semantic::{CallableId, Callee, ConsoleForm, ConsoleStream, LanguageAction};

use super::*;

const COUNT: LocalId = LocalId(2);
const HELD: LocalId = LocalId(3);
const SMALL: LocalId = LocalId(4);

fn declared(name: &str) -> DeclarationId {
    provider_declaration_id("app", "shapes", 0, name)
}

fn language_type(name: &str) -> TypeId {
    TypeId::intern(
        DeclarationId::intern(DeclarationIdentity::Builtin { name: name.to_owned() }),
        &[],
    )
}

fn page() -> TypeId {
    TypeId::intern(declared("Page"), &[])
}

fn owned(ty: TypeId) -> HeldType {
    HeldType { ty, holding: Holding::Owned }
}

fn verb(name: &str) -> CallableId {
    CallableId::Verb { verb: declared(name), type_arguments: Vec::new() }
}

fn number(magnitude: u128) -> Operand {
    let ty = language_type("Int");
    Operand::Constant(Constant::Integer { magnitude, negative: false, ty })
}

fn local(kind: LocalKind, role: Option<Role>, ty: TypeId) -> Local {
    Local { kind, ty, role, span: SourceSpan::new(10, 20) }
}

fn source(origin: Origin) -> Source {
    Source { span: SourceSpan::new(10, 20), origin }
}

fn assign(target: LocalId, value: Rvalue) -> StatementKind {
    StatementKind::Assign { target: Place::whole(target), value }
}

fn block(statements: Vec<StatementKind>, terminator: TerminatorKind) -> Block {
    let written = source(Origin::Written);
    let statements = statements.into_iter().map(|kind| Statement { kind, source: written });
    Block {
        statements: statements.collect(),
        terminator: Terminator { kind: terminator, source: written },
    }
}

fn argument(operand: Operand, role: Role, ty: TypeId) -> Argument {
    let parameter = Parameter { role: Some(role), ty, dispatch: DispatchMode::Static };
    Argument { operand, parameter }
}

fn field(owner: LocalId, name: &str, ty: TypeId) -> Place {
    Place::whole(owner).then(Part::Field { name: name.to_owned() }, owned(ty))
}

fn parameter(name: &str) -> LocalKind {
    LocalKind::Parameter { name: name.to_owned(), dispatch: DispatchMode::Static }
}

/// ```text
/// verb total(page: abs Page, count: Int) -> Int {
///     if count < 3 { return page.size + count; }
///     erg held = Page { size: 7, };
///     return keep(page: dat held);
/// }
/// ```
fn total() -> Body {
    let int = language_type("Int");
    let named = |name: &str| name.to_owned();
    let locals = vec![
        local(LocalKind::Result, None, int),
        local(parameter("page"), Some(Role::Abs), page()),
        local(parameter("count"), None, int),
        local(LocalKind::Binding { name: named("held") }, Some(Role::Erg), page()),
        local(LocalKind::Temporary, None, language_type("Bool")),
    ];
    let binary = |operator, left, right| Rvalue::Binary { operator, left, right };
    let count = || Operand::Read(Place::whole(COUNT));
    let size = Operand::Read(field(LocalId(1), "size", int));
    let compared = binary(BinaryOp::LessThan, count(), number(3));
    let made = Rvalue::Struct { ty: page(), fields: vec![(named("size"), number(7))] };
    let handed = Operand::HandedOver(Place::whole(HELD));
    let mut blocks = vec![
        block(
            vec![StatementKind::StorageLive(SMALL), assign(SMALL, compared)],
            TerminatorKind::SwitchBool {
                condition: Operand::Read(Place::whole(SMALL)),
                then: BlockId(1),
                otherwise: BlockId(2),
            },
        ),
        block(
            vec![
                assign(LocalId(0), binary(BinaryOp::Add, size, count())),
                StatementKind::StorageDead(SMALL),
            ],
            TerminatorKind::Return,
        ),
        block(
            vec![StatementKind::StorageLive(HELD), assign(HELD, made)],
            TerminatorKind::Call {
                callee: Callee::Callable(verb("keep")),
                arguments: vec![argument(handed, Role::Dat, page())],
                result: Some(Place::whole(LocalId(0))),
                next: BlockId(3),
            },
        ),
        block(
            vec![StatementKind::StorageDead(HELD), StatementKind::StorageDead(SMALL)],
            TerminatorKind::Return,
        ),
    ];
    let choice = Origin::Conditional(SourceSpan::new(10, 15));
    blocks[0].terminator.source = source(choice);
    let (name, span) = (named("total"), SourceSpan::new(0, 100));
    let numeric_parameters = Vec::new();
    Body { callable: verb("total"), name, span, numeric_parameters, locals, blocks }
}

/// The faults of [`total`] after `change`.
fn faults_after(change: impl FnOnce(&mut Body)) -> Vec<(Site, BodyFaultKind)> {
    let mut body = total();
    change(&mut body);
    found(&body)
}

/// The faults of `body`. No type that it names has an end that acts.
fn found(body: &Body) -> Vec<(Site, BodyFaultKind)> {
    let (tokens, _) = crate::lexer::scan("verb main() -> Int { return 0; }");
    let program = crate::parser::parse(tokens).expect("the program parses");
    let analysis = crate::semantic::analyze_program(&program).expect("the program is accepted");
    let faults = body.faults(&Declarations::of(&analysis));
    faults.into_iter().map(|fault| (fault.site, fault.kind)).collect()
}

/// Puts `kind` before the statement `place` of `block`.
fn insert(body: &mut Body, block: usize, place: usize, kind: StatementKind) {
    let statement = Statement { kind, source: source(Origin::Written) };
    body.blocks[block].statements.insert(place, statement);
}

/// The arguments of the call in [`total`].
fn arguments(body: &mut Body) -> &mut Vec<Argument> {
    match &mut body.blocks[2].terminator.kind {
        TerminatorKind::Call { arguments, .. } => arguments,
        other => panic!("the block ends with a call, not {other:?}"),
    }
}

/// REQ-CG-0097, REQ-CG-0102
#[test]
fn a_body_that_keeps_every_rule_has_no_fault() {
    assert_eq!(found(&total()), []);
}

/// REQ-CG-0104
#[test]
fn a_body_reads_as_its_actions_in_order() {
    let expected = "\
body total
    _0: result, Int
    _1: parameter page, abs shapes::Page
    _2: parameter count, Int
    _3: binding held, erg shapes::Page
    _4: temporary, Bool
block 0:
    storage _4
    _4 = _2 < 3: Int
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    _0 = _1.size + _2
    no storage _4
    return
block 2:
    storage _3
    _3 = shapes::Page { size: 7: Int }
    _0 = call shapes::keep(dat hand over _3), go to block 3
block 3:
    no storage _3
    no storage _4
    return
";
    assert_eq!(total().to_string(), expected);
}

/// The text of a call of `action`.
fn text_of_call(action: LanguageAction) -> String {
    let (callee, next) = (Callee::Language(action), BlockId(1));
    TerminatorKind::Call { callee, arguments: Vec::new(), result: None, next }.to_string()
}

/// REQ-CG-0104
#[test]
fn an_action_of_the_language_reads_as_a_program_names_it() {
    let line = |stream, newline, form| LanguageAction::Print { stream, newline, form };
    let int = owned(language_type("Int"));
    let actions = [
        (line(ConsoleStream::Output, true, ConsoleForm::Value), "println value()"),
        (line(ConsoleStream::Error, false, ConsoleForm::FormattedInt), "eprint format int()"),
        (LanguageAction::Box(owned(page())), "box[shapes::Page]()"),
        (LanguageAction::SizeOf(int), "size_of[Int]()"),
        (LanguageAction::MakeArray, "make array()"),
    ];
    for (action, text) in actions {
        assert_eq!(text_of_call(action), format!("call {text}, go to block 1"));
    }
}

/// REQ-CG-0098
#[test]
fn an_owner_has_a_role_and_a_scalar_has_none() {
    let faults = faults_after(|body| {
        body.locals[HELD.0].role = None;
        body.locals[SMALL.0].role = Some(Role::Erg);
    });
    let expected = [
        (Site::Local(HELD), BodyFaultKind::LocalRole(None)),
        (Site::Local(SMALL), BodyFaultKind::LocalRole(Some(Role::Erg))),
    ];
    assert_eq!(faults, expected);
}

/// REQ-CG-0098
#[test]
fn a_body_has_one_result() {
    let faults = faults_after(|body| body.locals[SMALL.0].kind = LocalKind::Result);
    assert_eq!(faults, [(Site::Body, BodyFaultKind::SecondResult(SMALL))]);
}

/// REQ-CG-0099
#[test]
fn a_scalar_is_read_and_an_owner_is_not() {
    let handed = Operand::HandedOver(Place::whole(COUNT));
    let faults = faults_after(|body| insert(body, 1, 0, assign(LocalId(0), Rvalue::Use(handed))));
    let count = owned(language_type("Int"));
    assert_eq!(faults[0], (Site::Statement(BlockId(1), 0), BodyFaultKind::ValueInRole(count)));

    let read = Operand::Read(Place::whole(HELD));
    let faults = faults_after(|body| arguments(body)[0].operand = read);
    let terminator = Site::Terminator(BlockId(2));
    let expected = [
        (terminator, BodyFaultKind::ReadOfParticipant(owned(page()))),
        (terminator, BodyFaultKind::ArgumentRole(Some(Role::Dat))),
    ];
    assert_eq!(faults, expected);
}

/// REQ-CG-0099
#[test]
fn an_argument_takes_part_in_the_role_of_its_parameter() {
    let terminator = Site::Terminator(BlockId(2));
    let observed = Operand::Observed(Place::whole(HELD));
    let faults = faults_after(|body| arguments(body)[0].operand = observed);
    assert_eq!(faults, [(terminator, BodyFaultKind::ArgumentRole(Some(Role::Dat)))]);

    let faults = faults_after(|body| {
        arguments(body).push(argument(number(1), Role::Dat, language_type("Int")));
    });
    assert_eq!(faults, [(terminator, BodyFaultKind::ArgumentRole(Some(Role::Dat)))]);
}

/// REQ-CG-0107
#[test]
fn an_argument_has_the_type_of_its_parameter_unless_it_is_dynamic() {
    let sized = TypeId::intern(declared("Sized"), &[]);
    let faults = faults_after(|body| arguments(body)[0].parameter.ty = sized);
    let kind = BodyFaultKind::TypeDisagrees { expected: owned(sized), found: owned(page()) };
    assert_eq!(faults, [(Site::Terminator(BlockId(2)), kind)]);

    let faults = faults_after(|body| {
        arguments(body)[0].parameter.ty = sized;
        arguments(body)[0].parameter.dispatch = DispatchMode::Dynamic;
    });
    assert_eq!(faults, []);
}

/// REQ-CG-0099
#[test]
fn what_is_only_observed_is_neither_handed_over_nor_lent() {
    let observed = HeldType { ty: page(), holding: Holding::Observed };
    let expected = [(Site::Terminator(BlockId(2)), BodyFaultKind::NotHeldFor(observed))];
    let taken =
        [(Operand::HandedOver as fn(Place) -> Operand, Role::Dat), (Operand::Lent, Role::Ins)];
    for (operand, role) in taken {
        let faults = faults_after(|body| {
            let operand = operand(Place::whole(LocalId(1)));
            arguments(body)[0] = argument(operand, role, page());
        });
        assert_eq!(faults, expected);
    }
}

/// REQ-CG-0099
#[test]
fn a_part_of_what_is_observed_is_observed() {
    let part = || field(LocalId(1), "inner", page());
    let faults = faults_after(|body| arguments(body)[0].operand = Operand::HandedOver(part()));
    let observed = HeldType { ty: page(), holding: Holding::Observed };
    assert_eq!(faults, [(Site::Terminator(BlockId(2)), BodyFaultKind::NotHeldFor(observed))]);

    let size = field(LocalId(1), "size", language_type("Int"));
    let write = StatementKind::Assign { target: size, value: Rvalue::Use(number(1)) };
    let faults = faults_after(|body| insert(body, 0, 0, write));
    let size = HeldType { ty: language_type("Int"), holding: Holding::Observed };
    assert_eq!(faults, [(Site::Statement(BlockId(0), 0), BodyFaultKind::NotHeldFor(size))]);
}

/// REQ-CG-0099
#[test]
fn a_value_has_the_type_of_the_place_that_takes_it() {
    let int = owned(language_type("Int"));
    let faults = faults_after(|body| body.locals[SMALL.0].ty = int.ty);
    let expected = [
        (
            Site::Statement(BlockId(0), 1),
            BodyFaultKind::TypeDisagrees { expected: int, found: HeldType::owned_bool() },
        ),
        (Site::Terminator(BlockId(0)), BodyFaultKind::ReadOfParticipant(int)),
    ];
    assert_eq!(faults, expected);
}

/// REQ-CG-0099
#[test]
fn an_element_is_chosen_by_a_whole_number() {
    let element = |index| {
        let element = Place::whole(HELD).then(Part::Element { index }, owned(language_type("Int")));
        assign(LocalId(0), Rvalue::Use(Operand::Read(element)))
    };
    let faults = faults_after(|body| insert(body, 2, 2, element(SMALL)));
    let expected = BodyFaultKind::ReadOfParticipant(HeldType::owned_bool());
    assert_eq!(faults, [(Site::Statement(BlockId(2), 2), expected)]);
    assert_eq!(faults_after(|body| insert(body, 2, 2, element(COUNT))), []);
}

/// REQ-CG-0099
#[test]
fn neither_a_scalar_nor_what_is_observed_ends() {
    let site = Site::Statement(BlockId(2), 2);
    let end = |place| faults_after(move |body| insert(body, 2, 2, StatementKind::End(place)));
    let count = owned(language_type("Int"));
    assert_eq!(end(Place::whole(COUNT))[0], (site, BodyFaultKind::ValueInRole(count)));
    let page = HeldType { ty: page(), holding: Holding::Observed };
    assert_eq!(end(Place::whole(LocalId(1)))[0], (site, BodyFaultKind::NotHeldFor(page)));
}

/// REQ-CG-0100
#[test]
fn a_logical_and_is_a_choice_and_no_operator() {
    let small = || Operand::Read(Place::whole(SMALL));
    let both = Rvalue::Binary { operator: BinaryOp::LogicalAnd, left: small(), right: small() };
    let faults = faults_after(|body| insert(body, 0, 2, assign(SMALL, both)));
    assert_eq!(faults, [(Site::Statement(BlockId(0), 2), BodyFaultKind::BranchAsOperator)]);
}

/// REQ-CG-0100
#[test]
fn control_goes_only_to_blocks_of_the_body_and_reaches_each_of_them() {
    let faults = faults_after(|body| {
        body.blocks[0].terminator.kind = TerminatorKind::Goto(BlockId(2));
        body.blocks[3].terminator.kind = TerminatorKind::Goto(BlockId(9));
    });
    let expected = [
        (Site::Terminator(BlockId(3)), BodyFaultKind::UnknownBlock(BlockId(9))),
        (Site::Block(BlockId(1)), BodyFaultKind::Unreachable),
    ];
    assert_eq!(faults, expected);
    assert_eq!(faults_after(|body| body.blocks.clear()), [(Site::Body, BodyFaultKind::NoBlock)]);
}

/// REQ-CG-0100
#[test]
fn a_variant_has_one_arm() {
    let faults = faults_after(|body| {
        let arm = |block| TagArm { variant: 1, block: BlockId(block) };
        body.blocks[0].terminator.kind = TerminatorKind::SwitchTag {
            subject: Place::whole(LocalId(1)),
            arms: vec![arm(1), arm(2)],
            otherwise: None,
        };
    });
    assert_eq!(faults, [(Site::Terminator(BlockId(0)), BodyFaultKind::RepeatedVariant(1))]);
}

/// REQ-CG-0097
#[test]
fn an_action_names_only_participants_of_the_body() {
    let faults = faults_after(|body| insert(body, 0, 0, StatementKind::StorageLive(LocalId(7))));
    assert_eq!(faults, [(Site::Statement(BlockId(0), 0), BodyFaultKind::UnknownLocal(LocalId(7)))]);
}

/// REQ-CG-0101
#[test]
fn every_action_stands_in_the_callable() {
    let faults = faults_after(|body| {
        body.blocks[0].statements[0].source.span = SourceSpan::new(90, 101);
        body.blocks[0].terminator.source.origin = Origin::Try(SourceSpan::new(101, 102));
    });
    let expected = [
        (Site::Statement(BlockId(0), 0), BodyFaultKind::SpanOutside),
        (Site::Terminator(BlockId(0)), BodyFaultKind::SpanOutside),
    ];
    assert_eq!(faults, expected);
}

/// REQ-CG-0103
#[test]
fn a_local_takes_part_only_where_it_has_storage() {
    let without_storage = faults_after(|body| {
        body.blocks[2].statements.remove(0);
    });
    let begins_twice = faults_after(|body| insert(body, 0, 1, StatementKind::StorageLive(SMALL)));
    let not_ended = faults_after(|body| {
        body.blocks[3].statements.remove(0);
    });
    let of_the_caller = faults_after(|body| insert(body, 0, 0, StatementKind::StorageDead(COUNT)));
    let (second, returned) = (Site::Statement(BlockId(2), 0), Site::Terminator(BlockId(3)));
    assert_eq!(without_storage, [(second, BodyFaultKind::NoStorage(HELD))]);
    let twice = Site::Statement(BlockId(0), 1);
    assert_eq!(begins_twice, [(twice, BodyFaultKind::StorageTwice(SMALL))]);
    assert_eq!(not_ended, [(returned, BodyFaultKind::StorageLeft(HELD))]);
    let first = Site::Statement(BlockId(0), 0);
    assert_eq!(of_the_caller, [(first, BodyFaultKind::StorageOfCaller(COUNT))]);
}

/// REQ-CG-0103
#[test]
fn a_value_that_was_handed_over_is_not_there_afterwards() {
    let faults = faults_after(|body| insert(body, 3, 0, StatementKind::End(Place::whole(HELD))));
    assert_eq!(faults, [(Site::Statement(BlockId(3), 0), BodyFaultKind::NoValue(HELD))]);
}

/// REQ-CG-0103
#[test]
fn the_result_holds_a_value_on_every_path_that_returns() {
    let faults = faults_after(|body| {
        body.blocks[1].statements.remove(0);
    });
    assert_eq!(faults, [(Site::Terminator(BlockId(1)), BodyFaultKind::NoValue(LocalId(0)))]);
}

/// REQ-CG-0103
///
/// Both paths of the choice meet in one block, and only one of them brings storage or a value.
#[test]
fn where_paths_meet_a_local_is_what_every_path_brings() {
    let meeting = |storage_before_the_choice: bool| {
        faults_after(move |body| {
            body.blocks[1].terminator.kind = TerminatorKind::Goto(BlockId(3));
            body.blocks[1].statements.pop();
            if storage_before_the_choice {
                body.blocks[2].statements.remove(0);
                insert(body, 0, 0, StatementKind::StorageLive(HELD));
            }
            arguments(body)[0] = argument(Operand::Observed(Place::whole(HELD)), Role::Abs, page());
            insert(body, 3, 0, StatementKind::End(Place::whole(HELD)));
        })
    };
    let end = Site::Statement(BlockId(3), 0);
    assert_eq!(meeting(true), [(end, BodyFaultKind::NoValue(HELD))]);
    let differing = (Site::Block(BlockId(3)), BodyFaultKind::StorageDiffers(HELD));
    assert_eq!(meeting(false)[0], differing);
}
