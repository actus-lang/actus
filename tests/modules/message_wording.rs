//! Bugs #57 and #58: module diagnostics name the symbol once and the module
//! an import wanted, not the file that holds it.
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use actus::lexer::scan;
use actus::modules::{ModuleError, ModuleResolver, build_compilation_plan, parse_module};
use actus::parser::parse;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("actus-wording-{stamp}"));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn write(&self, relative: &str, source: &str) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn collision_message(left: &str, right: &str) -> String {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", left);
    fixture.write("right/right.act", "open api;");
    fixture.write("right/api.act", right);
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();
    let error = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect_err("different declarations of one name must collide");
    assert_eq!(actus::diagnostics::module_diagnostic(&error).code(), "E1110");
    actus::diagnostics::module_diagnostic(&error).message().to_owned()
}

#[test]
fn a_struct_collision_names_the_struct_once() {
    let message = collision_message(
        "open struct Shape { side: Int, }",
        "open struct Shape { side: Int, corners: Int, }",
    );
    assert_eq!(message, "struct `Shape` would collide between modules `left` and `right`");
}

#[test]
fn a_native_collision_names_the_symbol_once() {
    let message = collision_message(
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
        "unsafe extern \"C\" verb shared_bridge(ins buffer: Buffer) -> Int;",
    );
    assert_eq!(
        message,
        "native symbol `shared_bridge` would collide between modules `left` and `right`"
    );
}

#[test]
fn a_configuration_import_names_the_imported_module() {
    let fixture = Fixture::new();
    fixture.write("config/config.act", "import other; open values;");
    fixture.write("config/values.act", "open const LIMIT: u8 = 30u8;");
    fixture.write("other/other.act", "");

    let error = parse_module(&ModuleResolver::new(&fixture.0), "config")
        .expect_err("configuration sources must not import modules");
    assert!(matches!(error, ModuleError::ConfigurationImport { .. }));
    assert_eq!(error.to_string(), "configuration module `config` cannot import `other`");
}

#[test]
fn a_nested_configuration_import_names_the_imported_module() {
    let fixture = Fixture::new();
    fixture.write("config/config.act", "open policy;");
    fixture.write("config/policy/policy.act", "import other::inner;");
    fixture.write("other/other.act", "");

    let error = parse_module(&ModuleResolver::new(&fixture.0), "config")
        .expect_err("nested configuration sources must not import modules");
    assert_eq!(
        error.to_string(),
        "configuration module `config::policy` cannot import `other::inner`"
    );
}
