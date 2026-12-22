mod block_headers;
mod case;
mod conditional;
mod contracts;
mod cursor;
mod declarations;
mod enums;
mod expressions;
mod fix_suggestions;
mod generics;
mod grammar;
mod metadata;
mod packs;
mod roles;
mod serialization;
mod spans;
mod state;
mod statements;
mod structs;

pub(crate) use fix_suggestions::missing_token_fix;
pub use grammar::parse;
pub(crate) use spans::expression_span;
use state::identifier_text;
pub use state::{ParseError, ParseErrorCode, ParseErrorKind, Parser, ReturnSyntaxFault};

#[cfg(test)]
mod tests;
