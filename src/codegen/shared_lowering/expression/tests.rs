//! Unit tests of the expression lowering: what it refuses to lower.

use std::collections::BTreeMap;

use target_lexicon::PointerWidth;

use super::SharedExpressionProvider;
use crate::ast::{Expr, IntrinsicVerb, Program, Stmt, TopLevelDecl, VerbDecl};
use crate::codegen::body::BackendExpressionProvider;
use crate::codegen::shared_lowering::dynamic_dispatch::DynamicDispatch;
use crate::codegen::shared_lowering::external_callees::ExternalCallee;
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

/// Hands `expression` to the expression lowering of the `main` verb of
/// `program`, with no declarations around it, and returns what it answered and
/// the instructions it emitted.
fn lower_alone(
    program: &Program,
    expression: &Expr,
) -> (Result<crate::codegen::BackendValueId, BackendContractError>, Vec<BackendInstruction>) {
    lower_beside(program, expression, &BTreeMap::new())
}

/// [`lower_alone`] with the verbs `external_callees` that are declared without a body.
fn lower_beside(
    program: &Program,
    expression: &Expr,
    external_callees: &BTreeMap<String, ExternalCallee>,
) -> (Result<crate::codegen::BackendValueId, BackendContractError>, Vec<BackendInstruction>) {
    let layouts = ProgramLayouts::new(program, "test", "test", "root", PointerWidth::U64);
    let (return_types, return_nominal_types, return_payload_types) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (parameter_modes, parameter_types) = (BTreeMap::new(), BTreeMap::new());
    let performance_symbols = BTreeMap::new();
    let dispatch = DynamicDispatch::default();
    let symbol = SymbolIdentity::new("test", SymbolKind::Verb, "main").expect("symbol");
    let mut provider = SharedExpressionProvider::new(
        "test",
        main_verb(program),
        symbol,
        None,
        &layouts,
        &return_types,
        &return_nominal_types,
        &return_payload_types,
        &parameter_modes,
        &parameter_types,
        &performance_symbols,
        external_callees,
        None,
        &dispatch,
        None,
    );
    let mut instructions = Vec::new();
    let result = provider.lower_expression(expression, &mut instructions);
    (result, instructions)
}

/// REQ-CG-0008
#[test]
fn a_try_handed_to_the_expression_lowering_is_an_internal_error() {
    let program = parsed(TRY_PROGRAM);
    let expression = try_expression(&program);
    let (result, instructions) = lower_alone(&program, &expression);
    let error = result.expect_err("a `?` must not be lowered as a value");
    assert!(matches!(error, BackendContractError::Unsupported(_)), "{error:?}");
    assert!(
        error.to_string().contains("internal error: a `?` outside a statement reached"),
        "unexpected message: {error}"
    );
    assert!(instructions.is_empty(), "nothing is emitted for the refused `?`");
}

const DOTTED_PROGRAM: &str = "struct Counter { count: Int, }\nverb main() -> Int {\n    erg counter = Counter { count: 1, };\n    return counter.bump();\n}\n";

/// The dotted call that `main` returns in the fixture, as the parser wrote it.
fn dotted_call(program: &Program) -> Expr {
    match main_verb(program).body.statements.last() {
        Some(Stmt::Return { value: Some(value @ Expr::DottedCall { .. }), .. }) => value.clone(),
        other => panic!("expected a returned dotted call, found {other:?}"),
    }
}

/// REQ-CG-0015
#[test]
fn a_dotted_call_handed_to_the_expression_lowering_is_an_internal_error() {
    let program = parsed(DOTTED_PROGRAM);
    let expression = dotted_call(&program);
    let (result, instructions) = lower_alone(&program, &expression);
    let error = result.expect_err("a dotted call must not be lowered");
    assert!(matches!(error, BackendContractError::Unsupported(_)), "{error:?}");
    assert!(
        error.to_string().contains("internal error: a dotted call reached the expression lowering"),
        "unexpected message: {error}"
    );
    assert!(instructions.is_empty(), "nothing is emitted for the refused dotted call");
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

const BOX_PROGRAM: &str = "verb main() -> Int {\n    box();\n    return 0;\n}\n";

/// The call of `box` in [`BOX_PROGRAM`].
fn box_call(program: &Program) -> Expr {
    match &main_verb(program).body.statements[0] {
        Stmt::Expression { expression: call @ Expr::Call { .. }, .. } => call.clone(),
        other => panic!("expected a call, found {other:?}"),
    }
}

/// A call of an intrinsic that nothing performs is an internal error, never a
/// call of a function.
///
/// REQ-TYPE-0043
#[test]
fn an_intrinsic_that_nothing_performs_is_an_internal_error() {
    let program = parsed(BOX_PROGRAM);
    let callees =
        BTreeMap::from([("box".to_owned(), ExternalCallee::Intrinsic(IntrinsicVerb::Box))]);
    let (result, instructions) = lower_beside(&program, &box_call(&program), &callees);
    let error = result.expect_err("nothing performs the call");
    assert!(error.to_string().contains("internal compiler error"), "unexpected message: {error}");
    assert!(instructions.is_empty(), "nothing is emitted for the refused call");
}
