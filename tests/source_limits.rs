use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::conformance::{
    LimitlessApprovalOrigin, SourceLimitPolicy, fixture_tree_diagnostics, inspect_source_report,
    inspect_source_report_with_enforcement, inspect_source_tree, inspect_source_with_enforcement,
    source_limit_diagnostics, source_paths, validate_source_exception_manifest,
};
use actus::diagnostics::{DiagnosticPhase, DiagnosticSeverity};
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn lines(count: usize) -> String {
    (0..count).map(|index| format!("line_{index}\n")).collect()
}

fn policy() -> SourceLimitPolicy {
    SourceLimitPolicy::default()
}

#[test]
fn preferred_file_limit_reports_decomposition_evidence() {
    let diagnostics = source_limit_diagnostics(Path::new("src/example.rs"), &lines(501), policy());
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code(), "E1850");
    assert_eq!(diagnostics[0].source_path(), Some("src/example.rs"));
    assert_eq!(diagnostics[0].phase(), DiagnosticPhase::Conformance);
}

#[test]
fn comments_and_blank_lines_do_not_count_toward_file_limit() {
    let mut source = String::from("verb main() { return; }\n");
    for index in 0..400 {
        source.push_str(&format!("// architectural note {index}\n\n"));
    }
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn actus_documentation_blocks_do_not_count_toward_file_limit() {
    let mut source = String::from("verb main() { return; }\n");
    for index in 0..600 {
        source.push_str(&format!("\"\"\"architectural note {index}\"\"\"\n"));
    }
    for index in 0..300 {
        source.push_str(&format!("\"\"\"\nmulti-line note {index}\n\nsecond paragraph\n\"\"\"\n"));
    }
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn code_beyond_the_limit_still_fails_when_documentation_surrounds_it() {
    let mut source = String::new();
    for index in 0..501 {
        source.push_str(&format!("\"\"\"\nnote {index}\n\"\"\"\nline_{index};\n"));
    }
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert_eq!(diagnostics[0].code(), "E1850");
    assert!(diagnostics[0].message().contains("501 code lines"), "{}", diagnostics[0].message());
}

#[test]
fn code_on_the_line_of_a_closing_documentation_delimiter_counts() {
    let mut source = String::new();
    for index in 0..501 {
        source.push_str(&format!("\"\"\"\nnote {index}\n\"\"\" line_{index};\n"));
    }
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert!(diagnostics[0].message().contains("501 code lines"), "{}", diagnostics[0].message());
}

#[test]
fn actus_hash_comments_do_not_count_toward_file_limit() {
    let mut source = String::from("verb main() { return; }\n");
    for index in 0..400 {
        source.push_str(&format!("# architectural note {index}\n\n"));
    }
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn comments_and_blank_lines_do_not_count_toward_function_limit() {
    let mut source = String::from("verb main() {\n");
    for index in 0..80 {
        source.push_str(&format!("// implementation note {index}\n\n"));
    }
    source.push_str("return;\n}\n");
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn actus_documentation_blocks_do_not_count_toward_function_limit() {
    let mut source = String::from("verb main() {\n");
    for index in 0..80 {
        source.push_str(&format!("\"\"\"implementation note {index}\"\"\"\n"));
        source.push_str(&format!("\"\"\"\nmulti-line note {index}\n\"\"\"\n"));
    }
    source.push_str("return;\n}\n");
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn function_code_lines_still_count_next_to_documentation() {
    let mut source = String::from("\"\"\"Documented verb.\"\"\"\nverb main() {\n");
    for index in 0..80 {
        source.push_str(&format!("step_{index};\n\"\"\"\nnote\n\"\"\"\n"));
    }
    source.push_str("return;\n}\n");
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.code() == "E1855"));
}

#[test]
fn actus_hash_comments_do_not_count_toward_function_limit() {
    let mut source = String::from("verb main() {\n");
    for index in 0..80 {
        source.push_str(&format!("# implementation note {index}\n\n"));
    }
    source.push_str("return;\n}\n");
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn code_lines_still_count_when_comments_are_present() {
    let mut source = String::new();
    for index in 0..501 {
        source.push_str(&format!("line_{index}; // inline explanation\n"));
        source.push_str("// separate explanation\n\n");
    }
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert_eq!(diagnostics[0].code(), "E1850");
    assert!(diagnostics[0].message().contains("501 code lines"));
}

#[test]
fn strict_file_thresholds_escalate_and_stop_at_one_violation() {
    let split = source_limit_diagnostics(Path::new("src/example.rs"), &lines(600), policy());
    assert_eq!(split[0].code(), "E1851");
    assert_eq!(split[0].severity(), DiagnosticSeverity::Error);

    let hard = source_limit_diagnostics(Path::new("src/example.rs"), &lines(801), policy());
    assert_eq!(hard[0].code(), "E1852");
    assert_eq!(hard[0].severity(), DiagnosticSeverity::Error);
}

#[test]
fn package_limitless_policy_skips_source_limit_diagnostics() {
    let source = lines(501);
    assert!(
        inspect_source_with_enforcement(Path::new("src/example.act"), &source, false).is_empty()
    );
}

#[test]
fn file_limitless_metadata_skips_file_and_function_diagnostics() {
    let mut source = String::from("meta limitless(\"file\")\n\"\"\"\n");
    source.push_str(&lines(301));
    source.push_str("\"\"\"\nverb large() { return; }\n");
    assert!(source_limit_diagnostics(Path::new("src/example.act"), &source, policy()).is_empty());
}

#[test]
fn limitless_metadata_does_not_disable_semantic_validation() {
    let source = "meta limitless(\"file\")\nverb main() -> Int { return \"wrong\"; }\n";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("limitless source should parse");
    let error = analyze(&program).expect_err("limitless must not suppress semantic errors");
    assert!(matches!(error.kind, SemanticErrorKind::ReturnTypeMismatch { .. }));
}

#[test]
fn verb_limitless_metadata_skips_only_function_diagnostic() {
    let mut source = String::from("meta limitless(\"verb\") verb large() {\n");
    for index in 0..80 {
        source.push_str(&format!("line_{index};\n"));
    }
    source.push_str("return;\n}\n");
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert!(diagnostics.iter().all(|diagnostic| !diagnostic.message().contains("large")));
}

#[test]
fn verb_limitless_metadata_does_not_exempt_a_sibling_verb() {
    let mut source = String::from("meta limitless(\"verb\") verb exempt() {\n");
    for index in 0..60 {
        source.push_str(&format!("exempt_{index};\n"));
    }
    source.push_str("return;\n}\nverb sibling() {\n");
    for index in 0..60 {
        source.push_str(&format!("sibling_{index};\n"));
    }
    source.push_str("return;\n}\n");
    let diagnostics = source_limit_diagnostics(Path::new("src/example.act"), &source, policy());
    assert!(diagnostics.iter().all(|diagnostic| !diagnostic.message().contains("exempt")));
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.message().contains("sibling")));
}

#[test]
fn limitless_report_records_canonical_scope_target_span_and_origin() {
    let source = "meta limitless(\"verb\") verb exempt() { return; }\n";
    let report = inspect_source_report(
        Path::new("src/example.act"),
        source,
        policy(),
        LimitlessApprovalOrigin::SourceMetadata,
    );
    assert_eq!(report.diagnostics, Vec::new());
    assert_eq!(report.approvals.len(), 1);
    let approval = &report.approvals[0];
    assert_eq!(approval.path, Path::new("src/example.act"));
    assert_eq!(approval.scope, "verb");
    assert_eq!(approval.target.as_deref(), Some("exempt"));
    assert!(approval.span.end > approval.span.start);
    assert_eq!(approval.origin, LimitlessApprovalOrigin::SourceMetadata);
}

#[test]
fn package_limitless_report_records_policy_approval() {
    let source = "verb main() { return; }\n";
    let report =
        inspect_source_report_with_enforcement(Path::new("src/example.act"), source, false);
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.approvals.len(), 1);
    let approval = &report.approvals[0];
    assert_eq!(approval.scope, "file");
    assert_eq!(approval.target, None);
    assert_eq!(approval.span.end, source.len());
    assert_eq!(approval.origin, LimitlessApprovalOrigin::PackageConfiguration);
}

#[test]
fn rust_functions_are_measured_without_counting_comment_text() {
    let mut source = String::from("/* fn fake() {\nstill comment } */\nfn real() {\n");
    source.push_str(&lines(60));
    source.push_str("}\n");
    let diagnostics = source_limit_diagnostics(Path::new("src/example.rs"), &source, policy());
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.code() == "E1854"));
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic.severity() == DiagnosticSeverity::Error)
    );
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.message().contains("real")));
}

#[test]
fn actus_verbs_use_the_same_function_contract() {
    let mut source = String::from("verb run() {\n");
    source.push_str(&lines(80));
    source.push_str("}\n");
    let diagnostics =
        source_limit_diagnostics(Path::new("library/std/src/run.act"), &source, policy());
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.code() == "E1855"));
}

#[test]
fn short_sources_have_no_limit_diagnostics() {
    let source = "verb main() { return; }\n";
    assert!(source_limit_diagnostics(Path::new("main.act"), source, policy()).is_empty());
}

#[test]
fn source_local_limit_suppression_is_rejected() {
    let source = "// actus: allow(source-limit)\nverb main() { return; }\n";
    let diagnostics = source_limit_diagnostics(Path::new("main.act"), source, policy());
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.code() == "E1856"));
}

#[test]
fn actus_hash_comment_limit_suppression_is_rejected() {
    let source = "# actus: allow(source-limit)\nverb main() { return; }\n";
    let diagnostics = source_limit_diagnostics(Path::new("main.act"), source, policy());
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.code() == "E1856"));
}

#[test]
fn rust_logic_in_library_fixture_tree_is_rejected() {
    let root = std::env::temp_dir().join(format!("actus-fixture-policy-{}", unique_suffix()));
    let fixture = root.join("library/std/tests/embedded.rs");
    fs::create_dir_all(fixture.parent().expect("fixture parent should exist"))
        .expect("fixture directory should be created");
    fs::write(&fixture, "fn hidden_test() {}\n").expect("fixture should be written");
    let diagnostics = fixture_tree_diagnostics(&root).expect("fixture tree should be scanned");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code(), "E1834");
    fs::remove_dir_all(root).expect("fixture tree should be removed");
}

#[test]
fn source_exception_manifest_requires_review_fields() {
    let valid = "version = 1\n[[exceptions]]\npath = \"tests/fixture.act\"\ncategory = \"tabular\"\nowner = \"compiler-team\"\nscope = \"fixture only\"\nreason = \"generated compatibility table\"\nreplacement_plan = \"split before Phase 19\"\n";
    assert!(validate_source_exception_manifest(valid).is_ok());
    let invalid = "version = 1\n[[exceptions]]\npath = \"tests/fixture.act\"\ncategory = \"manual\"\nowner = \"team\"\nscope = \"fixture\"\nreason = \"reason\"\nreplacement_plan = \"plan\"\n";
    assert!(validate_source_exception_manifest(invalid).is_err());
}

#[test]
fn repository_sources_have_no_hard_limit_violations() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source_root = manifest.join("src");
    let library_root = manifest.join("library/std/src");
    let diagnostics = inspect_source_tree(&[source_root.as_path(), library_root.as_path()])
        .expect("repository source tree should be readable");
    let hard_violations = diagnostics
        .iter()
        .filter(|diagnostic| matches!(diagnostic.code(), "E1852" | "E1855"))
        .map(|diagnostic| {
            format!("{}: {}", diagnostic.source_path().unwrap_or("<unknown>"), diagnostic.message())
        })
        .collect::<Vec<_>>();
    assert!(
        hard_violations.is_empty(),
        "hard source-limit diagnostics:\n{}",
        hard_violations.join("\n")
    );
}

#[test]
fn repository_source_paths_are_sorted_and_include_supported_roots() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let roots = [manifest.join("src"), manifest.join("tests")];
    let root_refs = roots.iter().map(PathBuf::as_path).collect::<Vec<_>>();
    let paths = source_paths(&root_refs).expect("repository source paths should be readable");
    assert!(paths.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(paths.iter().any(|path| path.ends_with("src/lib.rs")));
    assert!(paths.iter().any(|path| path.ends_with("tests/source_limits.rs")));
}
