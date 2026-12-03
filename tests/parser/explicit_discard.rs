//! `drop(name);` releases a binding and `drop(call);` discards the result of a call explicitly
//! (REQ-TYPE-0020, REQ-CLEAN-0034).

use actus::ast::{Expr, Stmt, TopLevelDecl, explicit_discard_operand};
use actus::lexer::scan;
use actus::parser::parse;

fn main_statements(body: &str) -> Vec<Stmt> {
    let source = format!("verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    let TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!("expected a verb") };
    verb.body.statements.clone()
}

fn parses(body: &str) -> bool {
    let source = format!("verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).is_ok()
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn drop_of_a_call_is_an_expression_statement_with_the_call_as_operand() {
    let statements = main_statements("drop(load(path: abs name));");
    let Stmt::Expression { expression, .. } = &statements[0] else {
        panic!("expected an expression statement, found {:?}", statements[0])
    };
    let operand = explicit_discard_operand(expression).expect("an explicit discard");
    assert!(matches!(operand, Expr::Call { callee, .. } if callee == "load"));
}

/// REQ-TYPE-0020, REQ-CLEAN-0034, BUG-0155
#[test]
fn drop_of_a_binding_stays_the_drop_statement() {
    let statements = main_statements("drop(buffer);");
    assert!(matches!(&statements[0], Stmt::Drop { name, .. } if name == "buffer"));
}

/// REQ-TYPE-0020, BUG-0155
#[test]
fn only_a_fresh_value_is_a_value_that_drop_accepts() {
    assert!(parses("drop(load());"));
    assert!(parses("drop(Result[Int, Int].Ok(1));"));
    assert!(parses("drop(Holder { bytes: Buffer[8], });"));
    assert!(parses("drop(Buffer[8]);"));
    assert!(!parses("drop(1);"));
    assert!(!parses("drop(record.field);"));
    assert!(!parses("drop(load() + 1);"));
    assert!(!parses("drop(load())"));
}
