//! ADR-0148, step M1: in every program of the repository that the analysis
//! accepts, each node that has a record has one, and the records agree with
//! the forms of the nodes.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use actus::ast::Program;
use actus::modules::{ModuleResolver, analyze_module_program, analyze_program_with_imports};
use actus::semantic::{Analysis, CallableId, Callee, NodeYield, Resolution, analyze_program};

fn repository(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn act_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let mut entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .map(|entry| entry.expect("directory entry").path())
        .collect::<Vec<_>>();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            act_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "act") {
            files.push(path);
        }
    }
}

fn parse_file(path: &Path) -> Option<Program> {
    let source = fs::read_to_string(path).ok()?;
    let (tokens, errors) = actus::lexer::scan(&source);
    if !errors.is_empty() {
        return None;
    }
    actus::parser::parse(tokens).ok()
}

/// The directories a program may import its modules from: its own, the
/// nearest `src` directory above it, and the standard library.
fn resolver_roots(path: &Path) -> Vec<PathBuf> {
    let mut roots = vec![path.parent().expect("a file has a directory").to_path_buf()];
    roots.extend(
        path.ancestors().skip(1).find(|ancestor| ancestor.ends_with("src")).map(Path::to_path_buf),
    );
    roots.push(repository("library/std/src"));
    roots
}

/// The analysis of the program of `path`, with what it imports or on its own,
/// when the analysis accepts it one of these ways.
fn analyze_file(path: &Path) -> Option<Analysis> {
    let program = parse_file(path)?;
    for root in resolver_roots(path) {
        if let Ok(analysis) = analyze_program_with_imports(&program, &ModuleResolver::new(root)) {
            return Some(analysis);
        }
    }
    analyze_program(&program).ok()
}

/// The standard library is analyzed per module: its directories are modules
/// whose sibling files share one scope. A module that does not analyze on its
/// own is named on the error stream.
fn analyze_standard_modules() -> Vec<(String, Analysis)> {
    let root = repository("library/std/src");
    let resolver = ModuleResolver::new(&root);
    let mut modules = fs::read_dir(&root)
        .expect("read the standard library")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.is_dir())
        .filter_map(|path| path.file_name().and_then(|name| name.to_str()).map(str::to_owned))
        .collect::<Vec<_>>();
    modules.sort();
    modules
        .into_iter()
        .filter_map(|name| match analyze_module_program(&resolver, &name) {
            Ok(analysis) => Some((name, analysis)),
            Err(error) => {
                eprintln!("std module {name} does not analyze on its own: {error:?}");
                None
            }
        })
        .collect()
}

#[derive(Default)]
struct Coverage {
    programs: usize,
    owners: usize,
    values: usize,
    nothing: usize,
    leaves: usize,
    faults: Vec<String>,
}

impl Coverage {
    fn add(&mut self, label: &str, analysis: &Analysis) {
        self.programs += 1;
        self.owners += analysis.program().owners().count();
        for handed in analysis.types().records() {
            match handed {
                NodeYield::Value(_) => self.values += 1,
                NodeYield::Nothing => self.nothing += 1,
                NodeYield::Leaves { .. } => self.leaves += 1,
            }
        }
        for fault in analysis.type_faults() {
            self.faults.push(format!("{label}: {fault:?}"));
        }
    }
}

/// REQ-CG-0050, REQ-CG-0054
#[test]
fn the_records_agree_with_the_nodes_in_every_program_that_analyzes() {
    let mut files = Vec::new();
    for directory in ["examples", "tests/fixtures", "benchmarks", "library/std/src"] {
        act_files(&repository(directory), &mut files);
    }
    let mut coverage = Coverage::default();
    let mut analyzed_files = 0;
    for file in &files {
        match analyze_file(file) {
            Some(analysis) => {
                analyzed_files += 1;
                coverage.add(&file.display().to_string(), &analysis);
            }
            None => eprintln!("not analyzed on its own: {}", file.display()),
        }
    }
    let standard_modules = analyze_standard_modules();
    for (name, analysis) in &standard_modules {
        coverage.add(&format!("std module {name}"), analysis);
    }
    eprintln!(
        "expression types: {} files found, {analyzed_files} analyzed, {} std modules analyzed; \
         {} owners; records: {} values, {} nothing, {} leaves",
        files.len(),
        standard_modules.len(),
        coverage.owners,
        coverage.values,
        coverage.nothing,
        coverage.leaves,
    );
    assert!(coverage.faults.is_empty(), "{:#?}", coverage.faults);
    assert!(analyzed_files >= 100, "only {analyzed_files} files analyzed");
    assert!(standard_modules.len() >= 9, "only {} std modules analyzed", standard_modules.len());
    assert!(coverage.values > 7_000, "only {} values recorded", coverage.values);
    assert!(coverage.nothing > 100, "only {} nodes hand over nothing", coverage.nothing);
    assert!(coverage.leaves > 10, "only {} nodes are left by control", coverage.leaves);
}

/// What a record names, as the counts of the test below name it.
fn named(resolution: &Resolution) -> &'static str {
    match resolution {
        Resolution::Variant(_) => "variant",
        Resolution::Call(call) => match &call.callee {
            Callee::Callable(CallableId::Verb { type_arguments, .. }) => {
                if type_arguments.is_empty() { "verb" } else { "verb with type arguments" }
            }
            Callee::Callable(CallableId::Performed { .. }) => "performed method",
            Callee::Bound { .. } => "method of a bound",
            Callee::Dynamic { .. } => "method of a dynamic participant",
            Callee::Language(_) => "action of the language",
        },
    }
}

/// REQ-CG-0090, REQ-CG-0092, REQ-CG-0093, REQ-CG-0094
#[test]
fn every_call_and_every_variant_of_a_program_that_analyzes_names_something() {
    let mut files = Vec::new();
    for directory in ["examples", "tests/fixtures", "benchmarks", "library/std/src"] {
        act_files(&repository(directory), &mut files);
    }
    let of_files = files.iter().filter_map(|file| analyze_file(file));
    let of_modules = analyze_standard_modules().into_iter().map(|(_, analysis)| analysis);
    let mut counts = BTreeMap::<&str, usize>::new();
    for analysis in of_files.chain(of_modules) {
        assert_eq!(analysis.resolution_faults(), []);
        for resolution in analysis.resolutions().iter() {
            *counts.entry(named(resolution)).or_default() += 1;
        }
    }
    eprintln!("what the calls and the variants name: {counts:?}");
    // No program of the repository calls a method on a dynamic participant.
    for (form, least) in [
        ("action of the language", 150),
        ("method of a bound", 4),
        ("performed method", 0),
        ("variant", 500),
        ("verb", 300),
        ("verb with type arguments", 30),
    ] {
        let count = counts.get(form).copied().unwrap_or_default();
        assert!(count > least, "only {count} records name a {form}");
    }
}
