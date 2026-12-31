//! REQ-TYPE-0025: a type declaration carries the identity of its provider, and
//! every position that names a type carries the identity of the declaration it
//! names.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::ast::{DeclarationId, Expr, Pattern, Program, RoleId, Stmt, TopLevelDecl};
use actus::lexer::scan;
use actus::modules::{ModuleResolver, build_compilation_plan};
use actus::parser::parse;

use super::type_positions::unresolved_positions;

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary directory.
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let stamp = unique_suffix();
        let root = std::env::temp_dir().join(format!("actus-type-identity-{stamp}"));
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

fn parsed(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    parse(tokens).expect("fixture parses")
}

fn type_identities(program: &Program) -> Vec<(String, Option<String>)> {
    program
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            TopLevelDecl::Struct(value) => Some((value.name.clone(), value.identity)),
            TopLevelDecl::Enum(value) => Some((value.name.clone(), value.identity)),
            TopLevelDecl::Pack(value) => Some((value.name.clone(), value.identity)),
            TopLevelDecl::Role(value) => Some((value.name.clone(), value.identity)),
            _ => None,
        })
        .map(|(name, identity)| {
            (name, identity.map(|id: DeclarationId| id.canonical_key().to_owned()))
        })
        .collect()
}

const PROVIDER: &str = "\"\"\"Shape of the provider.\"\"\"\nopen struct Shape { side: Int, }\n\
\"\"\"Mode of the provider.\"\"\"\nopen enum Mode { Idle, Busy(Int), }\n\
\"\"\"Role of the provider.\"\"\"\nopen role Speaker { verb speak(abs self: Self) -> Int; }\n\
\"\"\"Pack of the provider.\"\"\"\nopen pack Word { erg storage: Array[u8, 8]; layout little; fields { erg low: u64 at 0; } }\n";

fn provider_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", PROVIDER);
    fixture
}

/// REQ-TYPE-0025
#[test]
fn an_imported_type_keeps_the_identity_of_the_module_that_declares_it() {
    let fixture = provider_fixture();
    let plan = build_compilation_plan(
        &parsed("import left; verb main() -> Int { return 0; }"),
        &ModuleResolver::new(&fixture.0),
    )
    .expect("plan");
    let package = plan.units()[0].identity().package().to_owned();
    for (name, identity) in type_identities(plan.caller()) {
        assert_eq!(identity, Some(format!("{package}::left::{name}")), "{name}");
    }
    assert_eq!(type_identities(plan.caller()).len(), 4);
}

/// REQ-TYPE-0025
#[test]
fn a_type_of_the_program_itself_has_the_identity_of_the_root_module() {
    let fixture = Fixture::new();
    let plan = build_compilation_plan(
        &parsed("struct Own { n: Int, } enum Pick { A, } verb main() -> Int { return 0; }"),
        &ModuleResolver::new(&fixture.0),
    )
    .expect("plan");
    let package = plan.package_identity().to_owned();
    for (name, identity) in type_identities(plan.caller()) {
        assert_eq!(identity, Some(format!("{package}::<root>::{name}")), "{name}");
    }
}

const USES: &str = "\
import left;\n\
struct Own { first: left::Shape, erg words: Array[left::Word, 2], }\n\
enum Pick[T] { None, Some(T), }\n\
perform left::Speaker for Own { verb speak(abs self: Own) -> Int { return 1; } }\n\
perform Drop for Own { verb drop(ins self: Own) -> Int { return 0; } }\n\
verb pick[T](abs item: T) -> Pick[T] { return Pick[T].Some(item); }\n\
verb via[T: left::Speaker](abs item: T) -> Int { return 0; }\n\
struct Table[N: Usize] { erg cells: Array[Int, N], }\n\
verb read(abs mode: left::Mode) -> Int {\n\
    return case mode { left::Mode.Idle => 0, left::Mode.Busy(count) => count, };\n\
}\n\
verb main() -> Int {\n\
    erg own: Own = Own { first: left::Shape { side: 3 }, words: Array[left::Word, 2](), };\n\
    erg mode: left::Mode = left::Mode.Busy(4);\n\
    erg wide: u64 = 4 as u64;\n\
    return read(mode: abs mode) + own.first.side + wide as Int;\n\
}\n";

/// REQ-TYPE-0025
#[test]
fn no_type_position_of_a_plan_is_left_without_an_identity() {
    let fixture = provider_fixture();
    let plan =
        build_compilation_plan(&parsed(USES), &ModuleResolver::new(&fixture.0)).expect("plan");
    let mut found = unresolved_positions(plan.caller());
    found.extend(unresolved_positions(plan.local()));
    for unit in plan.units() {
        found.extend(unresolved_positions(unit.implementation()));
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// REQ-TYPE-0025
#[test]
fn a_perform_and_a_variant_pattern_name_the_declaration_they_answer() {
    let fixture = provider_fixture();
    let plan =
        build_compilation_plan(&parsed(USES), &ModuleResolver::new(&fixture.0)).expect("plan");
    let package = plan.units()[0].identity().package().to_owned();
    let mut role = None;
    let mut enums = Vec::new();
    for declaration in &plan.caller().declarations {
        match declaration {
            TopLevelDecl::Perform(perform) if perform.role_name != "Drop" => {
                role = perform.role.and_then(RoleId::declaration);
            }
            TopLevelDecl::Perform(perform) => {
                assert_eq!(
                    perform.role,
                    Some(RoleId::Drop),
                    "the role of the language is no declaration"
                );
            }
            TopLevelDecl::Verb(verb) if verb.name == "read" => {
                let Stmt::Return { value: Expr::Case { branches, .. }, .. } =
                    &verb.body.statements[0]
                else {
                    panic!("read returns a case");
                };
                for branch in branches {
                    let Pattern::Variant { enum_type, .. } = &branch.pattern else { continue };
                    enums.push(enum_type.as_ref().and_then(|ty| ty.resolved));
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        role.map(|id| id.canonical_key().to_owned()),
        Some(format!("{package}::left::Speaker"))
    );
    let expected = Some(format!("{package}::left::Mode"));
    assert_eq!(enums.len(), 2);
    for found in enums {
        assert_eq!(found.map(|id| id.canonical_key().to_owned()), expected);
    }
}

/// REQ-TYPE-0025
#[test]
fn the_standard_library_has_no_type_position_without_an_identity() {
    let std_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src");
    let program = parsed(
        "import { open time, open io, open fs, open path, open string, open region, open wire, \
         open charmap, open process, open volatile }; verb main() -> Int { return 0; }",
    );
    let plan = build_compilation_plan(&program, &ModuleResolver::new(std_root)).expect("plan");
    let mut found = unresolved_positions(plan.caller());
    for unit in plan.units() {
        found.extend(unresolved_positions(unit.implementation()));
    }
    assert!(plan.units().len() >= 5, "the standard library units are in the plan");
    assert!(found.is_empty(), "{found:#?}");
}
