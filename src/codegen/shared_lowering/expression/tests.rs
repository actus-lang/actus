//! Unit tests of the expression lowering: what it refuses to lower.

use std::collections::BTreeMap;

use super::SharedExpressionProvider;
use crate::ast::{Expr, Program, Stmt, TopLevelDecl, VerbDecl};
use crate::codegen::body::BackendExpressionProvider;
use crate::codegen::shared_lowering::dynamic_dispatch::DynamicDispatch;
use crate::codegen::shared_lowering::{ProgramLayouts, lower_program_to_backend_module};
use crate::codegen::{BackendContractError, BackendInstruction, SymbolIdentity, SymbolKind};
use crate::lexer::scan;
use crate::parser::parse;

const TRY_PROGRAM: &str = "verb load() -> Result[Int, Int] { return Result[Int, Int].Ok(7); }\nverb main() -> Result[Int, Int] {\n    erg value = load()?;\n    return Result[Int, Int].Ok(value);\n}\n";

fn parsed(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "fixture should lex: {errors:?}");
    parse(tokens).expect("fixture should parse")
}

fn main_verb(program: &Program) -> &VerbDecl {
    program
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if verb.name == "main" => Some(verb),
            _ => None,
        })
        .expect("the fixture has a `main` verb")
}

/// The `?` expression that initializes `value` in the fixture.
fn try_expression(program: &Program) -> Expr {
    match &main_verb(program).body.statements[0] {
        Stmt::OwnerDecl { initializer: initializer @ Expr::Try { .. }, .. } => initializer.clone(),
        other => panic!("expected an owner declared by a `?`, found {other:?}"),
    }
}

/// REQ-CG-0008
#[test]
fn a_try_handed_to_the_expression_lowering_is_an_internal_error() {
    let program = parsed(TRY_PROGRAM);
    let expression = try_expression(&program);
    let layouts = ProgramLayouts::new(&program, "test", "test", "root");
    let (return_types, return_nominal_types, return_payload_types) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (parameter_modes, parameter_types) = (BTreeMap::new(), BTreeMap::new());
    let (performance_symbols, performance_return_types) = (BTreeMap::new(), BTreeMap::new());
    let (performance_return_nominal_types, external_symbols) = (BTreeMap::new(), BTreeMap::new());
    let dispatch = DynamicDispatch::default();
    let symbol = SymbolIdentity::new("test", SymbolKind::Verb, "main").expect("symbol");
    let mut provider = SharedExpressionProvider::new(
        "test",
        main_verb(&program),
        symbol,
        &layouts,
        &return_types,
        &return_nominal_types,
        &return_payload_types,
        &parameter_modes,
        &parameter_types,
        &performance_symbols,
        &performance_return_types,
        &performance_return_nominal_types,
        &external_symbols,
        None,
        &dispatch,
        None,
    );
    let mut instructions = Vec::new();
    let error = provider
        .lower_expression(&expression, &mut instructions)
        .expect_err("a `?` must not be lowered as a value");
    assert!(matches!(error, BackendContractError::Unsupported(_)), "{error:?}");
    assert!(
        error.to_string().contains("internal error: a `?` outside a statement reached"),
        "unexpected message: {error}"
    );
    assert!(instructions.is_empty(), "nothing is emitted for the refused `?`");
}

/// REQ-CG-0008
#[test]
fn the_statement_lowering_still_lowers_a_try_that_returns_the_error() {
    let program = parsed(TRY_PROGRAM);
    let module = lower_program_to_backend_module("test", &program, None, None)
        .expect("a `?` statement lowers through the statement path");
    let returns = |function: &&crate::codegen::BackendFunction| {
        function
            .blocks
            .iter()
            .flat_map(|block| &block.instructions)
            .filter(|instruction| matches!(instruction, BackendInstruction::Return { .. }))
            .count()
    };
    assert!(
        module.functions.iter().any(|function| returns(&function) >= 2),
        "the verb with the `?` returns on the error path and on the value path"
    );
}
