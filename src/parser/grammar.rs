use crate::ast::Program;
use crate::lexer::Token;

use super::state::{ParseError, Parser};

/// Parses the tokens of one source file. REQ-CG-0048: every node of the program has an identity
/// that its owner gave to it alone.
pub fn parse(tokens: Vec<Token>) -> Result<Program, ParseError> {
    let program = Parser::new(tokens).parse()?;
    program.assert_node_identities("after parsing");
    Ok(program)
}
