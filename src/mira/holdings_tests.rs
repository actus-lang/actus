//! What has to end, and where: each rejected body is that of an accepted program with one thing
//! changed.

use crate::ast::Role;
use crate::semantic::{JudgedBodies, analyze_accepted};

use super::*;

/// The types of the programs. The end of a page acts.
const TYPES: &str = r#"
struct Page { erg size: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.size); } }
struct Pair { erg left: Page, erg right: Page, }
enum Shape { Empty, Sheet(Page, Page), }
verb made(erg n: Int) -> Page { return Page { size: n, }; }
verb eat(dat page: Page) { println(int: page.size); }
enum BoxedError { AllocationFailure, }
meta effect("allocation")
meta intrinsic("box")
open verb box[T](dat value: T) -> Result[Boxed[T], BoxedError];
"#;

/// The faults of the body of the verb `tried` of `source` after `change`. It has none before.
fn faults_after(source: &str, change: impl FnOnce(&mut Body)) -> Vec<(Site, BodyFaultKind)> {
    let (tokens, errors) = crate::lexer::scan(&format!("{TYPES}{source}"));
    assert!(errors.is_empty(), "{errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the program parses");
    // Only the standard library declares a verb that the language performs, such as `box`.
    crate::modules::DeclarationRegistry::resolve_only_module("std", &mut program);
    let analysis = analyze_accepted(&program, &JudgedBodies::default());
    let analysis = analysis.expect("the program is accepted");
    let declarations = Declarations::of(&analysis);
    let mut bodies = bodies_of(&analysis).into_iter().filter_map(|(_, body)| body.ok());
    let mut body = bodies.find(|body| body.name == "tried").expect("the body is built");
    assert_eq!(body.faults(&declarations), [], "{body}");
    change(&mut body);
    let faults = body.faults(&declarations);
    faults.into_iter().map(|fault| (fault.site, fault.kind)).collect()
}

/// The place of each end in `body`: the block, the number of the statement, and what ends.
fn ends_of(body: &Body) -> Vec<(usize, usize, Place)> {
    let blocks = body.blocks.iter().enumerate();
    let ends = blocks.flat_map(|(block, content)| {
        content.statements.iter().enumerate().filter_map(move |(place, statement)| match &statement
            .kind
        {
            StatementKind::End(ended) => Some((block, place, ended.clone())),
            _ => None,
        })
    });
    ends.collect()
}

/// Takes the only end out of `body`.
fn without_end(body: &mut Body) {
    let ends = ends_of(body);
    let [(block, place, _)] = ends.as_slice() else { panic!("one end is there, not {ends:?}") };
    body.blocks[*block].statements.remove(*place);
}

/// REQ-CG-0112
#[test]
fn an_owner_ends_before_its_storage() {
    let source = "verb tried() { erg page = made(n: 1); }";
    let page = Place::whole(LocalId(0));
    let storage = Site::Statement(BlockId(1), 0);
    assert_eq!(faults_after(source, without_end), [(storage, BodyFaultKind::StillHeld(page))]);
}

/// REQ-CG-0112
#[test]
fn an_owner_that_was_handed_over_ends_where_the_body_returns() {
    let source = "verb tried(dat page: Page) { println(int: page.size); }";
    let page = Place::whole(LocalId(0));
    let returned = Site::Terminator(BlockId(1));
    assert_eq!(faults_after(source, without_end), [(returned, BodyFaultKind::StillHeld(page))]);
}

/// REQ-CG-0112
#[test]
fn a_place_that_is_lent_ends_its_value_only_for_a_new_one() {
    let source = "verb tried(ins page: Page) { page = made(n: 2); }";
    let page = LocalId(0);
    let replaced = Site::Statement(BlockId(1), 0);
    let kind = BodyFaultKind::StillHeld(Place::whole(page));
    assert_eq!(faults_after(source, without_end), [(replaced, kind)]);

    let left_empty = faults_after(source, |body| {
        let (block, place, _) = ends_of(body).remove(0);
        let value = Rvalue::Use(Operand::HandedOver(Place::whole(page)));
        let target = Place::whole(LocalId(1));
        // The value goes back to the temporary that it came from, and the place stays empty.
        body.blocks[block].statements[place].kind = StatementKind::End(target.clone());
        body.blocks[block].statements[place + 1].kind = StatementKind::Assign { target, value };
    });
    let returned = Site::Terminator(BlockId(1));
    assert!(left_empty.contains(&(returned, BodyFaultKind::NoValue(page))), "{left_empty:?}");
}

/// REQ-CG-0112, REQ-CLEAN-0013
#[test]
fn what_is_left_of_an_owner_ends_in_its_parts() {
    let source = "verb tried(dat pair: Pair) -> Page { return pair.left; }";
    let pair = LocalId(1);
    let returned = Site::Terminator(BlockId(0));
    let faults = faults_after(source, without_end);
    let [(site, BodyFaultKind::StillHeld(left))] = faults.as_slice() else {
        panic!("the other page is left: {faults:?}")
    };
    assert_eq!((*site, left.to_string()), (returned, "_1.right".to_owned()));

    let whole = faults_after(source, |body| {
        let (block, place, _) = ends_of(body).remove(0);
        body.blocks[block].statements[place].kind = StatementKind::End(Place::whole(pair));
    });
    assert_eq!(whole, [(Site::Statement(BlockId(0), 1), BodyFaultKind::NoValue(pair))]);
}

/// REQ-CG-0112, REQ-CLEAN-0024
#[test]
fn every_path_to_a_block_leaves_the_same_owners() {
    let source = "verb tried(dat page: Page, erg n: Int) { if n > 1 { eat(page: dat page); } }";
    let faults = faults_after(source, without_end);
    let differs = BodyFaultKind::HoldingDiffers(LocalId(0));
    assert!(
        matches!(faults.as_slice(), [(Site::Block(_), kind)] if *kind == differs),
        "{faults:?}"
    );
}

/// REQ-CG-0103
#[test]
fn a_payload_is_there_only_where_the_enum_was_asked() {
    let source = r#"
verb tried(dat shape: Shape) -> Int {
    return case dat shape { Shape.Sheet(front, _) => front.size, _ => 0, };
}
"#;
    let early = faults_after(source, |body| {
        let mut operands = body.blocks.iter().flat_map(|block| &block.statements);
        let front = operands.find_map(|statement| match &statement.kind {
            StatementKind::Assign { value: Rvalue::Use(Operand::HandedOver(front)), .. } => {
                Some(front.clone())
            }
            _ => None,
        });
        let kind = StatementKind::End(front.expect("the arm takes the page"));
        let source = body.blocks[0].terminator.source;
        body.blocks[0].statements.push(Statement { kind, source });
    });
    let unknown = BodyFaultKind::UnknownVariant(LocalId(1));
    assert!(
        early.iter().any(|(site, kind)| {
            matches!(site, Site::Statement(BlockId(0), _)) && *kind == unknown
        }),
        "{early:?}"
    );
}

/// REQ-CG-0112, REQ-CLEAN-0039
#[test]
fn an_element_whose_end_acts_never_leaves_alone() {
    let source = "verb tried(dat pages: Array[Page, 2], dat page: Page) { pages[0] = page; }";
    let mut expected = None;
    let faults = faults_after(source, |body| {
        let (block, place, element) = ends_of(body).remove(0);
        let held = element.slot(body).expect("an element has a type");
        let taken = LocalId(body.locals.len());
        let span = body.locals[1].span;
        let role = Some(Role::Erg);
        body.locals.push(Local { kind: LocalKind::Temporary, ty: held.ty, role, span });
        let value = Rvalue::Use(Operand::HandedOver(element.clone()));
        let source = body.blocks[block].statements[place].source;
        let instead = [
            StatementKind::StorageLive(taken),
            StatementKind::Assign { target: Place::whole(taken), value },
            StatementKind::End(Place::whole(taken)),
            StatementKind::StorageDead(taken),
        ];
        let instead = instead.map(|kind| Statement { kind, source });
        body.blocks[block].statements.splice(place..=place, instead);
        expected = Some([
            (Site::Statement(BlockId(block), place + 1), BodyFaultKind::NotHeldFor(held)),
            (Site::Statement(BlockId(block), place + 4), BodyFaultKind::StillHeld(element)),
        ]);
    });
    assert_eq!(Some(faults.as_slice()), expected.as_ref().map(<[_; 2]>::as_slice));
}

/// REQ-CG-0112
#[test]
fn a_view_takes_another_value_without_an_end() {
    let source = "verb tried(dat page: Page) -> Int { abs view = ref page; return view.size; }";
    let again = faults_after(source, |body| {
        let statements = &mut body.blocks[0].statements;
        let assigned = statements
            .iter()
            .position(|statement| matches!(statement.kind, StatementKind::Assign { .. }));
        let assigned = assigned.expect("the view is given what it observes");
        statements.insert(assigned, statements[assigned].clone());
    });
    assert_eq!(again, []);
}

/// REQ-CG-0115, REQ-STD-0023
#[test]
fn a_block_is_freed_when_nothing_is_left_in_its_box() {
    let source = "verb tried(dat pair: Boxed[Pair]) -> Page { return pair.left; }";
    let pair = LocalId(1);
    let taken = faults_after(source, without_end);
    let [(site, BodyFaultKind::StillHeld(left))] = taken.as_slice() else {
        panic!("the other page is left: {taken:?}")
    };
    let freed = Site::Statement(BlockId(0), 1);
    assert_eq!((*site, left.to_string()), (freed, "_1.contents.right".to_owned()));

    let kept = faults_after(source, |body| {
        body.blocks[0].statements.retain(|action| !matches!(action.kind, StatementKind::Free(_)));
    });
    let returned = Site::Terminator(BlockId(0));
    assert_eq!(kept, [(returned, BodyFaultKind::StillHeld(Place::whole(pair)))]);

    let whole = faults_after(source, |body| {
        body.blocks[0].statements[2].kind = StatementKind::End(Place::whole(pair));
    });
    assert_eq!(whole, [(Site::Statement(BlockId(0), 2), BodyFaultKind::NoValue(pair))]);
}

/// REQ-CG-0115, REQ-STD-0021
#[test]
fn a_box_that_is_whole_is_not_freed_and_its_contents_never_leave() {
    let source = "verb tried(dat pair: Boxed[Pair]) { println(int: pair.left.size); }";
    let pair = LocalId(0);
    let whole = faults_after(source, |body| {
        let (block, place, _) = ends_of(body).remove(0);
        body.blocks[block].statements[place].kind = StatementKind::Free(Place::whole(pair));
    });
    let ended = Site::Statement(BlockId(1), 0);
    assert_eq!(whole, [(ended, BodyFaultKind::NoValue(pair))]);

    let source = "verb tried(dat pair: Boxed[Pair]) -> Page { return pair.left; }";
    let faults = faults_after(source, |body| {
        let StatementKind::Assign { value: Rvalue::Use(operand), .. } =
            &mut body.blocks[0].statements[0].kind
        else {
            panic!("the first action takes the page")
        };
        let Operand::HandedOver(place) = operand else { panic!("the page is handed over") };
        place.path.pop();
    });
    let taken = Site::Statement(BlockId(0), 0);
    let kept = |fault: &(Site, BodyFaultKind)| matches!(fault, (site, BodyFaultKind::NotHeldFor(_)) if *site == taken);
    assert!(faults.iter().any(kept), "{faults:?}");
}

/// REQ-CG-0116
#[test]
fn only_an_enum_without_a_payload_is_read() {
    let read = |body: &mut Body| {
        let StatementKind::Assign { value: Rvalue::Use(operand), .. } =
            &mut body.blocks[0].statements[0].kind
        else {
            panic!("the first action takes the shape")
        };
        *operand = Operand::Read(Place::whole(LocalId(1)));
    };
    let plain = "enum Side { Left, Right } verb tried(dat side: Side) -> Side { return side; }";
    assert_eq!(faults_after(plain, read), []);

    let source = "verb tried(dat shape: Shape) -> Shape { return shape; }";
    let faults = faults_after(source, read);
    let taken = Site::Statement(BlockId(0), 0);
    let refused = |fault: &(Site, BodyFaultKind)| matches!(fault, (site, BodyFaultKind::ReadOfParticipant(_)) if *site == taken);
    assert!(faults.iter().any(refused), "{faults:?}");
}

/// REQ-STD-0022, REQ-CG-0112
#[test]
fn the_parts_of_a_box_are_still_there_where_it_got_no_block() {
    let source = "meta effect(\"allocation\")
verb tried(dat left: Page, dat right: Page) -> Result[Boxed[Pair], BoxedError] {
    return box(value: dat Pair { left: left, right: right, });
}";
    let refused = BlockId(2);
    let ended = |body: &Body| {
        let ends = ends_of(body).into_iter().map(|(block, _, place)| (BlockId(block), place));
        ends.collect::<Vec<_>>()
    };
    let (left, right) = (Place::whole(LocalId(1)), Place::whole(LocalId(2)));
    let kept = faults_after(source, |body| {
        assert_eq!(ended(body), [(refused, right.clone()), (refused, left.clone())]);
        body.blocks[refused.0].statements.pop();
    });
    assert_eq!(kept, [(Site::Block(BlockId(1)), BodyFaultKind::HoldingDiffers(left.local))]);

    let twice = faults_after(source, |body| {
        let end = body.blocks[refused.0].statements[0].clone();
        body.blocks[1].statements.push(end);
    });
    assert_eq!(twice, [(Site::Statement(BlockId(1), 0), BodyFaultKind::NoValue(LocalId(2)))]);
}
