//! The check of ADR-0123, "Every Actus block of the guide is checked"
//! (REQ-DIAG-0024). Every ```` ```actus ```` (or ```` ```act ````) fence in
//! `docs/guide/**/*.md` is one of:
//!
//! 1. marked `compiles` or `fails=E####`: verified like a catalog block, with
//!    the same markers (`file=`, `strict`, `llvm`, `,build`, `,test`);
//! 2. marked `fragment`: a piece of a program that is shown, not checked;
//! 3. unmarked: it must parse, as a source file or else as the body of a verb.

// The guide reads blocks and builds projects with the catalog's code; the
// entry checks of the catalog are not used here.
#[allow(dead_code)]
#[path = "diagnostic_catalog/entry.rs"]
mod entry;
#[path = "diagnostic_catalog/project.rs"]
mod project;
#[path = "diagnostic_catalog/repeat.rs"]
mod repeat;

use std::fs;
use std::path::{Path, PathBuf};

use entry::{Block, parse_info};
use project::{TempProject, first_error, groups, is_expected};

/// What the check does with one fence.
#[derive(Debug)]
enum Kind {
    Fragment,
    Parse(String),
    Checked(Block),
}

#[derive(Debug)]
struct Fence {
    line: usize,
    kind: Kind,
}

/// The Actus fences of one guide page.
struct Page {
    path: String,
    fences: Vec<Fence>,
}

fn guide_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/guide")
}

fn collect_pages(directory: &Path, files: &mut Vec<PathBuf>) {
    for item in fs::read_dir(directory).expect("guide directory should be readable") {
        let path = item.expect("directory entry").path();
        if path.is_dir() {
            collect_pages(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
}

/// Every guide page with its fences; a page whose markers are wrong is a
/// problem.
fn load_pages() -> (Vec<Page>, Vec<String>) {
    let mut files = Vec::new();
    collect_pages(&guide_directory(), &mut files);
    files.sort();
    let mut pages = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        let path = file.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(&file);
        let path = path.display().to_string();
        let text = fs::read_to_string(&file).expect("guide page should be readable");
        match read_fences(&text) {
            Ok(fences) => pages.push(Page { path, fences }),
            Err(problem) => problems.push(format!("{path}: {problem}")),
        }
    }
    (pages, problems)
}

/// Reads the Actus fences of a page. The section of a fence is the last
/// heading above it, so checked blocks group as in the catalog.
fn read_fences(text: &str) -> Result<Vec<Fence>, String> {
    let mut fences = Vec::new();
    // `Some(None)` is a fence of another language.
    let mut open: Option<Option<(Fence, String)>> = None;
    let mut section = String::new();
    for (index, line) in text.lines().enumerate() {
        match open.as_mut() {
            Some(fence) if line.trim_end() == "```" => {
                fences.extend(fence.take().map(|(fence, body)| with_body(fence, body)));
                open = None;
            }
            Some(Some((_, body))) => {
                body.push_str(line);
                body.push('\n');
            }
            Some(None) => {}
            None if line.starts_with('#') => section = line.trim().to_owned(),
            None => {
                if let Some(info) = line.strip_prefix("```") {
                    let kind = classify(info, &section, index + 1)?;
                    open = Some(kind.map(|kind| (Fence { line: index + 1, kind }, String::new())));
                }
            }
        }
    }
    if open.is_some() {
        return Err("a code fence is never closed".to_owned());
    }
    Ok(fences)
}

fn with_body(mut fence: Fence, body: String) -> Fence {
    match &mut fence.kind {
        Kind::Fragment => {}
        Kind::Parse(text) => *text = body,
        Kind::Checked(block) => block.body = body,
    }
    fence
}

/// Reads the info string of an opening fence; `None` for a fence that is not
/// Actus. `act` is read as `actus`.
fn classify(info: &str, section: &str, line: usize) -> Result<Option<Kind>, String> {
    let mut words = info.split_whitespace();
    if !matches!(words.next(), Some("actus" | "act")) {
        return Ok(None);
    }
    let markers: Vec<&str> = words.collect();
    match markers.as_slice() {
        [] => Ok(Some(Kind::Parse(String::new()))),
        ["fragment"] => Ok(Some(Kind::Fragment)),
        _ if markers.contains(&"fragment") => {
            Err(format!("line {line}: `fragment` takes no other marker"))
        }
        _ => {
            let block = parse_info(&format!("actus {}", markers.join(" ")), section, line)?;
            Ok(block.map(Kind::Checked))
        }
    }
}

/// Whether `body` parses as a source file or, failing that, as the body of a
/// verb: one that returns nothing or, for statements that hold a `return`
/// (REQ-OWN-0107), one that returns a value. The error is the one of the
/// source-file reading.
fn parses(body: &str) -> Result<(), String> {
    let as_file = parse_source(body);
    let as_body = |result: &str| parse_source(&format!("verb main(){result} {{\n{body}}}\n"));
    if as_file.is_ok() || as_body("").is_ok() || as_body(" -> Int").is_ok() {
        return Ok(());
    }
    as_file
}

fn parse_source(source: &str) -> Result<(), String> {
    let (tokens, errors) = actus::lexer::scan(source);
    if let Some(error) = errors.first() {
        return Err(format!("lexical error: {error:?}"));
    }
    actus::parser::parse(tokens).map(|_| ()).map_err(|error| format!("{error:?}"))
}

fn checked(page: &Page) -> Vec<&Block> {
    page.fences
        .iter()
        .filter_map(|fence| match &fence.kind {
            Kind::Checked(block) => Some(block),
            _ => None,
        })
        .collect()
}

fn assert_no_problems(problems: &[String]) {
    assert!(problems.is_empty(), "guide problems:\n{}", problems.join("\n"));
}

/// REQ-DIAG-0024
#[test]
fn every_guide_fence_has_known_markers() {
    assert_no_problems(&load_pages().1);
}

/// REQ-DIAG-0024
#[test]
fn every_unmarked_guide_block_parses() {
    let mut problems = Vec::new();
    for page in load_pages().0 {
        for fence in &page.fences {
            if let Kind::Parse(body) = &fence.kind
                && let Err(error) = parses(body)
            {
                problems.push(format!("{}:{}: {error}", page.path, fence.line));
            }
        }
    }
    assert_no_problems(&problems);
}

/// REQ-DIAG-0024
#[test]
fn every_compiling_guide_block_passes_check() {
    let mut problems = Vec::new();
    for page in load_pages().0 {
        let compiling: Vec<&Block> =
            checked(&page).into_iter().filter(|block| block.fails.is_none()).collect();
        for group in groups(&compiling) {
            if Block::needs_llvm(&group) && !cfg!(feature = "llvm") {
                continue;
            }
            let command = Block::command_for(&group);
            let project = TempProject::create(&group).expect("project should be created");
            let run = project.run(command, Block::strict_for(&group));
            if !run.success {
                problems.push(format!(
                    "{}:{}: the block does not pass `actus {command}`\n{}",
                    page.path, group[0].line, run.output
                ));
            }
        }
    }
    assert_no_problems(&problems);
}

/// REQ-DIAG-0024
#[test]
fn every_failing_guide_block_reports_its_code_first() {
    let mut problems = Vec::new();
    for page in load_pages().0 {
        let failing: Vec<&Block> =
            checked(&page).into_iter().filter(|block| block.fails.is_some()).collect();
        for group in groups(&failing) {
            if Block::needs_llvm(&group) && !cfg!(feature = "llvm") {
                continue;
            }
            let code = group[0].fails.as_deref().expect("a failing block names its code");
            let files: Vec<&str> = group.iter().map(|block| block.target()).collect();
            let command = Block::command_for(&group);
            let project = TempProject::create(&group).expect("project should be created");
            let run = project.run(command, Block::strict_for(&group));
            let reported = first_error(&run);
            if !reported.as_ref().is_some_and(|error| is_expected(error, code, &files)) {
                let found = reported.map_or("no error".to_owned(), |error| error.code);
                problems.push(format!(
                    "{}:{}: `actus {command}` reported {found}, expected {code}\n{}",
                    page.path, group[0].line, run.output
                ));
            }
        }
    }
    assert_no_problems(&problems);
}

/// REQ-DIAG-0024
#[test]
fn the_fence_markers_select_how_a_block_is_checked() {
    let text = "# Page\n\n```actus\nverb main() {}\n```\n\n```act fragment\n...\n```\n\n```actus compiles\nverb main() {}\n```\n\n```text\nignored\n```\n";
    let fences = read_fences(text).expect("the page should be read");
    assert_eq!(fences.len(), 3);
    assert!(matches!(&fences[0].kind, Kind::Parse(body) if body == "verb main() {}\n"));
    assert!(matches!(fences[1].kind, Kind::Fragment));
    assert!(matches!(&fences[2].kind, Kind::Checked(block) if block.compiles));
}

/// REQ-DIAG-0024
#[test]
fn a_wrong_marker_is_a_problem_of_the_page() {
    for info in ["actus typo", "actus fragment compiles", "actus fails=E12"] {
        let text = format!("```{info}\nverb main() {{}}\n```\n");
        assert!(read_fences(&text).is_err(), "{info}");
    }
}

/// REQ-DIAG-0024
#[test]
fn a_statement_sequence_parses_as_the_body_of_a_verb() {
    assert!(parses("erg count: Int = 1;\ncount = count + 1;\n").is_ok());
    assert!(parses("verb main() -> Int {\n    return 0;\n}\n").is_ok());
    assert!(parses("verb main() {\n    // not an Actus comment\n}\n").is_err());
}
