//! Reads the files the checker examines from a repository directory.
//!
//! Walks are done with `std::fs`, sorted by name, so the order of the files
//! (and so of the report) does not depend on the platform. Paths are made
//! relative to the root and written with `/` on every platform.

use std::fs;
use std::io;
use std::path::Path;

use crate::checks::Inputs;
use crate::records::SourceText;
use crate::untested_list::UNTESTED_LIST_PATH;

/// Whether a repository-relative path is one of the checker's own files,
/// which are not scanned: they contain deliberately wrong fixtures.
pub fn is_checker_file(relative: &str) -> bool {
    relative == "tests/traceability.rs"
        || relative == "tests/traceability_rules.rs"
        || relative.starts_with("tests/traceability/")
}

/// Collects the files under `directory` (relative path `prefix`) for which
/// `wanted` holds, sorted by path.
fn collect(
    root: &Path,
    prefix: &str,
    wanted: &dyn Fn(&str) -> bool,
    found: &mut Vec<SourceText>,
) -> io::Result<()> {
    let mut names: Vec<_> = fs::read_dir(root.join(prefix))?.collect::<Result<Vec<_>, _>>()?;
    names.sort_by_key(|entry| entry.file_name());
    for entry in names {
        let relative = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            collect(root, &relative, wanted, found)?;
        } else if wanted(&relative) {
            found.push(SourceText {
                text: fs::read_to_string(root.join(&relative))?,
                path: relative,
            });
        }
    }
    Ok(())
}

/// Whether `relative` is an ADR file: `ADR-*.md`.
fn is_adr(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    name.starts_with("ADR-") && name.ends_with(".md")
}

/// Reads all inputs of the checker below `root`. The package version is
/// given by the caller (the checker passes the one Cargo compiled in).
pub fn read_inputs(root: &Path, package_version: &str) -> io::Result<Inputs> {
    let mut adrs = Vec::new();
    collect(root, "docs/decisions", &is_adr, &mut adrs)?;
    let mut rust_files = Vec::new();
    let is_rust = |relative: &str| relative.ends_with(".rs") && !is_checker_file(relative);
    collect(root, "src", &is_rust, &mut rust_files)?;
    collect(root, "tests", &is_rust, &mut rust_files)?;
    let mut actus_files = Vec::new();
    collect(root, "library/std", &|relative: &str| relative.ends_with(".act"), &mut actus_files)?;
    let untested_list = match fs::read_to_string(root.join(UNTESTED_LIST_PATH)) {
        Ok(text) => Some(SourceText { path: UNTESTED_LIST_PATH.to_owned(), text }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    Ok(Inputs {
        adrs,
        rust_files,
        actus_files,
        untested_list,
        package_version: package_version.to_owned(),
    })
}
