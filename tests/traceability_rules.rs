//! Fixture tests of the requirement traceability checker (ADR-0131).
//!
//! The checker itself is `tests/traceability.rs`, which has no libtest
//! harness and so cannot hold `#[test]` functions. This target compiles the
//! same logic modules and tests them on in-memory texts.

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

#[path = "traceability/actus_citation_tests.rs"]
mod actus_citation_tests;
#[path = "traceability/adr_definition_tests.rs"]
mod adr_definition_tests;
#[path = "traceability/check_tests.rs"]
mod check_tests;
#[path = "traceability/fixtures.rs"]
mod fixtures;
#[path = "traceability/identifier_tests.rs"]
mod identifier_tests;
#[path = "traceability/output_tests.rs"]
mod output_tests;
#[path = "traceability/rust_citation_tests.rs"]
mod rust_citation_tests;
#[path = "traceability/untested_list_tests.rs"]
mod untested_list_tests;
