use crate::cli::terminal_output::{errln, outln};
use crate::diagnostics::{
    Diagnostic, DiagnosticPhase, STRICT_CONFIGURATION_FAILURE, render_unlocated_diagnostic,
};
use crate::lexer::SourceSpan;
use std::path::Path;

use crate::configuration::{LockReport, LockfileError, UpgradeChange};
use crate::packages::registry::{
    IndexSource, OfflineIndexSource, ReaderIndexSource, RegistryContext,
};

/// What `actus lock` was asked to do.
#[derive(Default)]
struct LockOptions {
    check: bool,
    /// `--upgrade`: `Some(None)` for every dependency, `Some(Some(name))` for one.
    upgrade: Option<Option<String>>,
    offline: bool,
}

pub(super) fn lock_command(mut arguments: impl Iterator<Item = String>) -> i32 {
    let options = match parse_options(&mut arguments) {
        Ok(options) => options,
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
    if options.check {
        return check_lockfile(&manifest);
    }
    let source: &dyn IndexSource =
        if options.offline { &OfflineIndexSource } else { &ReaderIndexSource };
    let lock_path = manifest.with_file_name("Actus.lock");
    let result = match &options.upgrade {
        Some(only) => crate::configuration::upgrade_and_lock(&manifest, only.as_deref(), source)
            .map(|report| {
                print_changes(&report.changes);
                report.lock
            }),
        None => crate::configuration::sync_resolved_lock_with_report(&manifest, source),
    };
    match result {
        Ok(report) => {
            print_report(&report);
            0
        }
        Err(error) => report_lock_error(error, &lock_path),
    }
}

/// The one line per dependency that `--upgrade` looked at.
fn print_changes(changes: &[UpgradeChange]) {
    for change in changes {
        match (&change.to, change.reason) {
            (Some(to), _) => outln!("upgraded `{}`: {} -> {to}", change.local_name, change.from),
            (None, Some(reason)) => {
                outln!("kept `{}` at {}: {reason}", change.local_name, change.from);
            }
            (None, None) => {}
        }
    }
}

/// The line that says the lockfile was written, and a line for each package
/// that moved away from a yanked version.
fn print_report(report: &LockReport) {
    outln!("updated `{}`", report.path.display());
    for moved in &report.moved_from_yanked {
        outln!("{moved}");
    }
}

fn parse_options(arguments: &mut impl Iterator<Item = String>) -> Result<LockOptions, String> {
    let mut options = LockOptions::default();
    let mut arguments = arguments.peekable();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--check" if options.check => return Err("duplicate `--check` option".to_owned()),
            "--check" => options.check = true,
            "--upgrade" if options.upgrade.is_some() => {
                return Err("duplicate `--upgrade` option".to_owned());
            }
            "--upgrade" => {
                let name = arguments.next_if(|next| !next.starts_with('-'));
                options.upgrade = Some(name);
            }
            _ if super::input::parse_offline_option(&argument, &mut options.offline)? => {}
            _ => return Err(super::input::argument_error("lock", &argument)),
        }
    }
    if options.check && options.upgrade.is_some() {
        return Err("`--check` and `--upgrade` cannot be used together".to_owned());
    }
    Ok(options)
}

/// `actus lock --check`: the lockfile against the manifests and the cache.
/// No registry is read, with or without `--offline`.
fn check_lockfile(manifest: &Path) -> i32 {
    let path = manifest.with_file_name("Actus.lock");
    let context = RegistryContext::from_environment(true);
    match crate::configuration::check_lockfile(manifest, &context) {
        Ok(()) => {
            outln!("checked `{}` successfully", path.display());
            0
        }
        Err(error) => report_lock_error(error, &path),
    }
}

/// Prints a lock failure as `<file>: error[E####]: message`, on `Actus.lock`
/// unless the manifest or the environment caused it.
pub(super) fn report_lock_error(error: LockfileError, lock_path: &Path) -> i32 {
    errln!("{}", error.report(lock_path));
    1
}
