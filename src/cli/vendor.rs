use std::path::Path;

use crate::cli::terminal_output::{errln, outln};
use crate::configuration::vendor_archives;

use super::lock::report_lock_error;

/// The directory `actus vendor` writes to when none is named.
const DEFAULT_VENDOR_DIRECTORY: &str = "vendor";

/// `actus vendor [dir] [--offline]`: copies the archives of the lockfile into
/// the project and records the directory in `Actus.toml`.
pub(super) fn vendor_command(arguments: impl Iterator<Item = String>) -> i32 {
    let mut directory = None;
    let mut offline = false;
    for argument in arguments {
        let parsed = super::input::parse_offline_option(&argument, &mut offline);
        match parsed {
            Ok(true) => {}
            Ok(false) if directory.is_none() && !super::input::is_option_like(&argument) => {
                directory = Some(argument);
            }
            Ok(false) => {
                errln!("error: {}", super::input::argument_error("vendor", &argument));
                return 2;
            }
            Err(error) => {
                errln!("error: {error}");
                return 2;
            }
        }
    }
    let Some(manifest) = crate::configuration::manifest_path_in_directory(Path::new(".")) else {
        errln!("error: cannot find `Actus.toml` in the current project");
        return 1;
    };
    let directory = directory.unwrap_or_else(|| DEFAULT_VENDOR_DIRECTORY.to_owned());
    let context = crate::packages::registry::RegistryContext::from_environment(offline);
    match vendor_archives(&manifest, &directory, &context) {
        Ok(report) => {
            outln!(
                "vendored {} archives into `{}` ({} already there)",
                report.copied + report.kept,
                report.directory.display(),
                report.kept
            );
            0
        }
        Err(error) => report_lock_error(error, &manifest.with_file_name("Actus.lock")),
    }
}
