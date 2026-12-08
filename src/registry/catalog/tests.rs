//! The catalog of a registry: `search.json` read through `file://`, its format
//! version, and the match and order of a search.

use std::fs;
use std::path::PathBuf;

use super::{Catalog, read_catalog};

const CATALOG: &str = r#"{
  "version": 1,
  "unknown": true,
  "packages": [
    {"name": "magradze/greeting", "description": "Returns a greeting text.", "version": "0.1.4",
     "versions": ["0.1.0", "0.1.4"], "runtime": "std", "effects": [],
     "repository": "https://github.com/magradze/actus-greeting"},
    {"name": "work/arbor", "description": "A JSON-like tree.", "version": "0.3.0",
     "versions": ["0.3.0"], "runtime": "core", "effects": ["file"]},
    {"name": "work/json", "description": "Parses JSON text into a tree.", "version": "1.0.0",
     "versions": ["1.0.0"], "runtime": "core", "effects": []},
    {"name": "work/jsonlines", "version": "2.0.0", "versions": ["2.0.0"], "runtime": "core"}
]
}"#;

fn parse(text: &str) -> Result<Catalog, super::CatalogError> {
    Catalog::parse("file:///registry/search.json", text.as_bytes())
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn names(catalog: &Catalog, query: &str) -> Vec<String> {
    catalog.search(&words(query)).into_iter().map(|entry| entry.name.clone()).collect()
}

fn registry(label: &str, search: Option<&str>) -> (PathBuf, String) {
    let directory =
        std::env::temp_dir().join(format!("actus-catalog-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).expect("registry directory");
    if let Some(search) = search {
        fs::write(directory.join("search.json"), search).expect("write search.json");
    }
    let url = format!("file://{}", directory.display());
    (directory, url)
}

/// REQ-CLI-0025
#[test]
fn a_catalog_of_version_1_is_read_and_unknown_fields_are_ignored() {
    let catalog = parse(CATALOG).expect("accepted");
    assert_eq!(catalog.packages().len(), 4);
    let greeting = catalog.find("magradze/greeting").expect("found");
    assert_eq!(greeting.version, "0.1.4");
    assert_eq!(greeting.description.as_deref(), Some("Returns a greeting text."));
    assert_eq!(catalog.find("work/jsonlines").expect("found").description, None);
    assert!(catalog.find("work/missing").is_none());
}

/// REQ-CLI-0025
#[test]
fn a_catalog_of_another_format_version_is_refused() {
    for version in ["2", "0"] {
        let text = format!("{{\"version\": {version}, \"packages\": []}}");
        let error = parse(&text).expect_err("refused");
        assert!(error.to_string().contains("format version"), "{error}");
    }
    assert!(parse("{\"packages\": []}").is_err(), "a catalog without a version is refused");
    assert!(parse("not json").is_err());
    let bad_name = "{\"version\":1,\"packages\":[{\"name\":\"nobody\",\"version\":\"1.0.0\",\"runtime\":\"core\"}]}";
    assert!(parse(bad_name).expect_err("name").to_string().contains("nobody"));
}

/// REQ-CLI-0025
#[test]
fn a_search_needs_every_word_in_the_name_or_the_description_without_regard_to_case() {
    let catalog = parse(CATALOG).expect("accepted");
    assert_eq!(names(&catalog, "GREETING"), ["magradze/greeting"]);
    assert_eq!(names(&catalog, "greeting text"), ["magradze/greeting"]);
    assert_eq!(names(&catalog, "json parses"), ["work/json"]);
    assert!(names(&catalog, "json banana").is_empty());
    assert!(catalog.search(&[]).is_empty());
}

/// REQ-CLI-0025
#[test]
fn a_match_in_the_name_ranks_before_a_match_in_the_description() {
    let catalog = parse(CATALOG).expect("accepted");
    // `work/arbor` holds "JSON" in its description only; the other two hold it in the name.
    assert_eq!(names(&catalog, "json"), ["work/json", "work/jsonlines", "work/arbor"]);
}

/// REQ-CLI-0025
#[test]
fn the_catalog_is_read_from_search_json_of_a_file_registry() {
    let (directory, url) = registry("read", Some(CATALOG));
    let catalog = read_catalog(&url).expect("read");
    assert_eq!(catalog.packages().len(), 4);
    fs::remove_dir_all(directory).expect("cleanup");
}

/// REQ-CLI-0025
#[test]
fn a_registry_without_search_json_is_an_error_that_names_the_file() {
    let (directory, url) = registry("missing", None);
    let error = read_catalog(&url).expect_err("no catalog").to_string();
    assert!(error.contains("search.json") && error.contains("no search.json"), "{error}");
    fs::remove_dir_all(directory).expect("cleanup");
}

/// REQ-CLI-0025
#[test]
fn a_base_url_of_another_scheme_is_refused() {
    let error = read_catalog("http://packages.example.com").expect_err("refused");
    assert!(error.to_string().contains("https://"), "{error}");
}
