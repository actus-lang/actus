//! ADR-0128: the ownership history of every program of the repository that
//! analyzes agrees with the semantic model, binding by binding.

use std::fs;
use std::path::{Path, PathBuf};

use actus::ast::Program;
use actus::modules::{ModuleResolver, analyze_module, analyze_with_imports};
use actus::semantic::{SemanticModel, analyze};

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

fn analyze_file(path: &Path) -> Option<SemanticModel> {
    let program = parse_file(path)?;
    for root in resolver_roots(path) {
        if let Ok(model) = analyze_with_imports(&program, &ModuleResolver::new(root)) {
            return Some(model);
        }
    }
    analyze(&program).ok()
}

/// The standard library is analyzed per module: its directories are modules
/// whose sibling files share one scope.
fn analyze_standard_modules() -> Vec<(String, SemanticModel)> {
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
        .filter_map(|name| match analyze_module(&resolver, &name) {
            Ok(model) => Some((name, model)),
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
    bindings: usize,
    events: usize,
    disagreements: Vec<String>,
}

impl Coverage {
    fn add(&mut self, label: &str, model: &SemanticModel) {
        self.programs += 1;
        self.bindings += model.bindings.len();
        self.events += model.history.event_count();
        for disagreement in model.history_disagreements() {
            self.disagreements.push(format!("{label}: {}", disagreement.describe()));
        }
    }
}

/// REQ-OWN-0076
#[test]
fn the_history_agrees_with_the_model_in_every_program_that_analyzes() {
    let mut files = Vec::new();
    for directory in ["examples", "tests/fixtures", "library/std/src"] {
        act_files(&repository(directory), &mut files);
    }
    let mut coverage = Coverage::default();
    let mut analyzed_files = 0;
    for file in &files {
        if let Some(model) = analyze_file(file) {
            analyzed_files += 1;
            coverage.add(&file.display().to_string(), &model);
        }
    }
    let standard_modules = analyze_standard_modules();
    for (name, model) in &standard_modules {
        coverage.add(&format!("std module {name}"), model);
    }
    eprintln!(
        "ownership history: {} files found, {analyzed_files} analyzed, {} std modules analyzed; \
         {} bindings, {} events",
        files.len(),
        standard_modules.len(),
        coverage.bindings,
        coverage.events,
    );
    assert!(coverage.disagreements.is_empty(), "{:#?}", coverage.disagreements);
    assert!(analyzed_files >= 20, "only {analyzed_files} files analyzed");
    assert!(!standard_modules.is_empty(), "no standard library module analyzed");
    assert!(coverage.events > 100, "only {} events recorded", coverage.events);
}

/// Every line of the Rust files under `directory`, except the directories
/// named in `skipped`, with its file and line number.
fn source_lines(directory: &Path, skipped: &[&str], lines: &mut Vec<(String, String)>) {
    let mut entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .map(|entry| entry.expect("directory entry").path())
        .collect::<Vec<_>>();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if path.is_dir() {
            if !skipped.contains(&name) {
                source_lines(&path, skipped, lines);
            }
        } else if name.ends_with(".rs") {
            let source = fs::read_to_string(&path).expect("read the source");
            for (number, line) in source.lines().enumerate() {
                lines.push((format!("{}:{}", path.display(), number + 1), line.to_owned()));
            }
        }
    }
}

/// REQ-OWN-0075
#[test]
fn the_analysis_and_code_generation_never_read_the_history() {
    // `history` records it and replays it; `facts` reads it for the tools after the analysis.
    // The debug replay check `assert_history_agrees` of ADR-0128 runs on the finished model and
    // decides nothing, so it is not a read this test looks for.
    let mut lines = Vec::new();
    source_lines(&repository("src/semantic"), &["history", "facts"], &mut lines);
    source_lines(&repository("src/codegen"), &[], &mut lines);
    assert!(lines.len() > 1000, "only {} lines scanned", lines.len());
    let reads = [".history", "history_disagreements", "state_at(", ".events(", "event_count"];
    let found: Vec<_> = lines
        .iter()
        .filter(|(_, line)| reads.iter().any(|read| line.contains(read)))
        .map(|(place, line)| format!("{place}: {}", line.trim()))
        .collect();
    assert!(found.is_empty(), "the analysis or code generation reads the history: {found:#?}");
}

/// REQ-OWN-0075
#[test]
fn code_generation_from_the_model_is_the_same_without_the_history() {
    let source = "verb take(dat bytes: Buffer) { drop(bytes); } \
        verb inspect(abs bytes: Buffer) -> Int { return buffer_length(buffer: abs bytes); } \
        verb main() -> Int { erg kept = Buffer[2]; erg count = 0; \
        { abs view = ref kept; count += inspect(bytes: abs view); } \
        erg moved = Buffer[3]; loop { count += 1; if count > 4 { take(bytes: dat moved); break; } } \
        if count > 9 { return 1; } return count; }";
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let model = analyze(&actus::parser::parse(tokens).expect("source should parse"))
        .expect("source should analyze");
    assert!(model.history.event_count() > 5, "the program records a history");
    let mut without = model.clone();
    without.history = Default::default();
    assert_eq!(without.history.event_count(), 0);
    assert_eq!(
        actus::codegen::lower_cleanup_plans(&model),
        actus::codegen::lower_cleanup_plans(&without)
    );
    assert_eq!(
        actus::codegen::lower_return_unwind_plans(&model),
        actus::codegen::lower_return_unwind_plans(&without)
    );
    assert_eq!(
        actus::codegen::lower_loop_unwind_plans(&model),
        actus::codegen::lower_loop_unwind_plans(&without)
    );
    assert_eq!(
        actus::codegen::lower_semantic_cleanup(&model),
        actus::codegen::lower_semantic_cleanup(&without)
    );
}
