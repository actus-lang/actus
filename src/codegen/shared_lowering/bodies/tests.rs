//! The functions that bodies of scalars become.

use target_lexicon::PointerWidth;

use crate::codegen::{BackendBlock, BackendFunction, BackendInstruction};
use crate::semantic::JudgedBodies;

use super::super::declarations::{SharedDeclarations, scalar_external_symbols};
use super::super::functions::verb_symbols;
use super::super::layout::ProgramLayouts;
use super::super::lowered_callees::LoweredCallees;
use super::{BodyUnit, lower_bodies};
use crate::codegen::BackendContractError;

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
    let unit = BodyUnit { layouts: &layouts, callees: &callees };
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
