use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const FORBIDDEN_FILENAMES: &[&str] = &[
    "utils.rs",
    "helpers.rs",
    "common.rs",
    "misc.rs",
    "support.rs",
    "implementation.rs",
    "entry.rs",
    "core.rs",
    "base.rs",
    "impl.rs",
    "stuff.rs",
    "utils.act",
    "helpers.act",
    "common.act",
    "misc.act",
];

const RUST_KEYWORD_FILENAMES: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while", "yield",
];

fn source_relative(path: &Path) -> String {
    path.strip_prefix(repository_path(".")).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn repository_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn child_directories(directory: &Path) -> Vec<PathBuf> {
    fs::read_dir(directory)
        .expect("architecture fixture directory should be readable")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            path.is_dir().then_some(path)
        })
        .collect()
}

fn has_direct_act_file(directory: &Path) -> bool {
    fs::read_dir(directory)
        .expect("Actus source directory should be readable")
        .filter_map(Result::ok)
        .any(|entry| {
            entry.path().is_file() && entry.path().extension().is_some_and(|ext| ext == "act")
        })
}

fn assert_canonical_facades(directory: &Path) {
    for child in child_directories(directory) {
        if has_direct_act_file(&child) {
            let name = child.file_name().expect("module directory name").to_string_lossy();
            assert!(
                child.join(format!("{name}.act")).is_file(),
                "module directory {} must expose {}.act",
                child.display(),
                name
            );
        }
        assert_canonical_facades(&child);
    }
}

fn assert_no_forbidden_filenames(directory: &Path) {
    for entry in fs::read_dir(directory).expect("source directory should be readable") {
        let path = entry.expect("source directory entry").path();
        if path.is_dir() {
            assert_no_forbidden_filenames(&path);
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.extension().is_some_and(|extension| extension == "rs") && name != "mod.rs" {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            assert!(
                !RUST_KEYWORD_FILENAMES.contains(&stem.as_ref()),
                "Rust keyword used as source filename: {}",
                path.display()
            );
        }
        assert!(
            !FORBIDDEN_FILENAMES.contains(&name.as_ref()),
            "forbidden generic file: {}",
            path.display()
        );
    }
}

fn strip_rust_prefixes(mut line: &str) -> &str {
    loop {
        line = line.trim_start();
        if line.starts_with("#[") {
            let end = line.find(']').expect("Rust attribute should be closed");
            line = &line[end + 1..];
            continue;
        }
        let mut removed_visibility = false;
        for visibility in ["pub(crate)", "pub(super)", "pub(self)", "pub(in "] {
            if line.starts_with(visibility) {
                let end = line.find(')').expect("Rust visibility should be closed");
                line = &line[end + 1..];
                removed_visibility = true;
                break;
            }
        }
        if removed_visibility {
            continue;
        }
        if let Some(rest) = line.strip_prefix("pub ") {
            line = rest;
            continue;
        }
        if let Some(rest) = line.strip_prefix("const ") {
            if rest.starts_with("fn ")
                || rest.starts_with("unsafe fn ")
                || rest.starts_with("async fn ")
            {
                line = rest;
                continue;
            }
            return line;
        }
        let mut removed_modifier = false;
        for modifier in ["unsafe ", "async "] {
            if let Some(rest) = line.strip_prefix(modifier) {
                line = rest;
                removed_modifier = true;
                break;
            }
        }
        if removed_modifier {
            continue;
        }
        if line.starts_with("extern ") {
            let Some(end_quote) = line[7..].find('"') else { return line };
            let after_quote = 7 + end_quote + 1;
            line = line[after_quote..].trim_start();
            continue;
        }
        return line;
    }
}

fn rust_item_starts(source: &str) -> Vec<String> {
    source
        .lines()
        .map(strip_rust_prefixes)
        .filter(|line| {
            [
                "fn ",
                "struct ",
                "enum ",
                "union ",
                "impl ",
                "impl<",
                "trait ",
                "const ",
                "static ",
                "type ",
                "macro_rules!",
                "mod ",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
                && if line.starts_with("mod ") { line.contains('{') } else { true }
        })
        .map(str::to_owned)
        .collect()
}

fn assert_facade_shape(directory: &Path) {
    for path in rust_sources(directory) {
        if path.file_name().and_then(|name| name.to_str()) != Some("mod.rs") {
            continue;
        }
        let relative = source_relative(&path);
        let source = fs::read_to_string(&path).expect("module facade should be readable");
        let items = rust_item_starts(&source);
        assert!(items.is_empty(), "non-facade item in module facade {relative}: {items:?}");
    }
}

fn assert_no_source_pairs(directory: &Path) {
    for path in rust_sources(directory) {
        if path.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let sibling_directory = path.with_file_name(stem);
        assert!(
            !sibling_directory.is_dir(),
            "X.rs + X/ pair: {} and {}",
            source_relative(&path),
            sibling_directory.display()
        );
    }
}

fn assert_no_single_file_modules(directory: &Path) {
    for path in rust_sources(directory) {
        if path.file_name().and_then(|name| name.to_str()) != Some("mod.rs") {
            continue;
        }
        let module_directory = path.parent().expect("module facade parent");
        let files = fs::read_dir(module_directory)
            .expect("module directory should be readable")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name() != "mod.rs")
            .count();
        assert!(files != 1, "one-file module directory: {}", source_relative(module_directory));
    }
}

fn assert_no_path_module_redirection(directory: &Path) {
    for path in rust_sources(directory) {
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        assert!(
            !source.contains("#[path"),
            "#[path] module redirection is not allowed: {}",
            source_relative(&path)
        );
    }
}

fn assert_no_include_modules(directory: &Path) {
    for path in rust_sources(directory) {
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        assert!(
            !source.contains("include!("),
            "include! module input is not allowed: {}",
            source_relative(&path)
        );
    }
}

fn assert_no_parent_name_duplicates(directory: &Path) {
    for path in rust_sources(directory) {
        if path.file_name().and_then(|name| name.to_str()) == Some("mod.rs") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(parent) = path.parent().and_then(Path::file_name).and_then(|name| name.to_str())
        else {
            continue;
        };
        assert!(stem != parent, "file repeats its parent module name: {}", source_relative(&path));
    }
}

/// ADR-0106: the top of `src` holds module directories (`bin/` among them),
/// `lib.rs` and `main.rs`; no other file is placed directly in `src`.
fn assert_only_modules_at_source_root(source: &Path) {
    let mut loose: Vec<String> = fs::read_dir(source)
        .expect("source root should be readable")
        .filter_map(Result::ok)
        .filter(|entry| !entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name != "lib.rs" && name != "main.rs")
        .collect();
    loose.sort();
    assert!(loose.is_empty(), "files at the top of src that belong in a module: {loose:?}");
}

/// The first word of a file or directory name: the text before its first
/// underscore, with a final `s` ignored, so `types` and `type_keys` share the
/// word `type` (ADR-0106).
fn first_word(name: &str) -> &str {
    let word = name.split('_').next().unwrap_or(name);
    word.strip_suffix('s').unwrap_or(word)
}

/// Collects, for `directory` and every directory below it, the siblings that
/// share a first word and so form one module: three or more entries, or two
/// when at least one is a directory. `mod.rs`, `tests.rs`, `lib.rs` and
/// `main.rs` are not counted. A directory is written with a final `/`.
fn first_word_families(directory: &Path, families: &mut Vec<String>) {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in fs::read_dir(directory).expect("source directory should be readable") {
        let path = entry.expect("source directory entry").path();
        if path.is_dir() {
            first_word_families(&path, families);
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            groups.entry(first_word(name).to_owned()).or_default().push(format!("{name}/"));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let stem = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            if !["mod", "tests", "lib", "main"].contains(&stem) {
                groups.entry(first_word(stem).to_owned()).or_default().push(stem.to_owned());
            }
        }
    }
    for (word, mut members) in groups {
        let has_directory = members.iter().any(|member| member.ends_with('/'));
        if members.len() >= 3 || (members.len() >= 2 && has_directory) {
            members.sort();
            families.push(format!("{}: `{word}`: {members:?}", source_relative(directory)));
        }
    }
}

/// ADR-0106: siblings that share a first word form one module. Two sibling
/// directories, a file beside a directory, or three or more sibling files
/// never share a first word. There is no allowlist.
fn assert_no_first_word_families(source: &Path) {
    let mut families = Vec::new();
    first_word_families(source, &mut families);
    families.sort();
    assert!(
        families.is_empty(),
        "siblings that share a first word belong in one module:\n{}",
        families.join("\n")
    );
}

fn rust_sources(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).expect("Rust source directory should be readable") {
        let path = entry.expect("Rust source directory entry").path();
        if path.is_dir() {
            files.extend(rust_sources(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files
}

fn assert_layer_excludes(directory: &str, forbidden: &[&str]) {
    let root = repository_path(directory);
    for path in rust_sources(&root) {
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        for token in forbidden {
            assert!(!source.contains(token), "{} contains forbidden `{token}`", path.display());
        }
    }
}

fn assert_shared_codegen_excludes_backend_crates() {
    let root = repository_path("src/codegen");
    for path in rust_sources(&root) {
        if path
            .strip_prefix(&root)
            .expect("codegen path should be below codegen root")
            .components()
            .any(|component| component.as_os_str() == "cranelift")
        {
            continue;
        }
        let source = fs::read_to_string(&path).expect("codegen source should be readable");
        for token in
            ["cranelift_codegen", "cranelift_frontend", "cranelift_module", "cranelift_object"]
        {
            assert!(!source.contains(token), "{} imports backend crate `{token}`", path.display());
        }
    }
}

fn pr_b3_allowlisted(relative: &str, function: &str) -> bool {
    matches!(
        (relative, function),
        ("src/semantic/patterns/coverage.rs", "validate_case_branches")
            | ("src/semantic/analyzer/loops/for_statement.rs", "for_range_type")
            | (
                "src/semantic/analyzer/statements/inferred_types.rs",
                "record_inferred_binding_type"
            )
    )
}

#[test]
fn canonical_identity_boundaries_are_explicit() {
    let forbidden = [
        "parse_type_name_key(",
        "parse_type_name_with_mode(",
        "DeclarationIdentity::GenericParameter {",
        "DeclarationIdentity::Declaration(",
        "DeclarationPath::",
        "is_builtin_name",
        "ROOT_MODULE_PATH",
    ];
    let mut violations = Vec::new();
    for root in ["src/semantic", "src/codegen"] {
        for path in rust_sources(&repository_path(root)) {
            if path.file_name().and_then(|name| name.to_str()) == Some("tests.rs") {
                continue;
            }
            let relative = source_relative(&path);
            let source = fs::read_to_string(&path).expect("Rust source should be readable");
            let mut function = String::new();
            for line in source.lines() {
                let trimmed = line.trim_start();
                if let Some(start) = trimmed.find("fn ") {
                    let name = &trimmed[start + 3..];
                    function = name.split(['(', '<', ' ']).next().unwrap_or_default().to_owned();
                }
                for token in forbidden {
                    if line.contains(token) && !pr_b3_allowlisted(&relative, &function) {
                        violations.push(format!("{relative}::{function}: {token}"));
                    }
                }
            }
        }
    }
    assert!(violations.is_empty(), "PR B production identity violations: {violations:?}");
}

#[test]
fn standard_library_directories_have_canonical_facades() {
    assert_canonical_facades(&repository_path("library/std/src"));
}

#[test]
fn generic_implementation_filenames_are_rejected() {
    assert_no_forbidden_filenames(&repository_path("src"));
    assert_no_forbidden_filenames(&repository_path("library/std/src"));
}

#[test]
fn source_layout_facades_and_boundaries_are_enforced() {
    let source = repository_path("src");
    assert_facade_shape(&source);
    assert_no_path_module_redirection(&source);
    assert_no_include_modules(&source);
    assert_no_source_pairs(&source);
    assert_no_single_file_modules(&source);
    assert_no_parent_name_duplicates(&source);
    assert_only_modules_at_source_root(&source);
    assert_no_first_word_families(&source);
}

#[test]
fn standalone_resolution_stays_at_planless_entry_points() {
    // ADR-0108: plan-based compilation annotates once through the plan's
    // registry. Standalone resolution is reserved for entry points that
    // receive a program without a compilation plan.
    let allowed = [
        "src/modules/aggregation/registry/declarations.rs",
        "src/semantic/analyzer/analysis.rs",
        "src/lsp/editor/completion/items.rs",
        "src/codegen/shared_lowering/orchestration.rs",
    ];
    for path in rust_sources(&repository_path("src")) {
        if path.file_name().is_some_and(|name| name == "tests.rs") {
            continue;
        }
        let relative = source_relative(&path);
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        assert!(
            !production.contains("resolve_standalone(") || allowed.contains(&relative.as_str()),
            "{relative} resolves a program standalone outside the planless entry points"
        );
    }
}

#[test]
fn plan_frontend_parses_only_through_the_compilation_session() {
    // ADR-0109: plan construction scans and parses through the session.
    // Standalone tools (formatter, AST dump, LSP) keep their own entry points.
    let forbidden = ["crate::parser::parse", "crate::lexer::scan", "scan_at("];
    let mut sources = rust_sources(&repository_path("src/modules"));
    sources.extend(
        [
            "src/cli/check.rs",
            "src/project/check/analysis_unit.rs",
            "src/project/check/run.rs",
            "src/project/check/package_sources.rs",
            "src/project/check/module_failure.rs",
            "src/cli/build/loading.rs",
            "src/cli/test_runner/collection.rs",
        ]
        .map(repository_path),
    );
    for path in sources {
        if path.file_name().is_some_and(|name| name == "tests.rs") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        let production = source.split("#[cfg(test)]").next().unwrap_or_default();
        for token in forbidden {
            assert!(
                !production.contains(token),
                "{} parses outside the compilation session: `{token}`",
                source_relative(&path)
            );
        }
    }
}

#[test]
fn compiler_layers_do_not_import_reverse_pipeline_or_backend_logic() {
    assert_layer_excludes(
        "src/lexer",
        &["crate::parser", "crate::ast", "crate::semantic", "crate::mira", "crate::codegen"],
    );
    assert_layer_excludes(
        "src/parser",
        &[
            "crate::semantic",
            "crate::mira",
            "crate::codegen",
            "OwnershipState",
            "BorrowRecord",
            "SemanticError",
        ],
    );
    assert_layer_excludes("src/ast", &["crate::mira", "crate::codegen", "cranelift", "NativeType"]);
    assert_layer_excludes(
        "src/semantic",
        &[
            "crate::mira",
            "crate::codegen",
            "cranelift",
            "render_diagnostic",
            "println!",
            "eprintln!",
        ],
    );
    assert_layer_excludes(
        "src/mira",
        &["crate::codegen", "cranelift", "SemanticError", "Analyzer", "println!", "eprintln!"],
    );
    assert_layer_excludes(
        "src/codegen",
        &["SemanticErrorKind", "SemanticError", "Analyzer", "render_diagnostic"],
    );
}

/// ADR-0139: the registry (index, resolution, fetch) and the package
/// identity types it shares with the manifests depend on neither the
/// configuration nor the command line. Configuration may use the registry
/// to attach packages; the direction is one way, so no module cycle exists.
#[test]
fn registry_and_package_identity_do_not_depend_on_configuration() {
    assert_layer_excludes(
        "src/packages/registry",
        &["crate::configuration", "super::configuration", "crate::cli"],
    );
    assert_layer_excludes(
        "src/packages/identity",
        &[
            "crate::configuration",
            "super::configuration",
            "packages::registry",
            "super::registry",
            "packages::{",
            "crate::cli",
        ],
    );
}

/// ADR-0139: the interface of a package reads the module layer; it depends on
/// neither the registry nor the configuration, and the registry never depends
/// on it.
#[test]
fn the_package_interface_and_the_registry_do_not_depend_on_each_other() {
    assert_layer_excludes(
        "src/packages/interface",
        &[
            "packages::registry",
            "super::registry",
            "packages::{",
            "crate::configuration",
            "super::configuration",
            "crate::cli",
            "crate::lsp",
        ],
    );
    assert_layer_excludes(
        "src/packages/registry",
        &["packages::interface", "super::interface", "packages::{"],
    );
}

/// ADR-0139: publishing builds on the registry, the configuration and the
/// package interface; none of them knows about it, and it does not print.
#[test]
fn publication_is_used_by_the_command_line_and_by_nothing_below_it() {
    for layer in ["src/packages", "src/configuration"] {
        assert_layer_excludes(layer, &["crate::project", "super::project"]);
    }
    assert_layer_excludes(
        "src/project/publication",
        &["crate::cli", "crate::lsp", "crate::mcp", "println!", "eprintln!", "outln!", "errln!"],
    );
}

#[test]
fn project_check_never_prints_and_does_not_depend_on_front_ends() {
    // ADR-0127: the project check returns its findings; only a front end
    // (the command line, the language server, the agent server) writes them.
    assert_layer_excludes(
        "src/project/check",
        &[
            "crate::cli",
            "crate::lsp",
            "crate::mcp",
            "println!",
            "eprintln!",
            "print!(",
            "eprint!(",
            "outln!",
            "errln!",
            "io::stdout",
            "io::stderr",
        ],
    );
}

#[test]
fn mcp_server_writes_only_through_its_transport_and_depends_on_no_front_end() {
    // ADR-0127: the agent server is passed the writer it answers on, so it
    // can be driven in process, and it shares the analysis with the other
    // front ends instead of using theirs.
    assert_layer_excludes(
        "src/mcp",
        &[
            "crate::cli",
            "crate::lsp",
            "println!",
            "eprintln!",
            "print!(",
            "eprint!(",
            "outln!",
            "errln!",
            "io::stdout",
            "io::stderr",
            "io::stdin",
        ],
    );
}

#[test]
fn shared_codegen_excludes_backend_specific_crates() {
    assert_shared_codegen_excludes_backend_crates();
}

#[test]
fn shared_codegen_facade_uses_neutral_error_contracts() {
    let facade = fs::read_to_string(repository_path("src/codegen/mod.rs"))
        .expect("codegen facade should be readable");
    assert!(facade.contains("BackendEmitError"));
    assert!(facade.contains("BackendAbiError"));
    assert!(facade.contains("BackendSymbolBindings"));
    assert!(!facade.contains("NativeEmitError"));
    assert!(!facade.contains("NativeAbiError"));
    assert!(!facade.contains("NativeSymbolBindings"));
    assert!(!facade.contains("NativeInstruction"));
    assert!(!facade.contains("NativeCleanupPlan"));
    assert!(!facade.contains("NativeCleanupSchedule"));
}

#[test]
fn shared_codegen_facade_does_not_reexport_cranelift_emission() {
    let facade = fs::read_to_string(repository_path("src/codegen/mod.rs"))
        .expect("codegen facade should be readable");
    assert!(facade.contains("pub mod cranelift;"));
    assert!(!facade.contains("emit_program_object"));
    assert!(!facade.contains("emit_module_object"));
    assert!(!facade.contains("validate_native_signature"));
}

#[test]
fn llvm_identity_inputs_are_tracked_by_build_script() {
    let build_script =
        fs::read_to_string(repository_path("build.rs")).expect("build script should be readable");
    for source in [
        "fn selected_llvm_prefix",
        "let bundled_manifest = selected_prefix.join(\"share/actus/toolchain.json\")",
        "println!(\"cargo:rerun-if-changed={}\", bundled_manifest.display())",
        "let release_manifest = repository_root.join(\"toolchains/llvm/llvm-23.1.2.json\")",
        "println!(\"cargo:rerun-if-changed={}\", release_manifest.display())",
    ] {
        assert!(
            build_script.contains(source),
            "build script does not derive LLVM invalidation from the selected prefix: {source}"
        );
    }
    for directive in [
        "cargo:rerun-if-env-changed=CARGO_FEATURE_LLVM",
        "cargo:rerun-if-env-changed=DEP_LLVM_23_CONFIG_PATH",
        "cargo:rerun-if-env-changed=LLVM_CONFIG_PATH",
        "cargo:rerun-if-env-changed=LLVM_SYS_231_PREFIX",
    ] {
        assert!(
            build_script.contains(directive),
            "missing build invalidation directive: {directive}"
        );
    }
    assert!(!build_script.contains(
        "cargo:rerun-if-changed=.actus-toolchain/llvm-23.1.2/share/actus/toolchain.json"
    ));
}

#[test]
fn cranelift_dependencies_are_optional_and_llvm_is_default() {
    let source = fs::read_to_string(repository_path("Cargo.toml"))
        .expect("Cargo manifest should be readable");
    let manifest: toml::Value =
        toml::from_str(&source).expect("Cargo manifest should be valid TOML");
    let features = manifest
        .get("features")
        .and_then(toml::Value::as_table)
        .expect("Cargo features should be a table");
    let default_features = features
        .get("default")
        .and_then(toml::Value::as_array)
        .expect("default Cargo features should be an array");
    assert!(default_features.iter().any(|feature| feature.as_str() == Some("llvm")));
    let cranelift_features = features
        .get("cranelift")
        .and_then(toml::Value::as_array)
        .expect("Cranelift feature should be an array");
    let dependencies = manifest
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .expect("Cargo dependencies should be a table");
    for dependency in
        ["cranelift-codegen", "cranelift-frontend", "cranelift-module", "cranelift-object"]
    {
        let declaration = dependencies
            .get(dependency)
            .and_then(toml::Value::as_table)
            .unwrap_or_else(|| panic!("{dependency} must use a table dependency declaration"));
        assert_eq!(
            declaration.get("optional").and_then(toml::Value::as_bool),
            Some(true),
            "{dependency} must be optional"
        );
        assert!(
            cranelift_features
                .iter()
                .any(|feature| { feature.as_str() == Some(&format!("dep:{dependency}")) }),
            "Cranelift feature must enable {dependency}"
        );
    }
}

#[test]
fn llvm_integration_is_the_default_feature() {
    let manifest = fs::read_to_string(repository_path("Cargo.toml"))
        .expect("Cargo manifest should be readable");
    assert!(manifest.contains("default = [\"llvm\"]"));
    assert!(manifest.contains("llvm = [\"dep:llvm-sys\", \"dep:object\"]"));
    assert!(manifest.contains(
        "llvm-sys = { version = \"231.0.0\", optional = true, features = [\"strict-versioning\"] }"
    ));
    assert!(!manifest.contains("inkwell = \""));
}

#[test]
fn cranelift_implementation_stays_inside_its_backend_boundary() {
    let root = repository_path("src/codegen");
    for path in rust_sources(&root) {
        let relative = path.strip_prefix(&root).expect("codegen path should be below root");
        if relative.components().any(|component| component.as_os_str() == "cranelift") {
            continue;
        }
        if relative == Path::new("mod.rs") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("codegen source should be readable");
        for token in ["cranelift::", "cranelift_codegen", "cranelift_frontend"] {
            assert!(
                !source.contains(token),
                "{} leaks Cranelift implementation `{token}`",
                path.display()
            );
        }
    }
}

#[test]
fn target_and_runtime_layers_exclude_cranelift_implementation_types() {
    for directory in ["src/target", "src/runtime"] {
        assert_layer_excludes(
            directory,
            &["crate::codegen::cranelift", "cranelift_codegen", "cranelift_frontend"],
        );
    }
}

/// What the compiler reports and builds does not change from run to run: what it knows about a
/// program has an order. A map from a path to the text of an open document is only looked up.
///
/// REQ-DIAG-0029, BUG-0269
#[test]
fn the_compiler_keeps_nothing_in_the_order_of_a_hash() {
    for phase in ["lexer", "parser", "ast", "semantic", "mira", "codegen", "modules", "diagnostics"]
    {
        for path in rust_sources(&repository_path("src").join(phase)) {
            let source = fs::read_to_string(&path).expect("a source file should be readable");
            for line in source.lines().filter(|line| !line.contains("use std::collections")) {
                let line = line
                    .replace("HashMap<PathBuf, String>", "")
                    .replace("HashMap<std::path::PathBuf, String>", "")
                    .replace("&HashMap::new()", "");
                let unordered = line.contains("HashMap") || line.contains("HashSet");
                assert!(!unordered, "{} reads `{line}`", path.display());
            }
        }
    }
}

/// ADR-0155: one module makes the directories that a command uses for itself, so every one of
/// them has an owner that removes it. The tests of a module and the runtime, which is a part of
/// the programs, are not commands.
///
/// REQ-CLI-0035
#[test]
fn only_the_scratch_module_makes_temporary_paths() {
    for path in rust_sources(&repository_path("src")) {
        let relative = source_relative(&path);
        let is_exempt = relative.contains("src/scratch/")
            || relative.contains("src/runtime/")
            || relative.ends_with("tests.rs");
        if is_exempt {
            continue;
        }
        let source = fs::read_to_string(&path).expect("Rust source should be readable");
        let product = source.split("#[cfg(test)]").next().unwrap_or_default();
        for token in ["temp_dir()", "process::id()"] {
            assert!(!product.contains(token), "{relative} makes a path with `{token}`");
        }
    }
}
