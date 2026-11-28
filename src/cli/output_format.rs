//! The `--format <name>` option of the commands that report results (ADR-0127).

/// How a command writes its result. `Human` is the default text; `Json` is
/// one machine-readable document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum OutputFormat {
    #[default]
    Human,
    Json,
}

impl OutputFormat {
    fn from_name(name: &str) -> Result<Self, String> {
        match name {
            "human" => Ok(Self::Human),
            "json" => Ok(Self::Json),
            _ => Err(format!("unsupported output format `{name}`; expected `human` or `json`")),
        }
    }
}

/// Parses `--format <name>`. Returns whether `argument` was the format option;
/// a missing value, an unknown name or a second `--format` is an error. The
/// value is the next argument.
pub(super) fn parse_format_option(
    argument: &str,
    arguments: &mut impl Iterator<Item = String>,
    format: &mut Option<OutputFormat>,
) -> Result<bool, String> {
    if argument != "--format" {
        return Ok(false);
    }
    let name = arguments.next().ok_or_else(|| "missing value after `--format`".to_owned())?;
    let selected = OutputFormat::from_name(&name)?;
    if format.replace(selected).is_some() {
        return Err("duplicate `--format` option".to_owned());
    }
    Ok(true)
}
