use crate::cli::terminal_output::{errln, outln};
use crate::packages::registry::{CatalogEntry, DEFAULT_REGISTRY_URL, read_catalog};

/// The words and the registry of `actus search` or `actus info`.
struct CatalogRequest {
    words: Vec<String>,
    registry: String,
}

/// `actus search <word>... [--registry <name or URL>]`: prints the packages of
/// the registry's catalog that match every word, best match first, one per
/// line: the name, the version and the description (ADR-0144 rule S4).
///
/// REQ-CLI-0025
pub(super) fn search_command(arguments: impl Iterator<Item = String>) -> i32 {
    let request = match parse_request("search", arguments) {
        Ok(request) if request.words.is_empty() => {
            errln!("error: `actus search` needs at least one word to search for");
            return 2;
        }
        Ok(request) => request,
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    match read_catalog(&request.registry) {
        Ok(catalog) => {
            let matches = catalog.search(&request.words);
            if matches.is_empty() {
                outln!("no package of {} matches", request.registry);
            }
            for entry in matches {
                outln!("{}", search_line(entry));
            }
            0
        }
        Err(error) => {
            errln!("error: {error}");
            1
        }
    }
}

/// `actus info <owner>/<name> [--registry <name or URL>]`: prints the catalog
/// entry of one package, one fact per line (ADR-0144 rule S8).
///
/// REQ-CLI-0027
pub(super) fn info_command(arguments: impl Iterator<Item = String>) -> i32 {
    let request = match parse_request("info", arguments) {
        Ok(request) if request.words.len() == 1 => request,
        Ok(_) => {
            errln!("error: `actus info` takes one package name, `<owner>/<name>`");
            return 2;
        }
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    let name = &request.words[0];
    match read_catalog(&request.registry) {
        Ok(catalog) => match catalog.find(name) {
            Some(entry) => {
                for line in info_lines(entry) {
                    outln!("{line}");
                }
                0
            }
            None => {
                errln!("error: the catalog of {} does not hold `{name}`", request.registry);
                1
            }
        },
        Err(error) => {
            errln!("error: {error}");
            1
        }
    }
}

/// The positional words and `--registry` of the command. `--offline` is
/// refused: the catalog is read from the registry.
fn parse_request(
    command: &str,
    mut arguments: impl Iterator<Item = String>,
) -> Result<CatalogRequest, String> {
    let mut words = Vec::new();
    let mut registry = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--registry" if registry.is_some() => {
                return Err("duplicate `--registry` option".to_owned());
            }
            "--registry" => {
                registry =
                    Some(arguments.next().ok_or("missing value after `--registry`".to_owned())?);
            }
            "--offline" => {
                return Err(format!(
                    "`--offline` does not allow `actus {command}`: it reads the catalog of a registry"
                ));
            }
            _ if super::input::is_option_like(&argument) => {
                return Err(super::input::argument_error(command, &argument));
            }
            _ => words.push(argument),
        }
    }
    let registry = match registry {
        None => DEFAULT_REGISTRY_URL.to_owned(),
        Some(value) => super::login::registry_base_url(&value, std::path::Path::new("Actus.toml"))?,
    };
    Ok(CatalogRequest { words, registry })
}

fn search_line(entry: &CatalogEntry) -> String {
    match entry.description.as_deref() {
        Some(description) => {
            format!("{} {}  {}", entry.name, entry.version, printable(description))
        }
        None => format!("{} {}", entry.name, entry.version),
    }
}

fn info_lines(entry: &CatalogEntry) -> Vec<String> {
    let others: Vec<&str> =
        entry.versions.iter().map(String::as_str).filter(|v| *v != entry.version).collect();
    let list = |items: &[&str]| if items.is_empty() { "none".to_owned() } else { items.join(", ") };
    let effects: Vec<&str> = entry.effects.iter().map(String::as_str).collect();
    let mut lines = vec![format!("name: {}", entry.name)];
    if let Some(description) = &entry.description {
        lines.push(format!("description: {}", printable(description)));
    }
    lines.push(format!("version: {}", entry.version));
    lines.push(format!("other versions: {}", list(&others)));
    lines.push(format!("runtime: {}", entry.runtime));
    lines.push(format!("effects: {}", list(&effects)));
    if let Some(repository) = &entry.repository {
        lines.push(format!("repository: {}", printable(repository)));
    }
    lines.push(format!("add: actus add {}", entry.name));
    lines
}

/// The text of an author with every control character shown as a space, so a
/// catalog cannot move the cursor or recolor the terminal.
fn printable(text: &str) -> String {
    text.chars().map(|character| if character.is_control() { ' ' } else { character }).collect()
}
