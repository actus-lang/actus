//! The functions that bodies become.

use target_lexicon::PointerWidth;

use crate::codegen::{BackendBlock, BackendFunction, BackendInstruction};
use crate::semantic::JudgedBodies;

use super::super::declarations::{SharedDeclarations, scalar_external_symbols};
use super::super::functions::verb_symbols;
use super::super::layout::ProgramLayouts;
use super::super::lowered_callees::LoweredCallees;
use super::{BodyUnit, lower_bodies};
use crate::codegen::{BackendContractError, SymbolKind};
use crate::runtime::{BUFFER_DROP_SYMBOL, SECURE_ZERO_SYMBOL};

/// The functions of the verbs of `source`.
fn functions(source: &str) -> Result<Vec<BackendFunction>, BackendContractError> {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "lex the program: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("parse the program");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    let analysis = crate::semantic::analyze_accepted(&program, &JudgedBodies::default())
        .expect("accept the program");
    let package = crate::modules::aggregation::registry::STANDALONE_PACKAGE_IDENTITY;
    let module = crate::modules::aggregation::registry::standalone_module_path();
    let layouts = ProgramLayouts::new(&program, "unit", package, module, PointerWidth::U64);
    let declarations = SharedDeclarations::new("unit", &analysis.program, &layouts)?;
    let externals = declarations.externals.iter().map(|(external, _)| *external);
    let externals = scalar_external_symbols("unit", &externals.collect::<Vec<_>>(), None)?;
    let symbols = verb_symbols("unit", &declarations, None)?;
    let callees = LoweredCallees::of_declarations(&declarations, &symbols, &externals, &layouts);
    let unit = BodyUnit { namespace: "unit", layouts: &layouts, callees: &callees };
    lower_bodies(&unit, &analysis, &declarations, symbols)
}

/// The function of the only verb of `source`.
fn function(source: &str) -> BackendFunction {
    let mut functions = functions(source).expect("lower the verb");
    assert_eq!(functions.len(), 1);
    functions.remove(0)
}

fn all(
    function: &BackendFunction,
    wanted: impl Fn(&BackendInstruction) -> bool,
) -> Vec<&BackendInstruction> {
    let instructions = function.blocks.iter().flat_map(|block| &block.instructions);
    instructions.filter(|instruction| wanted(instruction)).collect()
}

/// REQ-CG-0117
#[test]
fn a_body_without_a_choice_is_one_block() {
    let called = "verb one(erg number: Int) -> Int { return number; }
verb both(erg number: Int) -> Int { erg first = one(number: number); return first + one(number: 2); }";
    let functions = functions(called).expect("lower the verbs");
    let blocks = functions.iter().map(|function| function.blocks.len()).collect::<Vec<_>>();
    assert_eq!(blocks, [1, 1]);
    let calls = all(&functions[1], |made| matches!(made, BackendInstruction::Call { .. }));
    assert_eq!(calls.len(), 2);
}

/// REQ-CG-0118
#[test]
fn only_what_a_later_action_needs_is_brought() {
    let function = function(
        "verb pick(erg kept: Int, erg gone: Int) -> Int {
    erg chosen = 0;
    if gone > 1 { chosen = 1; } else { chosen = 2; }
    return chosen + kept;
}",
    );
    let joined = |block: &&BackendBlock| !block.parameters.is_empty();
    let joined = function.blocks.iter().filter(joined).collect::<Vec<_>>();
    let [meeting] = joined.as_slice() else { panic!("one block where ways meet: {joined:?}") };
    assert_eq!(meeting.parameters.len(), 2, "`chosen` and `kept`");
    let jumps = all(&function, |made| matches!(made, BackendInstruction::Jump { .. }));
    assert_eq!(jumps.len(), 2);
}

/// REQ-CG-0118
#[test]
fn a_loop_brings_what_its_turns_change_and_read() {
    let function = function(
        "verb sum(erg limit: Int) -> Int {
    erg total = 0;
    erg index = 0;
    loop { if index == limit { break; } total = total + index; index = index + 1; }
    return total;
}",
    );
    let brought = function.blocks.iter().map(|block| block.parameters.len()).max();
    assert_eq!(brought, Some(3), "`limit`, `total` and `index`");
}

/// REQ-CG-0119
#[test]
fn a_lent_word_goes_back_on_every_way_out() {
    let function = function(
        "verb raise(ins number: Int, erg limit: Int) -> Int {
    if number > limit { return 0; }
    number = number + 1;
    return 1;
}",
    );
    let loads = all(&function, |made| matches!(made, BackendInstruction::ScalarLoanLoad { .. }));
    let stores = all(&function, |made| matches!(made, BackendInstruction::ScalarLoanStore { .. }));
    let returns = all(&function, |made| matches!(made, BackendInstruction::Return { .. }));
    assert_eq!((loads.len(), stores.len(), returns.len()), (1, 2, 2));
}

/// REQ-CG-0066, REQ-CG-0067
#[test]
fn a_written_number_is_cast_where_it_is_written() {
    let function = function(
        "verb number(erg given: Int) -> u8 { erg written = 200i32 as u8; return written +% given as u8; }",
    );
    let casts = all(&function, |made| matches!(made, BackendInstruction::IntegerCast { .. }));
    assert_eq!(casts.len(), 1);
}

/// How many instructions of `function` are `wanted`.
fn count(function: &BackendFunction, wanted: impl Fn(&BackendInstruction) -> bool) -> usize {
    all(function, wanted).len()
}

fn is_slot(instruction: &BackendInstruction) -> bool {
    matches!(instruction, BackendInstruction::FrameSlot { .. })
}

fn is_copy(instruction: &BackendInstruction) -> bool {
    matches!(instruction, BackendInstruction::MemoryCopy { .. })
}

/// The number of bytes of each place that `function` makes zero.
fn zeroed(function: &BackendFunction) -> Vec<u32> {
    let instructions = function.blocks.iter().flat_map(|block| &block.instructions);
    let sizes = instructions.filter_map(|instruction| match instruction {
        BackendInstruction::StorageZero { size, .. } => Some(*size),
        _ => None,
    });
    sizes.collect()
}

/// REQ-CG-0121
#[test]
fn the_places_of_a_body_are_there_from_its_beginning() {
    let source = "struct Point { erg x: i64, erg y: i64, }
verb last(erg count: i64) -> i64 {
    erg sum: i64 = 0;
    loop {
        if sum >= count { break; }
        erg point = Point { x: sum, y: 2, };
        sum = point.x + point.y;
    }
    return sum;
}";
    let function = function(source);
    assert!(function.blocks.len() > 1, "a loop has blocks");
    assert_eq!(count(&function, is_slot), 1, "one place for every turn");
    assert!(is_slot(&function.blocks[0].instructions[0]), "the first block has it");
}

/// REQ-CG-0122
#[test]
fn a_result_is_made_where_the_caller_takes_it() {
    let source = "struct Point { erg x: i64, erg y: i64, }
verb made(erg x: i64) -> Point { return Point { x: x, y: 1, }; }
verb taken() -> i64 { erg point = made(x: 4); return point.y; }
verb next(abs point: Point) -> Point { return Point { x: point.y, y: point.x, }; }
verb again() -> i64 { erg point = made(x: 4); point = next(point: abs point); return point.y; }";
    let functions = functions(source).expect("lower the verbs");
    let is_address =
        |made: &BackendInstruction| matches!(made, BackendInstruction::ReturnSlotAddress { .. });
    let copies = functions.iter().map(|function| count(function, is_copy)).collect::<Vec<_>>();
    assert_eq!(copies, [0, 0, 0, 1], "only `next` still reads the place of its result");
    let slots = functions.iter().map(|function| count(function, is_slot)).collect::<Vec<_>>();
    assert_eq!(slots, [0, 1, 0, 2]);
    let addresses = functions.iter().map(|function| count(function, is_address));
    assert_eq!(addresses.collect::<Vec<_>>(), [1, 0, 1, 0]);
    let given_back = |made: &BackendInstruction| {
        matches!(made, BackendInstruction::Return { value: Some(_), .. })
    };
    assert_eq!(count(&functions[0], given_back), 0, "the place has the result");
}

/// REQ-CG-0123
#[test]
fn bytes_that_no_part_covers_are_zero() {
    let declared = "struct Full { erg x: i64, erg y: i64, }
struct Gap { erg x: u8, erg y: i64, }
enum Choice { Nothing, Number(i64), }
";
    let after = |made: &str| {
        let function = function(&format!("{declared}verb make() {{ erg made = {made}; }}"));
        zeroed(&function)
    };
    assert_eq!(after("Full { x: 1, y: 2, }"), [0u32; 0]);
    assert_eq!(after("Gap { x: 1, y: 2, }"), [16]);
    assert_eq!(after("Choice.Nothing"), [16]);
    assert_eq!(after("Array[u16, 5]()"), [10]);
}

/// REQ-CG-0121
#[test]
fn a_value_that_takes_its_own_parts_is_made_beside_them() {
    let source = "struct Point { erg x: i64, erg y: i64, }
struct Line { erg from: Point, erg to: Point, }
verb turn(erg line: Line) -> i64 {
    line = Line { from: line.to, to: line.from, };
    return line.from.x;
}";
    let function = function(source);
    assert_eq!(count(&function, is_slot), 1, "a place beside the one of the caller");
    assert_eq!(count(&function, is_copy), 3, "two parts, and the whole value");
}

/// How many calls of the runtime function `symbol` are in `function`.
fn calls_of(function: &BackendFunction, symbol: &str) -> usize {
    count(
        function,
        |instruction| matches!(instruction, BackendInstruction::Call { callee, .. } if callee.as_str() == symbol),
    )
}

/// REQ-CG-0125
#[test]
fn a_type_has_one_function_that_ends_its_values() {
    let source = "struct Page { erg title: Buffer, erg body: Buffer, }
struct Book { erg first: Page, erg last: Page, erg name: Buffer, }
verb shelf(dat one: Book, dat other: Book, dat page: Page) { }
verb lamp(dat book: Book) { }";
    let functions = functions(source).expect("lower the verbs");
    let ends = functions.iter().filter(|function| function.symbol.kind() == SymbolKind::Cleanup);
    let ends = ends.map(|function| calls_of(function, BUFFER_DROP_SYMBOL)).collect::<Vec<_>>();
    assert_eq!(ends, [2, 1], "a page has two buffers, and a book one beside its pages");
    assert!(functions[..2].iter().all(|verb| calls_of(verb, BUFFER_DROP_SYMBOL) == 0));
}

/// REQ-CLEAN-0078, REQ-CLEAN-0108
#[test]
fn a_secret_is_wiped_wherever_it_leaves() {
    let declared = "meta repr(C)
meta zero_on_drop
struct Key { a: u64, b: u64, }
struct Holder { erg key: Key, erg n: Int, }
verb key() -> Key { return Key { a: 1, b: 2, }; }
";
    let wiped = |body: &str| {
        let functions = functions(&format!("{declared}{body}")).expect("lower the verbs");
        functions.iter().map(|function| calls_of(function, SECURE_ZERO_SYMBOL)).sum::<usize>()
    };
    assert_eq!(wiped(""), 0, "the caller has the key");
    assert_eq!(wiped("verb seen(abs key: Key) -> u64 { return key.a; }"), 0);
    assert_eq!(wiped("verb ended(dat key: Key) { }"), 1);
    assert_eq!(wiped("verb given(dat key: Key) -> Key { return key; }"), 1);
    assert_eq!(
        wiped("verb held(dat key: Key) -> Holder { return Holder { key: key, n: 1, }; }"),
        1
    );
    assert_eq!(wiped("verb moved(dat key: Key) -> u64 { erg next = key; return next.b; }"), 2);
    assert_eq!(wiped("verb kept(dat holder: Holder) { }"), 1);
}

/// A participant becomes a dynamic object where a verb takes one, and an object is given on as it
/// is.
/// REQ-CG-0012, REQ-CG-0013
#[test]
fn a_dynamic_object_is_made_once() {
    let source = "struct Page { erg size: Int, }
role Sized { verb size(abs self: Self) -> Int; verb grow(ins self: Self); }
perform Sized for Page {
    verb size(abs self: Page) -> Int { return self.size; }
    verb grow(ins self: Page) { self.size += 1; }
}
verb one(abs page: Page) -> Int { return two(value: abs page); }
verb two(abs value: dynamic Sized) -> Int { return three(value: abs value); }
verb three(abs value: dynamic Sized) -> Int { return size(self: abs value); }";
    let functions = functions(source).expect("lower the verbs");
    let count = |wanted: fn(&BackendInstruction) -> bool| {
        functions.iter().map(|function| all(function, wanted).len()).collect::<Vec<_>>()
    };
    let made = count(
        |made| matches!(made, BackendInstruction::DynamicObjectConstruct { slots, .. } if slots.len() == 2),
    );
    assert_eq!(made, [0, 0, 1, 0, 0], "the methods come before the verbs");
    let called = count(|made| matches!(made, BackendInstruction::DynamicCall { slot: 1, .. }));
    assert_eq!(called, [0, 0, 0, 0, 1], "`grow` has the slot before `size`");
}

/// A role without methods has an object all the same: its table is empty.
/// REQ-CG-0012
#[test]
fn a_role_without_methods_has_an_empty_table() {
    let source = "struct Page { erg size: Int, }
role Mark { }
perform Mark for Page { }
verb seen(abs value: dynamic Mark) -> Int { return 3; }
verb given(abs page: Page) -> Int { return seen(value: abs page); }";
    let functions = functions(source).expect("lower the verbs");
    let is_empty = |made: &BackendInstruction| matches!(made, BackendInstruction::DynamicObjectConstruct { slots, .. } if slots.is_empty());
    assert_eq!(all(&functions[1], is_empty).len(), 1);
    assert!(all(&functions[0], |made| matches!(made, BackendInstruction::Trap { .. })).is_empty());
}

/// A scalar is no dynamic object, so nothing makes one of a role that only scalars perform.
/// REQ-CG-0012, REQ-TYPE-0049
#[test]
fn a_body_whose_object_is_never_made_is_a_trap() {
    let source = "role Sized { verb size(abs self: Self) -> Int; }
perform Sized for Int { verb size(abs self: Int) -> Int { return self; } }
verb seen(abs value: dynamic Sized) -> Int { return size(self: abs value); }";
    let functions = functions(source).expect("lower the verbs");
    let [block] = functions[1].blocks.as_slice() else { panic!("one block") };
    let [BackendInstruction::Trap { reason, .. }] = block.instructions.as_slice() else {
        panic!("one trap: {:?}", block.instructions)
    };
    assert_eq!(reason, "no program makes a dynamic object of the role `Sized`");
}
