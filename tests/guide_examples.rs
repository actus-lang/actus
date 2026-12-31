//! The check of ADR-0123, "Every Actus block of the documentation says how it
//! is checked" (REQ-DIAG-0024). It reads the places of [`DIRECTORIES`],
//! [`LANGUAGE_PAGES`] and [`ROOT_PAGES`]. Every ```` ```actus ```` fence there
//! is one of:
//!
//! 1. marked `compiles` or `fails=E####`: verified like a catalog block, with
//!    the same markers (`file=`, `strict`, `llvm`, `,build`, `,test`), and with
//!    the `toml file=` blocks beside it as files of its project;
//! 2. marked `fragment`: a piece of a program that is shown, not checked.
//!
//! A fence without a word, an indented fence, and the spelling ```` ```act ````
//! are problems of the page.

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

/// The directories whose pages are read, with their subdirectories.
const DIRECTORIES: [&str; 4] =
    ["docs/guide", "docs/library", "docs/libraries", "docs/manuscript/en"];

/// The directory of which only the pages directly inside are read: the entries
/// of `docs/language/diagnostics` have the check of the catalog.
const LANGUAGE_PAGES: &str = "docs/language";

/// The pages at the root of the repository.
const ROOT_PAGES: [&str; 2] = ["README.md", "MANIFESTO.md"];

/// One fence, by what the check does with it.
#[derive(Debug)]
enum Fence {
    Fragment,
    Checked(Block),
}

/// The Actus fences of one page.
struct Page {
    path: String,
    fences: Vec<Fence>,
}

/// Adds the pages of `directory`, and those of its subdirectories when
/// `nested`.
fn collect_pages(directory: &Path, nested: bool, files: &mut Vec<PathBuf>) {
    for item in fs::read_dir(directory).expect("documentation directory should be readable") {
        let path = item.expect("directory entry").path();
        if path.is_dir() {
            if nested {
                collect_pages(&path, nested, files);
            }
        } else if path.extension().is_some_and(|extension| extension == "md") {
            files.push(path);
        }
    }
}

/// The pages that REQ-DIAG-0024 names, sorted by path.
fn documentation_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<PathBuf> = ROOT_PAGES.iter().map(|page| root.join(page)).collect();
    collect_pages(&root.join(LANGUAGE_PAGES), false, &mut files);
    for directory in DIRECTORIES {
        collect_pages(&root.join(directory), true, &mut files);
    }
    files.sort();
    files
}

/// Every page with its fences; a page whose markers are wrong is a problem.
fn load_pages() -> (Vec<Page>, Vec<String>) {
    let files = documentation_files();
    let mut pages = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        let path = file.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap_or(&file);
        let path = path.display().to_string();
        let text = fs::read_to_string(&file).expect("page should be readable");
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
            None if line.starts_with(' ') && line.trim_start().starts_with("```act") => {
                return Err(format!("line {}: an Actus fence starts the line", index + 1));
            }
            None => {
                if let Some(info) = line.strip_prefix("```") {
                    let fence = classify(info, &section, index + 1)?;
                    open = Some(fence.map(|fence| (fence, String::new())));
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
    match &mut fence {
        Fence::Fragment => {}
        Fence::Checked(block) => block.body = body,
    }
    fence
}

/// Reads the info string of an opening fence; `None` for a fence that is not
/// Actus (REQ-DIAG-0024). A `toml` fence with `file=` is a file of the project
/// that the blocks beside it form, such as the manifest that names a target.
fn classify(info: &str, section: &str, line: usize) -> Result<Option<Fence>, String> {
    let mut words = info.split_whitespace();
    match words.next() {
        Some("actus") => {}
        Some("toml") if info.contains(" file=") => {
            return Ok(parse_info(info, section, line)?.map(Fence::Checked));
        }
        Some("act") => return Err(format!("line {line}: write `actus`, not `act`")),
        _ => return Ok(None),
    }
    let markers: Vec<&str> = words.collect();
    match markers.as_slice() {
        [] => Err(format!(
            "line {line}: the fence has no word; write `compiles`, `fails=E####` or `fragment`"
        )),
        ["fragment"] => Ok(Some(Fence::Fragment)),
        _ if markers.contains(&"fragment") => {
            Err(format!("line {line}: `fragment` takes no other marker"))
        }
        _ => {
            let block = parse_info(&format!("actus {}", markers.join(" ")), section, line)?;
            Ok(block.map(Fence::Checked))
        }
    }
}

fn checked(page: &Page) -> Vec<&Block> {
    page.fences
        .iter()
        .filter_map(|fence| match fence {
            Fence::Checked(block) => Some(block),
            _ => None,
        })
        .collect()
}

fn assert_no_problems(problems: &[String]) {
    assert!(problems.is_empty(), "documentation problems:\n{}", problems.join("\n"));
}

/// REQ-DIAG-0024
#[test]
fn every_guide_fence_has_known_markers() {
    assert_no_problems(&load_pages().1);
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
    let text = "# Page\n\n```actus fragment\n...\n```\n\n```actus compiles\nverb main() {}\n```\n\n```toml file=Actus.toml\n[package]\n```\n\n```toml\nignored = 1\n```\n\n```text\nignored\n```\n";
    let fences = read_fences(text).expect("the page should be read");
    assert_eq!(fences.len(), 3);
    assert!(matches!(fences[0], Fence::Fragment));
    assert!(matches!(&fences[1], Fence::Checked(block) if block.compiles));
    assert!(matches!(&fences[2], Fence::Checked(block) if block.target() == "Actus.toml"));
}

/// The entries of the diagnostic catalog are left to their own check.
/// REQ-DIAG-0024
#[test]
fn every_place_of_the_documentation_is_read() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = documentation_files();
    for page in [
        "README.md",
        "MANIFESTO.md",
        "docs/guide/README.md",
        "docs/guide/library/io/api.md",
        "docs/language/operators.md",
        "docs/library/std-api-index.md",
        "docs/libraries/actor_pattern.md",
        "docs/manuscript/en/01-foundations-and-mental-model.md",
    ] {
        assert!(files.contains(&root.join(page)), "{page}");
    }
    assert!(!files.contains(&root.join("docs/language/diagnostics/E1140.md")));
}

/// REQ-DIAG-0024
#[test]
fn a_wrong_marker_is_a_problem_of_the_page() {
    for info in
        ["actus typo", "actus fragment compiles", "actus fails=E12", "actus", "act compiles"]
    {
        let text = format!("```{info}\nverb main() {{}}\n```\n");
        assert!(read_fences(&text).is_err(), "{info}");
    }
    let indented = "- Step\n\n  ```actus compiles\n  verb main() {}\n  ```\n";
    assert!(read_fences(indented).is_err());
}
