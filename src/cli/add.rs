use std::path::Path;

use crate::cli::terminal_output::{errln, outln};
use crate::configuration::{AddRequest, add_dependency};
use crate::packages::registry::{IndexSource, OfflineIndexSource, ReaderIndexSource};

use super::lock::report_lock_error;

/// `actus add <owner>/<name>[@<requirement>] [--as <local name>] [--registry
/// <name>] [--offline]`: adds a registry dependency to `Actus.toml` and writes
/// the lockfile.
pub(super) fn add_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let (request, offline) = match parse_options(&mut arguments) {
        Ok(parsed) => parsed,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let Some(manifest) = crate::configuration::manifest_path_in_directory(Path::new(".")) else {
        errln!("error: cannot find `Actus.toml` in the current project");
        return 1;
    };
    let source: &dyn IndexSource = if offline { &OfflineIndexSource } else { &ReaderIndexSource };
    match add_dependency(&manifest, &request, source) {
        Ok(report) => {
            outln!("added `{}` to `{}`", report.line, manifest.display());
            outln!("updated `{}`", report.lock.path.display());
            for moved in &report.lock.moved_from_yanked {
                outln!("{moved}");
            }
            0
        }
        Err(error) => report_lock_error(error, &manifest.with_file_name("Actus.lock")),
    }
}

fn parse_options(
    arguments: &mut impl Iterator<Item = String>,
) -> Result<(AddRequest, bool), String> {
    let mut package = None;
    let mut local_name = None;
    let mut registry = None;
    let mut offline = false;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--as" => local_name = Some(option_value(arguments, "--as")?),
            "--registry" => registry = Some(option_value(arguments, "--registry")?),
            _ if super::input::parse_offline_option(&argument, &mut offline)? => {}
            _ if package.is_none() && !super::input::is_option_like(&argument) => {
                package = Some(argument);
            }
            _ => return Err(super::input::argument_error("add", &argument)),
        }
    }
    let package =
        package.ok_or_else(|| "`actus add` needs `<owner>/<name>[@<requirement>]`".to_owned())?;
    let (package, requirement) = match package.split_once('@') {
        Some((package, requirement)) => (package.to_owned(), Some(requirement.to_owned())),
        None => (package, None),
    };
    Ok((AddRequest { package, requirement, local_name, registry }, offline))
}

fn option_value(
    arguments: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<String, String> {
    arguments.next().ok_or_else(|| format!("missing value after `{option}`"))
}
