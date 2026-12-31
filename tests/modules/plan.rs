use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::lexer::scan;
use actus::modules::{
    ModuleError, ModuleObjectOwner, ModuleResolver, build_compilation_plan,
    build_test_compilation_plan,
};
use actus::parser::parse;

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
        let root = std::env::temp_dir().join(format!("actus-plan-{stamp}"));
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

#[test]
fn compilation_plan_separates_public_caller_and_internal_module_units() {
    let fixture = Fixture::new();
    fixture.write("math/math.act", "open ops;");
    fixture.write(
        "math/ops.act",
        "verb hidden() -> Int { return 41; } open verb add() -> Int { return hidden() + 1; }",
    );
    let (tokens, errors) = scan("import math; verb main() -> Int { return add(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    assert_eq!(plan.units().len(), 1);
    assert!(plan.caller().declarations.iter().all(|declaration| {
        !matches!(declaration, actus::ast::TopLevelDecl::Verb(verb) if verb.name == "hidden")
    }));
    assert!(plan.units()[0].implementation().declarations.iter().any(|declaration| {
        matches!(declaration, actus::ast::TopLevelDecl::Verb(verb) if verb.name == "hidden")
    }));
}

/// REQ-CG-0016
#[test]
fn imported_verbs_name_the_unit_that_defines_them() {
    for source in [
        "import math; verb main() -> Int { return math::add(); }",
        "import { open math }; verb main() -> Int { return add(); }",
    ] {
        let fixture = Fixture::new();
        fixture.write("math/math.act", "open ops;");
        fixture.write("math/ops.act", "open verb add() -> Int { return 1; }");
        let (tokens, errors) = scan(source);
        assert!(errors.is_empty());
        let program = parse(tokens).unwrap();

        let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
        let providers = plan
            .caller()
            .declarations
            .iter()
            .filter_map(|declaration| match declaration {
                actus::ast::TopLevelDecl::ExternalVerb(verb) if verb.name.ends_with("add") => {
                    Some(verb.provider_namespace.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        // The root package is named after the source directory here, and
        // `_` is written `_5f` in a package name.
        let package = fixture.0.file_name().unwrap().to_str().unwrap().replace('-', "_");
        let package = package.replace('_', "_5f");
        let expected = format!("actus_mod_{}_{package}_4_math", package.len());
        assert!(!providers.is_empty(), "{source}");
        assert!(
            providers.iter().all(|provider| provider.as_deref() == Some(expected.as_str())),
            "{source}: {providers:?}"
        );
    }
}

#[test]
fn compilation_plan_rejects_repeated_module_imports() {
    let fixture = Fixture::new();
    fixture.write("math/math.act", "open ops;");
    fixture.write("math/ops.act", "open verb add() -> Int { return 1; }");
    let (tokens, errors) = scan("import math; import math; verb main() -> Int { return add(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let error = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect_err("repeated imports must be rejected");
    assert!(
        matches!(error, ModuleError::ImportBindingCollision { ref binding, .. } if binding == "math")
    );
    assert_eq!(actus::diagnostics::module_diagnostic(&error).code(), "E1115");
}

#[test]
fn rejects_duplicate_local_import_bindings_before_module_resolution() {
    let (tokens, errors) =
        scan("import left as device; import right as device; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();
    let error = build_compilation_plan(&program, &ModuleResolver::new(std::path::Path::new(".")))
        .expect_err("duplicate aliases must be rejected before resolving modules");
    assert!(matches!(
        error,
        ModuleError::ImportBindingCollision { ref binding, .. } if binding == "device"
    ));
    assert_eq!(actus::diagnostics::module_diagnostic(&error).code(), "E1115");
}

#[test]
fn nested_sibling_facade_preserves_transitive_public_verbs_in_object_plan() {
    let fixture = Fixture::new();
    fixture.write("app/app.act", "open runtime; open resident;");
    fixture.write("app/runtime/runtime.act", "open api;");
    fixture.write("app/runtime/api.act", "open verb allocate_slot_index() -> u32 { return 1u32; }");
    fixture.write(
        "app/resident.act",
        "open runtime; open verb resident_step() -> u32 { return allocate_slot_index(); }",
    );
    let (tokens, errors) =
        scan("import app; verb main() -> Int { return app::allocate_slot_index() as Int; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    assert!(plan.caller().declarations.iter().any(|declaration| {
        matches!(declaration, actus::ast::TopLevelDecl::ExternalVerb(verb) if verb.name == "app::allocate_slot_index")
    }));
    let object_plan = plan.object_plan().unwrap();
    assert!(
        object_plan.units()[1].exported_verbs().iter().any(|name| name == "allocate_slot_index")
    );
}

/// REQ-MOD-0008
#[test]
fn different_verbs_of_one_name_in_two_modules_get_two_native_symbols() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", "open verb shared() -> Int { return 1; }");
    fixture.write("right/right.act", "open api;");
    fixture.write("right/api.act", "open verb shared() -> Int { return 2; }");
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("verbs of two modules are two declarations");
    let object_plan = plan.object_plan().expect("the object plan keeps both units");
    let symbols = object_plan.units()[1..]
        .iter()
        .map(|unit| unit.namespace().symbol_prefix().to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(symbols.len(), 2, "two units, two symbol prefixes: {symbols:?}");
}

#[test]
fn deduplicates_compatible_external_symbols_across_modules() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open bridge;");
    fixture.write(
        "left/bridge.act",
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    fixture.write("right/right.act", "open bridge;");
    fixture.write(
        "right/bridge.act",
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("compatible external ABI declarations should be shared");
}

#[test]
fn identical_enums_of_two_modules_are_two_types_across_nested_module_scopes() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", "open enum SharedError { Missing, }");
    fixture.write("right/right.act", "open api;");
    fixture.write("right/api.act", "open enum SharedError { Missing, }");
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("identical enums of two modules are two types");
    assert_eq!(enum_names(&plan), vec!["left::SharedError", "right::SharedError"]);
}

#[test]
fn identical_enums_reached_through_two_facades_are_two_types() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write(
        "left/api.act",
        "open enum SharedError { Missing, } unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    fixture.write("right/right.act", "open api;");
    fixture.write(
        "right/api.act",
        "open enum SharedError { Missing, } unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();
    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("identical enums through two facades are two types");
    assert_eq!(enum_names(&plan), vec!["left::SharedError", "right::SharedError"]);

    plan.object_plan().expect("two enums should build an object plan");
}

/// REQ-MOD-0008, BUG-0187
#[test]
fn identical_verbs_of_two_modules_are_two_declarations_and_not_merged() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", "open verb shared() -> Int { return 1; }");
    fixture.write("right/right.act", "open api;");
    fixture.write("right/api.act", "open verb shared() -> Int { return 1; }");
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("identical verbs of two modules have two symbols and are both kept");
    let kept = plan
        .caller()
        .declarations
        .iter()
        .filter(|declaration| {
            matches!(declaration, actus::ast::TopLevelDecl::ExternalVerb(verb) if verb.name.ends_with("shared"))
        })
        .count();
    assert_eq!(kept, 2, "each module's verb stays a declaration of its own");
}

/// REQ-MOD-0009
#[test]
fn identical_externs_of_two_modules_still_build_an_object_plan() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write(
        "left/api.act",
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    fixture.write("right/right.act", "open api;");
    fixture.write(
        "right/api.act",
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();
    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect("identical externs are one C symbol");

    plan.object_plan().expect("identical externs should build an object plan");
}

#[test]
fn rejects_incompatible_external_symbols_across_modules() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open bridge;");
    fixture.write(
        "left/bridge.act",
        "unsafe extern \"C\" verb shared_bridge(abs buffer: Buffer) -> Int;",
    );
    fixture.write("right/right.act", "open bridge;");
    fixture.write(
        "right/bridge.act",
        "unsafe extern \"C\" verb shared_bridge(ins buffer: Buffer) -> Int;",
    );
    let (tokens, errors) = scan("import left; import right; verb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let error = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0))
        .expect_err("incompatible external ABI declarations must fail");
    assert!(
        matches!(error, ModuleError::SymbolCollision { ref symbol, .. } if symbol == "native symbol `shared_bridge`")
    );
    assert_eq!(actus::diagnostics::module_diagnostic(&error).code(), "E1110");
}

#[test]
fn object_plan_orders_root_and_imported_units_by_canonical_module_path() {
    let fixture = Fixture::new();
    fixture.write("zeta/zeta.act", "open api;");
    fixture.write("zeta/api.act", "open verb zed() -> Int { return 1; }");
    fixture.write("alpha/alpha.act", "open api;");
    fixture.write("alpha/api.act", "open verb aye() -> Int { return 2; }");
    let (tokens, errors) =
        scan("import zeta; import alpha; verb main() -> Int { return zed() + aye(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    assert!(matches!(objects.units()[0].owner(), ModuleObjectOwner::Root));
    assert!(matches!(
        objects.units()[1].owner(),
        ModuleObjectOwner::Imported { module_path } if module_path == "alpha"
    ));
    assert!(matches!(
        objects.units()[2].owner(),
        ModuleObjectOwner::Imported { module_path } if module_path == "zeta"
    ));
}

#[test]
fn object_metadata_lists_only_facade_exported_verbs() {
    let fixture = Fixture::new();
    fixture.write("runtime/runtime.act", "open api;");
    fixture.write(
        "runtime/api.act",
        "open verb read() -> Int { return private_bridge(); } verb private_bridge() -> Int { return 1; }",
    );
    let (tokens, errors) = scan("import runtime; verb main() -> Int { return read(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let exported = objects.units()[1].exported_verbs();
    assert_eq!(exported, &["read".to_owned()]);
}

#[test]
fn object_metadata_keeps_private_verbs_for_transitive_friend_dependencies() {
    let fixture = Fixture::new();
    fixture.write("runner/runner.act", "open reports;");
    fixture.write("runner/reports.act", "import shared;");
    fixture.write("shared/shared.act", "verb private_helper() -> Int { return 1; }");
    let (tokens, errors) =
        scan("import { open runner }; meta test\nverb main() -> Int { return 0; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_test_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let shared = objects.units().iter().find(|unit| {
        matches!(unit.owner(), ModuleObjectOwner::Imported { module_path } if module_path == "shared")
    }).expect("transitive dependency object should exist");
    assert_eq!(shared.exported_verbs(), &["private_helper".to_owned()]);
}

#[test]
fn imported_object_program_preserves_imports_but_excludes_facade_directives() {
    let fixture = Fixture::new();
    fixture.write("math/math.act", "open ops;");
    fixture.write("math/ops.act", "open verb add() -> Int { return 1; }");
    let (tokens, errors) = scan("import math; verb main() -> Int { return add(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let object = objects.units()[1].program();
    assert!(
        object.declarations.iter().all(|declaration| {
            !matches!(declaration, actus::ast::TopLevelDecl::OpenSibling(_))
        })
    );
}

#[test]
fn imported_object_program_carries_only_facade_exported_constants() {
    let fixture = Fixture::new();
    fixture.write("config/config.act", "open values;");
    fixture.write(
        "config/values.act",
        "open const BUFFER_STRIDE: u16 = 24u16; const PRIVATE_STRIDE: u16 = 7u16;",
    );
    fixture.write("feature/feature.act", "open implementation;");
    fixture.write(
        "feature/implementation.act",
        "import config; open verb stride() -> u16 { return config::BUFFER_STRIDE; }",
    );
    let (tokens, errors) = scan("import feature; verb main() -> Int { return stride() as Int; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let feature = objects
        .units()
        .iter()
        .find(|unit| matches!(unit.owner(), ModuleObjectOwner::Imported { module_path } if module_path == "feature"))
        .expect("feature object should be present");
    assert!(feature.program().declarations.iter().any(|declaration| {
        matches!(
            declaration,
            actus::ast::TopLevelDecl::Constant(constant)
                if constant.name == "BUFFER_STRIDE"
        )
    }));
    assert!(!feature.program().declarations.iter().any(|declaration| {
        matches!(
            declaration,
            actus::ast::TopLevelDecl::Constant(constant)
                if constant.name == "PRIVATE_STRIDE"
        )
    }));
}

#[test]
fn imported_object_program_collects_transitive_facade_constants() {
    let fixture = Fixture::new();
    fixture.write("config/config.act", "open values;");
    fixture.write("config/values.act", "open const BUFFER_STRIDE: u16 = 24u16;");
    fixture.write("bridge/bridge.act", "open implementation;");
    fixture.write(
        "bridge/implementation.act",
        "import config; open const EXPORTED_STRIDE: u16 = config::BUFFER_STRIDE;",
    );
    fixture.write("feature/feature.act", "open implementation;");
    fixture.write(
        "feature/implementation.act",
        "import bridge; open verb stride() -> u16 { return bridge::EXPORTED_STRIDE; }",
    );
    let (tokens, errors) = scan("import feature; verb main() -> Int { return stride() as Int; }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let feature = objects
        .units()
        .iter()
        .find(|unit| matches!(unit.owner(), ModuleObjectOwner::Imported { module_path } if module_path == "feature"))
        .expect("feature object should be present");
    let constants = feature
        .program()
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            actus::ast::TopLevelDecl::Constant(constant) => Some(constant.name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(constants.contains(&"EXPORTED_STRIDE"));
    // The constant of `config` is there under its identity: no import of `feature` names it.
    assert!(constants.iter().any(|name| name.starts_with('@') && name.ends_with("BUFFER_STRIDE")));
    assert!(!constants.contains(&"BUFFER_STRIDE"));
}

#[test]
fn hierarchical_child_implementation_has_one_parent_object_owner() {
    let fixture = Fixture::new();
    fixture.write("device/device.act", "open runtime;");
    fixture.write("device/runtime/runtime.act", "open api;");
    fixture.write(
        "device/runtime/api.act",
        "verb private_helper() -> Int { return 41; } open verb read() -> Int { return private_helper() + 1; }",
    );
    let (tokens, errors) = scan("import device; verb main() -> Int { return read(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();

    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    assert_eq!(objects.units().len(), 2);
    assert!(matches!(
        objects.units()[1].owner(),
        ModuleObjectOwner::Imported { module_path } if module_path == "device"
    ));
    assert!(objects.units()[1].program().declarations.iter().any(|declaration| {
        matches!(declaration, actus::ast::TopLevelDecl::Verb(verb) if verb.name == "private_helper")
    }));
    assert_eq!(objects.units()[1].exported_verbs(), &["read".to_owned()]);
}

/// The names of the enums the caller of `plan` holds, in order.
fn enum_names(plan: &actus::modules::ModuleCompilationPlan) -> Vec<String> {
    let mut names = plan
        .caller()
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            actus::ast::TopLevelDecl::Enum(definition) => Some(definition.name.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// REQ-CG-0019
#[test]
fn the_object_of_a_module_holds_both_types_of_one_name_that_its_imports_export() {
    let fixture = Fixture::new();
    fixture.write("left/left.act", "open api;");
    fixture.write("left/api.act", "open enum SharedError { Missing, }");
    fixture.write("right/right.act", "open api;");
    fixture.write("right/api.act", "open enum SharedError { Missing, }");
    fixture.write("user/user.act", "open api;");
    fixture
        .write("user/api.act", "import left; import right; open verb ping() -> Int { return 1; }");
    let (tokens, errors) = scan("import user; verb main() -> Int { return user::ping(); }");
    assert!(errors.is_empty());
    let program = parse(tokens).unwrap();
    let plan = build_compilation_plan(&program, &ModuleResolver::new(&fixture.0)).unwrap();
    let objects = plan.object_plan().unwrap();
    let user = objects
        .units()
        .iter()
        .find(|unit| matches!(unit.owner(), ModuleObjectOwner::Imported { module_path } if module_path == "user"))
        .expect("the user unit");
    let enums = user
        .program()
        .declarations
        .iter()
        .filter_map(|declaration| match declaration {
            actus::ast::TopLevelDecl::Enum(definition) => Some(definition.name.clone()),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        enums.into_iter().collect::<Vec<_>>(),
        vec!["left::SharedError".to_owned(), "right::SharedError".to_owned()],
        "the object of `user` holds the enum of each module it imports"
    );
}
