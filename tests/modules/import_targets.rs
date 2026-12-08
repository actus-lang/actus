//! What an import path and an import selection name (ADR-0110, 2026-12-08):
//! a path names modules only, a selection names exports only.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::diagnostics::module_diagnostic;
use actus::lexer::scan;
use actus::modules::{
    ImportTargetCause, ModuleError, ModuleResolutionError, ModuleResolver, build_compilation_plan,
};
use actus::parser::parse;

/// A program `app` with the local module `local` and the path dependency
/// `tools`, a library whose root opens the module `tools::tools`.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-import-targets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        let fixture = Self { root };
        fixture.write("lib3/src/lib.act", "open tools;");
        fixture.write("lib3/src/tools/tools.act", "open verbs;");
        fixture.write(
            "lib3/src/tools/verbs.act",
            "open verb one() -> Int { return 1; } open verb two() -> Int { return 2; } \
             open verb three() -> Int { return 3; }",
        );
        fixture.write("app/local/local.act", "open parts;");
        fixture.write("app/local/parts.act", "open verb four() -> Int { return 4; }");
        fixture
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture parent");
        fs::write(path, source).expect("write fixture source");
    }

    fn resolver(&self) -> ModuleResolver {
        let dependencies = BTreeMap::from([("tools".to_owned(), self.root.join("lib3/src"))]);
        ModuleResolver::with_dependencies(self.root.join("app"), &dependencies)
    }

    /// The error of building the plan of `source`.
    fn error(&self, source: &str) -> ModuleError {
        build_compilation_plan(&parse_source(source), &self.resolver())
            .expect_err("the import should be rejected")
    }

    fn accepts(&self, source: &str) {
        build_compilation_plan(&parse_source(source), &self.resolver())
            .unwrap_or_else(|error| panic!("`{source}` should be accepted: {error}"));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn parse_source(source: &str) -> actus::ast::Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    parse(tokens).expect("source should parse")
}

/// The code and the message of `error`.
fn reported(error: &ModuleError) -> (String, String) {
    let diagnostic = module_diagnostic(error);
    (diagnostic.code().to_owned(), error.to_string())
}

fn cause(error: &ModuleError) -> &ImportTargetCause {
    match error {
        ModuleError::ImportTarget(failure) => &failure.cause,
        other => panic!("expected an import target failure, got {other:?}"),
    }
}

/// REQ-MOD-0015
#[test]
fn a_path_segment_that_names_a_verb_of_a_package_is_e1158() {
    let fixture = Fixture::new();
    let error = fixture.error("import tools::one; verb main() {}");
    assert_eq!(cause(&error), &ImportTargetCause::Declaration { kind: "verb" });
    assert_eq!(
        reported(&error),
        (
            "E1158".to_owned(),
            "`one` is a verb that `tools` exports, not a module: an import path names only \
             modules; select it with `import { tools { one } };` or call `tools::one`"
                .to_owned()
        )
    );
}

/// REQ-MOD-0015
#[test]
fn a_path_segment_that_names_a_verb_of_a_local_module_is_e1158() {
    let fixture = Fixture::new();
    let error = fixture.error("import local::four; verb main() {}");
    assert_eq!(
        reported(&error),
        (
            "E1158".to_owned(),
            "`four` is a verb that `local` exports, not a module: an import path names only \
             modules; select it with `import { local { four } };` or call `local::four`"
                .to_owned()
        )
    );
}

/// REQ-MOD-0015
#[test]
fn a_path_segment_names_the_kind_of_the_declaration() {
    let fixture = Fixture::new();
    fixture.write(
        "app/kinds/kinds.act",
        "open shapes; open unsafe extern \"C\" verb bridge() -> Int;",
    );
    fixture.write(
        "app/kinds/shapes.act",
        "open struct Point { x: Int, } open enum Mode { On, } open const LIMIT: Int = 3; \
         open role Shape { verb area(abs self: Self) -> Int; }",
    );
    for (name, kind, fix) in [
        ("Point", "a struct", "write"),
        ("Mode", "an enum", "write"),
        ("LIMIT", "a constant", "write"),
        ("Shape", "a role", "write"),
        ("bridge", "an external verb", "call"),
    ] {
        let error = fixture.error(&format!("import kinds::{name}; verb main() {{}}"));
        let (code, message) = reported(&error);
        assert_eq!(code, "E1158", "{name}: {message}");
        assert!(
            message.starts_with(&format!("`{name}` is {kind} that `kinds` exports, not a module"))
                && message.ends_with(&format!("or {fix} `kinds::{name}`")),
            "{name}: {message}"
        );
    }
}

/// REQ-MOD-0015
#[test]
fn a_path_segment_that_names_a_file_of_the_module_is_e1158() {
    let fixture = Fixture::new();
    let error = fixture.error("import local::parts; verb main() {}");
    assert_eq!(cause(&error), &ImportTargetCause::FileOfModule);
    assert_eq!(
        reported(&error),
        (
            "E1158".to_owned(),
            "`parts` is a file of module `local`, not a module: its declarations belong to \
             `local`; import `local`"
                .to_owned()
        )
    );
}

/// REQ-MOD-0016
#[test]
fn a_path_segment_that_names_nothing_is_e1100() {
    let fixture = Fixture::new();
    for module in ["tools", "local"] {
        let error = fixture.error(&format!("import {module}::nothing; verb main() {{}}"));
        assert_eq!(cause(&error), &ImportTargetCause::NoMember);
        assert_eq!(
            reported(&error),
            (
                "E1100".to_owned(),
                format!("module `{module}` has no child module or declaration `nothing`")
            )
        );
    }
}

/// REQ-MOD-0017
#[test]
fn a_child_directory_that_the_facade_does_not_open_stays_e1108() {
    let fixture = Fixture::new();
    fixture.write("app/shapes/shapes.act", "open size;");
    fixture.write("app/shapes/size.act", "open verb side() -> Int { return 2; }");
    fixture.write("app/shapes/circle/circle.act", "open area;");
    fixture.write("app/shapes/circle/area.act", "open verb area() -> Int { return 1; }");
    let error = fixture.error("import shapes::circle; verb main() {}");
    // Joined part by part, so the text has the separator of the platform.
    let facade = fixture.root.join("app").join("shapes").join("shapes.act");
    assert!(matches!(
        &error,
        ModuleError::Resolution(ModuleResolutionError::UnopenedChild { facade: reported, unit_only: false, .. })
            if *reported == facade
    ));
    assert_eq!(
        reported(&error),
        (
            "E1108".to_owned(),
            format!(
                "module `shapes::circle` exists, but the facade `{}` of `shapes` does not open \
                 it, so `shapes` does not export it; add `open circle;` to that facade",
                facade.display()
            )
        )
    );
    assert_eq!(
        module_diagnostic(&error).source_path(),
        Some(facade.display().to_string()).as_deref()
    );
}

/// REQ-MOD-0017
#[test]
fn a_child_opened_for_its_unit_only_stays_e1108() {
    let fixture = Fixture::new();
    fixture.write("app/rings/rings.act", "open unit ring;");
    fixture.write("app/rings/ring/ring.act", "open inner;");
    fixture.write("app/rings/ring/inner.act", "open verb inner() -> Int { return 1; }");
    let error = fixture.error("import rings::ring; verb main() {}");
    let (code, message) = reported(&error);
    assert_eq!(code, "E1108");
    assert!(
        message.starts_with("module `rings::ring` exists, but the facade `")
            && message.ends_with(
                "of `rings` opens it only for its own unit with `open unit ring;`; write \
                 `open ring;` in that facade to export it"
            ),
        "{message}"
    );
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_of_a_name_the_package_does_not_export_is_e1159() {
    let fixture = Fixture::new();
    let error = fixture.error("import { tools { nothing } }; verb main() {}");
    assert_eq!(cause(&error), &ImportTargetCause::NotExported { suggestion: None });
    assert_eq!(
        reported(&error),
        ("E1159".to_owned(), "`tools` exports no declaration `nothing`".to_owned())
    );
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_close_to_one_export_offers_it() {
    let fixture = Fixture::new();
    let error = fixture.error("import { tools { onee } }; verb main() {}");
    assert_eq!(
        reported(&error),
        (
            "E1159".to_owned(),
            "`tools` exports no declaration `onee`; did you mean `one`?".to_owned()
        )
    );
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_is_checked_in_open_imports_and_local_modules() {
    let fixture = Fixture::new();
    for source in [
        "import { open tools { nothing } }; verb main() {}",
        "import { local { nothing } }; verb main() {}",
        "import { open local { nothing } }; verb main() {}",
    ] {
        let (code, message) = reported(&fixture.error(source));
        assert_eq!(code, "E1159", "{source}: {message}");
        assert!(message.ends_with("exports no declaration `nothing`"), "{source}: {message}");
    }
}

/// REQ-MOD-0018, BUG-0214
#[test]
fn a_selection_written_in_a_module_is_checked() {
    let fixture = Fixture::new();
    fixture.write("app/local/user.act", "import { tools { nothing } };");
    let (code, message) = reported(&fixture.error("import local; verb main() {}"));
    assert_eq!(code, "E1159", "{message}");
    assert_eq!(message, "`tools` exports no declaration `nothing`");
}

/// REQ-MOD-0018
#[test]
fn a_selection_from_a_child_module_of_another_unit_is_e1159() {
    let fixture = Fixture::new();
    let (code, message) =
        reported(&fixture.error("import { tools::tools { nothing } }; verb main() {}"));
    assert_eq!(code, "E1159", "{message}");
    assert_eq!(message, "`tools::tools` exports no declaration `nothing`");
}

/// REQ-MOD-0019, BUG-0214
#[test]
fn a_name_selected_twice_is_e1159() {
    let fixture = Fixture::new();
    let error = fixture.error("import { tools { one, one } }; verb main() {}");
    assert_eq!(cause(&error), &ImportTargetCause::SelectedTwice);
    assert_eq!(
        reported(&error),
        ("E1159".to_owned(), "`one` is selected twice from `tools`".to_owned())
    );
}

/// REQ-MOD-0018
#[test]
fn a_selection_of_exported_names_is_accepted() {
    let fixture = Fixture::new();
    fixture.accepts("import { tools { one, two } }; verb main() -> Int { return one() + two(); }");
    fixture.accepts("import { local { four } }; verb main() -> Int { return four(); }");
    fixture.accepts("import { open tools { three } }; verb main() -> Int { return three(); }");
}

/// REQ-MOD-0015, REQ-MOD-0018
#[test]
fn a_plain_import_of_a_module_is_unchanged() {
    let fixture = Fixture::new();
    fixture.accepts("import tools; verb main() -> Int { return tools::one(); }");
    fixture.accepts("import local; verb main() -> Int { return local::four(); }");
    fixture.accepts("import tools::tools; verb main() -> Int { return tools::two(); }");
}
