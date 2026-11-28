//! `actus explain <code>`: prints the catalog entry of a diagnostic code
//! (ADR-0123).

mod command;
mod plain_text;

#[cfg(test)]
mod tests;

pub(super) use command::explain_command;
