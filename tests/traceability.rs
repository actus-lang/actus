//! The requirement traceability checker of ADR-0131.
//!
//! This test has no libtest harness: it runs with every `cargo test`, prints
//! the human report and exits with 1 when there is a problem. With
//! `-- --format json` it prints one JSON document instead. Arguments it does
//! not know, such as `--test-threads`, are ignored.

#[path = "traceability/actus_citations.rs"]
mod actus_citations;
#[path = "traceability/adr_definitions.rs"]
mod adr_definitions;
#[path = "traceability/checks.rs"]
mod checks;
#[path = "traceability/identifiers.rs"]
mod identifiers;
#[path = "traceability/records.rs"]
mod records;
#[path = "traceability/report.rs"]
mod report;
#[path = "traceability/repository.rs"]
mod repository;
#[path = "traceability/rust_citations.rs"]
mod rust_citations;
#[path = "traceability/untested_list.rs"]
mod untested_list;

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let inputs = match repository::read_inputs(root, env!("CARGO_PKG_VERSION")) {
        Ok(inputs) => inputs,
        Err(error) => {
            eprintln!("traceability: cannot read the repository: {error}");
            return ExitCode::FAILURE;
        }
    };
    let analysis = checks::analyze(&inputs);
    let report = if report::wants_json(&arguments) {
        report::json(&analysis)
    } else {
        report::human(&analysis)
    };
    println!("{report}");
    if analysis.violations.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
