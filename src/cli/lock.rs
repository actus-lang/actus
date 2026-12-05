use crate::cli::terminal_output::{errln, outln};
use crate::diagnostics::{
    Diagnostic, DiagnosticPhase, STRICT_CONFIGURATION_FAILURE, render_unlocated_diagnostic,
};
use crate::lexer::SourceSpan;
use std::fs;
use std::path::Path;

use crate::configuration::{ActusLock, LockfileError};

pub(super) fn lock_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let check_only = match parse_options(&mut arguments) {
        Ok(check_only) => check_only,
        Err(error) => {
            errln!("error: {error}");
            return 2;
        }
    };
    let Some(manifest) = crate::configuration::manifest_path_in_directory(Path::new(".")) else {
        let missing = Diagnostic::error(
            STRICT_CONFIGURATION_FAILURE,
            SourceSpan::new(0, 0),
            "cannot find `Actus.toml` in the current project",
        )
        .with_phase(DiagnosticPhase::Configuration);
        errln!("{}", render_unlocated_diagnostic(&missing));
        return 1;
    };
    if check_only {
        return check_lockfile(&manifest);
    }
    match crate::configuration::sync_resolved_lock(&manifest, &crate::registry::ReaderIndexSource) {
        Ok(path) => {
            outln!("updated `{}`", path.display());
            0
        }
        Err(error) => report_lock_error(error, &manifest.with_file_name("Actus.lock")),
    }
}

fn parse_options(arguments: &mut impl Iterator<Item = String>) -> Result<bool, String> {
    let mut check_only = false;
    for argument in arguments {
        if argument != "--check" {
            return Err(super::input::argument_error("lock", &argument));
        }
        if check_only {
            return Err("duplicate `--check` option".to_owned());
        }
        check_only = true;
    }
    Ok(check_only)
}

fn check_lockfile(manifest: &Path) -> i32 {
    let path = manifest.with_file_name("Actus.lock");
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(error) => {
            let failure = LockfileError::new(format!("cannot read `{}`: {error}", path.display()));
            return report_lock_error(failure, &path);
        }
    };
    match ActusLock::parse(&source).and_then(|lock| lock.validate_against_manifest(manifest)) {
        Ok(()) => {
            outln!("checked `{}` successfully", path.display());
            0
        }
        Err(error) => report_lock_error(error, &path),
    }
}

/// Prints a lock failure as `<file>: error[E####]: message`, on `Actus.lock`
/// unless the manifest or the environment caused it.
fn report_lock_error(error: LockfileError, lock_path: &Path) -> i32 {
    errln!("{}", error.report(lock_path));
    1
}
