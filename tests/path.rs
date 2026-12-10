use std::path::PathBuf;

use actus::modules::{ModuleResolver, analyze_module, exports_module};

#[test]
fn std_path_representation_module_exports_validated_storage_contracts() {
    let source_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src");
    let resolver = ModuleResolver::new(source_root);
    let exports = exports_module(&resolver, "path").expect("std path facade should resolve");
    assert_path_exports(&exports);
    analyze_module(&resolver, "path").expect("std path representation should be valid");
}

fn assert_path_exports(exports: &actus::modules::ModuleExports) {
    for (kind, name) in [
        ("struct", "Path"),
        ("enum", "PathPlatform"),
        ("enum", "PathError"),
        ("verb", "path_from_posix"),
        ("verb", "path_from_windows_utf16"),
        ("struct", "PathComponent"),
        ("struct", "PathComponents"),
        ("verb", "parent"),
        ("verb", "file_name"),
        ("verb", "file_stem"),
        ("verb", "extension"),
        ("verb", "components"),
        ("verb", "next_component"),
        ("enum", "PosixRoot"),
        ("verb", "posix_is_separator"),
        ("verb", "posix_root"),
        ("enum", "WindowsRoot"),
        ("verb", "windows_is_separator"),
        ("verb", "windows_root"),
        ("verb", "is_absolute"),
        ("verb", "is_relative"),
        ("verb", "has_root"),
        ("verb", "starts_with"),
        ("verb", "ends_with"),
        ("verb", "normalize"),
        ("verb", "join"),
        ("verb", "push"),
        ("verb", "reserve_path"),
        ("verb", "set_extension"),
        ("verb", "set_file_name"),
    ] {
        assert!(exports.contains(kind, name), "missing {kind} {name}");
    }
}

#[test]
fn std_path_platform_contracts_preserve_raw_separator_and_root_rules() {
    let source_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src/path");
    let posix = std::fs::read_to_string(source_root.join("posix.act"))
        .expect("POSIX parser source should exist");
    let windows = std::fs::read_to_string(source_root.join("windows.act"))
        .expect("Windows parser source should exist");
    for marker in ["47", "///usr//bin", "foo/bar", ".."] {
        assert!(posix.contains(marker), "missing POSIX raw fixture marker {marker}");
    }
    for marker in ["47", "92", "C:foo", "C:\\\\", "server", "share"] {
        assert!(windows.contains(marker), "missing Windows raw fixture marker {marker}");
    }
}

#[test]
fn std_path_error_contract_names_storage_invariants() {
    let source_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src/path");
    let source = std::fs::read_to_string(source_root.join("error.act"))
        .expect("path error source should exist");
    for variant in [
        "EmbeddedNull",
        "InvalidEncoding",
        "InvalidLength",
        "MissingTerminator",
        "CapacityExceeded",
        "UnsupportedPlatform",
    ] {
        assert!(source.contains(variant), "missing PathError variant {variant}");
    }
}

/// The diagnostic code of analysing `source` against the standard library, or `accepted`.
fn std_outcome(source: &str) -> String {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("source should parse");
    let resolver =
        ModuleResolver::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("library/std/src"));
    match actus::modules::analyze_with_imports(&program, &resolver) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::module_diagnostic(&error).code().to_owned(),
    }
}

/// A program that builds the path `/a` and runs `body` in the arm that holds it as `p`.
fn with_path(body: &str) -> String {
    format!(
        "import path;\n\
         verb raw_path() -> Buffer {{ erg raw = Buffer[0]; append(ins raw, 47); append(ins raw, 97); append(ins raw, 0); return raw; }}\n\
         verb main() -> Int {{ erg r = path::path_from_posix(storage: dat raw_path()); \
         return case dat r {{ Result.Ok(p) => {{ {body} }}, Result.Err(_) => 9, }}; }}\n"
    )
}

/// REQ-VIEW-0078
#[test]
fn a_path_component_is_a_view_whose_single_origin_is_the_abs_path_argument() {
    for (label, source, expected) in [
        (
            "returned through the abs path parameter",
            "import path;\nverb name_of(abs p: Path) -> Option[abs PathComponent] { return path::file_name(self: abs p); }\nverb main() -> Int { return 0; }\n".to_owned(),
            "accepted",
        ),
        (
            "returned from a local path",
            "import path;\nverb raw_path() -> Buffer { erg raw = Buffer[0]; append(ins raw, 0); return raw; }\n\
             verb name_of() -> Option[abs PathComponent] { erg r = path::path_from_posix(storage: dat raw_path()); \
             return case dat r { Result.Ok(p) => path::file_name(self: abs p), Result.Err(_) => Option[abs PathComponent].None, }; }\n\
             verb main() -> Int { return 0; }\n".to_owned(),
            "E1018",
        ),
        (
            "the path dropped while the file name lives",
            with_path("erg found = path::file_name(self: abs p); drop(p); return case dat found { Option.Some(c) => c.length, Option.None => 0, };"),
            "E1009",
        ),
        (
            "the path moved while the parent lives",
            with_path("erg found = path::parent(self: abs p); erg q = p; return 0;"),
            "E1011",
        ),
        (
            "the path dropped after the component's scope",
            with_path("erg n = 0; { erg found = path::file_name(self: abs p); n = case dat found { Option.Some(c) => c.length, Option.None => 0, }; } drop(p); return n;"),
            "accepted",
        ),
    ] {
        assert_eq!(std_outcome(&source), expected, "{label}");
    }
}

/// C bridges with the shapes of the `std::fs` path bridges: the runtime takes a native C view
/// of the `abs` path for the call (ADR-0040) and writes or receives the other path.
const PATH_BRIDGES: &str = "import path;\n\
    \"\"\"Resolves `path` into `output`.\"\"\"\n\
    unsafe extern \"C\" verb resolve_into(abs path: Path, ins output: Path) -> Int;\n\
    \"\"\"Reads `path` and receives `output`.\"\"\"\n\
    unsafe extern \"C\" verb take_path(abs path: Path, dat output: Path) -> Int;\n\
    \"\"\"Receives `output` and reads `path`.\"\"\"\n\
    unsafe extern \"C\" verb take_then_view(dat output: Path, abs path: Path) -> Int;\n";

/// REQ-VIEW-0079, REQ-VIEW-0097, BUG-0210
#[test]
fn the_source_of_a_native_path_view_is_not_changed_or_handed_over_during_the_call() {
    for (label, verb, expected) in [
        (
            "distinct paths",
            "verb f(abs p: Path, erg q: Path) -> Int { erg a = resolve_into(path: abs p, output: ins q); return take_path(path: abs p, output: dat q); }",
            "accepted",
        ),
        (
            "the viewed path written by the call",
            "verb f(erg p: Path) -> Int { return resolve_into(path: abs p, output: ins p); }",
            "E1065",
        ),
        (
            "the viewed path handed over by the call",
            "verb f(erg p: Path) -> Int { return take_path(path: abs p, output: dat p); }",
            "E1065",
        ),
        (
            "the viewed path handed over first",
            "verb f(erg p: Path) -> Int { return take_then_view(output: dat p, path: abs p); }",
            "E1065",
        ),
    ] {
        let source = format!("{PATH_BRIDGES}{verb}\nverb main() -> Int {{ return 0; }}\n");
        assert_eq!(std_outcome(&source), expected, "{label}");
    }
}
