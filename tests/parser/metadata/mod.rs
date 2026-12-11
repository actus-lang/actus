use actus::ast::Program;
use actus::lexer::scan;
use actus::parser::{ParseError, parse};

fn parse_source(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).expect("source should parse")
}

fn parse_error(source: &str) -> ParseError {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).expect_err("source should be rejected")
}

mod capability;
mod copy;
mod effect;
mod error_locations;
mod fault;
mod intrinsic;
mod limitless;
mod must_use;
mod repr;
mod stack_limit;
mod syntax;
mod target;
mod test;
mod zero_on_drop;
