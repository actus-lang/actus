use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::lexer::scan;
use crate::parser::parse;
use crate::project::check::OpenSources;
use crate::target::TargetSpec;

use super::super::package_analysis::{PackageAnalysis, analyze_package};
use super::super::uri::path_to_file_uri;
use super::{DeclarationEntry, DeclarationKind};

const MAIN: &str = "import left;\nimport right;\n\n\"\"\"Adds the sizes of both modules.\"\"\"\nverb main() -> Int {\n    erg a: left::Header = left::make(n: abs 1);\n    erg b: right::Header = right::make(n: abs 2);\n    return left::size(h: abs a) + right::size(h: abs b);\n}\n";

fn module(name: &str, field: &str) -> String {
    format!(
        "\"\"\"Header of the {name} module.\"\"\"\nopen struct Header {{\n    {field}: Int,\n}}\n\n\"\"\"Makes a header of the {name} module.\"\"\"\nopen verb make(abs n: Int) -> Header {{\n    return Header {{ {field}: n }};\n}}\n\n\"\"\"Reads the size of a header of the {name} module.\"\"\"\nopen verb size(abs h: Header) -> Int {{\n    return h.{field};\n}}\n"
    )
}

/// A package whose modules `left` and `right` each declare `Header`, `make` and
/// `size`; `main` imports both plainly. Returns its root.
fn package(main: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "actus-declaration-index-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    };
    write(
        "Actus.toml",
        "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"alpha\"\nentry = \"main\"\n",
    );
    write("Actus.lock", "lockfile_version = 4\nruntime = \"core\"\npackage = []\n");
    write("src/main.act", main);
    for (name, field) in [("left", "length"), ("right", "width")] {
        write(&format!("src/{name}/{name}.act"), "open body;\n");
        write(&format!("src/{name}/body.act"), &module(name, field));
    }
    root
}

fn analysis(root: &std::path::Path, file: &str) -> PackageAnalysis {
    let path = root.join(file);
    let source = fs::read_to_string(&path).expect("read the document");
    let program = parse(scan(&source).0).expect("the document parses");
    let target = TargetSpec::host().expect("host target");
    analyze_package(
        &path_to_file_uri(&path),
        &program,
        &OpenSources::of_texts(HashMap::new()),
        &target,
    )
    .expect("the document belongs to a package")
}

/// The offset of the last character of the first `marker` of `source`.
fn at(source: &str, marker: &str) -> usize {
    source.find(marker).expect("marker in source") + marker.len() - 1
}

fn entry_at<'a>(
    analysis: &'a PackageAnalysis,
    root: &std::path::Path,
    file: &str,
    marker: &str,
) -> &'a DeclarationEntry {
    let source = fs::read_to_string(root.join(file)).expect("read the file");
    let index = analysis.declarations().expect("the package checks");
    let id =
        index.use_at(&root.join(file), at(&source, marker)).expect("the place names a declaration");
    index.entry(id).expect("an entry")
}

/// REQ-DIAG-0018
#[test]
fn two_declarations_of_one_spelling_are_two_entries() {
    let root = package(MAIN);
    let analysis = analysis(&root, "src/main.act");
    let left = entry_at(&analysis, &root, "src/main.act", "left::Header");
    let right = entry_at(&analysis, &root, "src/main.act", "right::Header");
    assert_eq!((left.name.as_str(), right.name.as_str()), ("Header", "Header"));
    assert_eq!((left.module_path.as_str(), right.module_path.as_str()), ("left", "right"));
    assert_eq!(left.kind, DeclarationKind::Struct);
    assert!(left.path.ends_with("src/left/body.act"), "{:?}", left.path);
    assert!(right.path.ends_with("src/right/body.act"), "{:?}", right.path);
    assert_eq!(left.documentation.as_deref(), Some("Header of the left module."));
    assert_eq!(right.documentation.as_deref(), Some("Header of the right module."));
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0018
#[test]
fn a_qualified_verb_call_names_the_verb_of_its_own_module() {
    let root = package(MAIN);
    let analysis = analysis(&root, "src/main.act");
    for (marker, module) in
        [("left::make", "left"), ("right::make", "right"), ("right::size", "right")]
    {
        let entry = entry_at(&analysis, &root, "src/main.act", marker);
        assert_eq!(entry.kind, DeclarationKind::Verb, "{marker}");
        assert_eq!(entry.module_path, module, "{marker}");
        assert!(entry.path.ends_with(format!("src/{module}/body.act")), "{marker}");
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0018
#[test]
fn a_type_written_inside_a_module_names_the_declaration_of_that_module() {
    let root = package(MAIN);
    for module in ["left", "right"] {
        let file = format!("src/{module}/body.act");
        let analysis = analysis(&root, &file);
        let entry = entry_at(&analysis, &root, &file, "-> Header");
        assert_eq!(entry.module_path, module);
        assert!(entry.path.ends_with(&file), "{:?}", entry.path);
    }
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0018
#[test]
fn the_span_of_an_entry_is_its_name_in_its_file() {
    let root = package(MAIN);
    let analysis = analysis(&root, "src/main.act");
    let entry = entry_at(&analysis, &root, "src/main.act", "right::Header");
    let text = fs::read_to_string(&entry.path).expect("read the declaring file");
    assert_eq!(&text[entry.name_span.start..entry.name_span.end], "Header");
    assert!(text[..entry.name_span.start].ends_with("open struct "));
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0018
#[test]
fn a_place_that_names_nothing_has_no_declaration() {
    let root = package(MAIN);
    let analysis = analysis(&root, "src/main.act");
    let index = analysis.declarations().expect("the package checks");
    let source = fs::read_to_string(root.join("src/main.act")).expect("read main");
    assert_eq!(index.use_at(&root.join("src/main.act"), at(&source, "Adds")), None);
    let _ = fs::remove_dir_all(root);
}

/// REQ-DIAG-0018
#[test]
fn a_package_that_does_not_check_has_no_index() {
    let root = package("import left;\nverb main() -> Int { return left::missing(); }\n");
    let analysis = analysis(&root, "src/main.act");
    assert!(analysis.declarations().is_none());
    let _ = fs::remove_dir_all(root);
}
