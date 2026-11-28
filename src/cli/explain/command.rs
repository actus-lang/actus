use crate::cli::output_format::{OutputFormat, parse_format_option};
use crate::cli::terminal_output::{errln, outln};
use crate::diagnostics::{CatalogEntry, DiagnosticCode, catalog_entry};
use serde::Serialize;

use super::plain_text::plain_text;

struct ExplainOptions {
    code: String,
    format: OutputFormat,
}

pub(in crate::cli) fn explain_command(arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_arguments(arguments) {
        Ok(options) => options,
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    let entry = match find_entry(&options.code) {
        Ok(entry) => entry,
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    match options.format {
        OutputFormat::Human => outln!("{}", plain_text(entry.markdown())),
        OutputFormat::Json => return print_json(&entry),
    }
    0
}

fn parse_arguments(mut arguments: impl Iterator<Item = String>) -> Result<ExplainOptions, String> {
    let mut code = None;
    let mut format = None;
    while let Some(argument) = arguments.next() {
        if parse_format_option(&argument, &mut arguments, &mut format)? {
            continue;
        }
        if crate::cli::input::is_option_like(&argument) || code.is_some() {
            return Err(crate::cli::input::argument_error("explain", &argument));
        }
        code = Some(argument);
    }
    let code = code.ok_or_else(|| "missing diagnostic code".to_owned())?;
    Ok(ExplainOptions { code, format: format.unwrap_or_default() })
}

/// The entry for `code`, or the error message that names the argument.
fn find_entry(code: &str) -> Result<CatalogEntry, String> {
    let digits = code.strip_prefix('E').unwrap_or("");
    if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!(
            "`{code}` is not a diagnostic code; expected `E` followed by four digits, as in `E1140`"
        ));
    }
    if let Some(entry) = catalog_entry(code) {
        return Ok(entry);
    }
    if DiagnosticCode::RETIRED.iter().any(|retired| retired.as_str() == code) {
        return Err(format!(
            "`{code}` is a retired code: the compiler no longer reports it, and it has no entry"
        ));
    }
    Err(format!("no entry for `{code}`"))
}

#[derive(Serialize)]
struct ExplainDocument<'a> {
    schema_version: u32,
    command: &'static str,
    code: &'a str,
    title: &'a str,
    markdown: &'a str,
}

fn print_json(entry: &CatalogEntry) -> i32 {
    let document = ExplainDocument {
        schema_version: 1,
        command: "explain",
        code: entry.code(),
        title: entry.title(),
        markdown: entry.markdown(),
    };
    match serde_json::to_string_pretty(&document) {
        Ok(output) => outln!("{output}"),
        Err(error) => {
            errln!("error: cannot serialize the entry of `{}`: {error}", entry.code());
            return 1;
        }
    }
    0
}
