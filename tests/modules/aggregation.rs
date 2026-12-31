use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::modules::{ModuleError, ModuleResolver, analyze_module, parse_module};
use actus::semantic::{analyze, filter_program_for_target_checked};
use actus::target::TargetSpec;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let stamp = unique_suffix();
        let root = std::env::temp_dir().join(format!("actus-module-ast-{stamp}"));
        fs::create_dir_all(&root).expect("create fixture root");
        Self { root }
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
        fs::write(path, source).expect("write fixture source");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn combines_sibling_asts_into_one_semantic_scope() {
    let fixture = Fixture::new();
    fixture.write(
        "demo/demo.act",
        "verb main() -> Int { erg item = Shared { number: 7, }; return item.number; }",
    );
    fixture.write("demo/types.act", "struct Shared { number: Int, }");

    let resolver = ModuleResolver::new(&fixture.root);
    let program = parse_module(&resolver, "demo").expect("sibling sources should parse together");
    assert_eq!(program.declarations.len(), 2);
    analyze_module(&resolver, "demo").expect("sibling type should be visible without import");
}

#[test]
fn aggregates_open_child_implementation_into_parent_scope() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open runtime; verb main() -> Int { return start(); }");
    fixture.write("app/runtime/runtime.act", "open api;");
    fixture.write(
        "app/runtime/api.act",
        "open verb start() -> Int { return private_helper(); } verb private_helper() -> Int { return 42; }",
    );

    let resolver = ModuleResolver::new(&fixture.root);
    let program = parse_module(&resolver, "app").expect("child implementation should aggregate");

    assert_eq!(program.declarations.len(), 5);
    analyze_module(&resolver, "app").expect("parent should resolve child declarations internally");
}

#[test]
fn preserves_target_disjoint_alternatives_until_target_filtering() {
    let fixture = Fixture::new();
    fixture.write(
        "demo/demo.act",
        "meta target(\"unix\") open verb platform_value() -> Int { return 41; }",
    );
    fixture.write(
        "demo/windows.act",
        "meta target(\"windows\") open verb platform_value() -> Int { return 99; }",
    );

    let resolver = ModuleResolver::new(&fixture.root);
    let program = parse_module(&resolver, "demo")
        .expect("target-disjoint declarations should survive module aggregation");
    assert_eq!(program.declarations.len(), 2);

    let target = TargetSpec::parse("x86_64-unknown-linux-gnu").expect("Linux target");
    let filtered = filter_program_for_target_checked(&program, &target)
        .expect("inactive target declaration should be removed before semantic analysis");
    analyze(&filtered).expect("active target declaration should analyze");
}

#[test]
fn reports_duplicate_declarations_with_both_source_locations() {
    let fixture = Fixture::new();
    fixture.write("demo/demo.act", "struct Shared { number: Int, }");
    fixture.write("demo/other.act", "struct Shared { number: Int, }");

    let error = parse_module(&ModuleResolver::new(&fixture.root), "demo")
        .expect_err("duplicate sibling declarations must fail");
    let ModuleError::DuplicateDeclaration(diagnostic) = error else {
        panic!("expected duplicate declaration diagnostic");
    };
    assert_eq!(diagnostic.kind, "struct");
    assert_eq!(diagnostic.name, "Shared");
    assert_eq!(diagnostic.first.path, fixture.root.join("demo/demo.act"));
    assert_eq!(diagnostic.second.path, fixture.root.join("demo/other.act"));
    assert_eq!(diagnostic.first.span.start, 0);
    assert_eq!(diagnostic.second.span.start, 0);
}

#[test]
fn reports_duplicate_pack_declarations_with_both_source_locations() {
    let fixture = Fixture::new();
    fixture.write(
        "demo/demo.act",
        "pack Register { erg storage: u8; layout little; fields { erg all: u8 at 0; } }",
    );
    fixture.write(
        "demo/other.act",
        "pack Register { erg storage: u8; layout little; fields { erg all: u8 at 0; } }",
    );

    let error = parse_module(&ModuleResolver::new(&fixture.root), "demo")
        .expect_err("duplicate sibling packs must fail");
    let ModuleError::DuplicateDeclaration(diagnostic) = error else {
        panic!("expected duplicate declaration diagnostic");
    };
    assert_eq!(diagnostic.kind, "pack");
    assert_eq!(diagnostic.name, "Register");
}

#[test]
fn reports_duplicate_performances_with_both_source_locations() {
    let fixture = Fixture::new();
    fixture.write("demo/demo.act", "role Marker { }");
    fixture.write("demo/first.act", "perform Marker for Int { }");
    fixture.write("demo/second.act", "perform Marker for Int { }");

    let error = parse_module(&ModuleResolver::new(&fixture.root), "demo")
        .expect_err("duplicate sibling performances must fail");
    let ModuleError::DuplicateDeclaration(diagnostic) = error else {
        panic!("expected duplicate declaration diagnostic");
    };
    assert_eq!(diagnostic.kind, "perform");
    assert_eq!(diagnostic.name, "Marker for Int");
}
