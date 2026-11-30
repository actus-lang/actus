#[path = "../cli_objects.rs"]
mod cli_objects;

use actus::codegen::{SymbolError, SymbolIdentity, SymbolKind, SymbolRegistry};
use cli_objects::{object_of_valid, on_every_backend, symbol_names};

#[test]
fn symbol_identity_is_stable_across_declaration_families() {
    let verb = SymbolIdentity::new("actus_mod_3_std_2_fs", SymbolKind::Verb, "read").unwrap();
    let data = SymbolIdentity::new("actus_mod_3_std_2_fs", SymbolKind::Data, "read").unwrap();
    assert_eq!(verb.as_str(), "actus_mod_3_std_2_fs__verb_read");
    assert_ne!(verb, data);
}

#[test]
fn symbol_identity_escapes_specialization_without_ambiguity() {
    let first = SymbolIdentity::specialized(
        "actus_root",
        SymbolKind::Generic,
        "Box[Int]",
        &["Reader", "File"],
    )
    .unwrap();
    let second = SymbolIdentity::specialized(
        "actus_root",
        SymbolKind::Generic,
        "Box_BInt",
        &["Reader", "File"],
    )
    .unwrap();
    assert_ne!(first, second);
    assert_eq!(first.as_str(), "actus_root__generic_Box_5bInt_5d__Reader_File");
}

#[test]
fn registry_rejects_only_exact_identity_duplicates() {
    let mut registry = SymbolRegistry::default();
    let first = SymbolIdentity::new("actus_root", SymbolKind::Verb, "run").unwrap();
    registry.register(first.clone()).unwrap();
    registry.register(SymbolIdentity::new("actus_root", SymbolKind::Data, "run").unwrap()).unwrap();
    assert_eq!(
        registry.register(first),
        Err(SymbolError::Duplicate("actus_root__verb_run".to_owned()))
    );
}

#[test]
fn identity_rejects_missing_namespace_and_name() {
    assert_eq!(SymbolIdentity::new("", SymbolKind::Verb, "main"), Err(SymbolError::EmptyNamespace));
    assert_eq!(
        SymbolIdentity::new("actus_root", SymbolKind::Verb, ""),
        Err(SymbolError::EmptyName)
    );
}

#[test]
fn emits_each_reachable_generic_instance_once_in_its_namespace() {
    let source = "verb read[N: Usize]() -> u32 { return N as u32; } verb main() -> Int { return read[4]() as Int + read[8]() as Int; }";
    on_every_backend(|backend| {
        let symbols = symbol_names(&object_of_valid("generic-instances", backend, source));
        assert_eq!(
            symbols.iter().filter(|symbol| symbol.contains("__verb_read_5f_5f4")).count(),
            1,
            "on {backend}"
        );
        assert_eq!(
            symbols.iter().filter(|symbol| symbol.contains("__verb_read_5f_5f8")).count(),
            1,
            "on {backend}"
        );
    });
}

/// Builds `source` in this process, as `actus build` does, and gives the
/// object, or `None` when the build failed.
fn build_in_process(label: &str, backend: &str, source: &str) -> Option<Vec<u8>> {
    let root =
        std::env::temp_dir().join(format!("actus-retry-{label}-{backend}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("create fixture directory");
    let input = root.join("main.act");
    let output = root.join("out.o");
    std::fs::write(&input, source).expect("write the source");
    let status = actus::cli::run_with_args(
        [
            "build",
            input.to_str().expect("UTF-8 path"),
            "--backend",
            backend,
            "--emit",
            "obj",
            "-o",
            output.to_str().expect("UTF-8 path"),
        ]
        .into_iter()
        .map(str::to_owned),
    );
    let object = (status == 0).then(|| std::fs::read(&output).expect("read the object"));
    let _ = std::fs::remove_dir_all(root);
    object
}

#[test]
fn failed_specialization_does_not_poison_a_later_emission() {
    let invalid = "verb read[N: Usize]() -> u32 { return N as u32; } verb main() -> Int { return missing(); }";
    let valid = "verb read[N: Usize]() -> u32 { return N as u32; } verb main() -> Int { return read[4]() as Int; }";
    on_every_backend(|backend| {
        assert!(build_in_process("invalid", backend, invalid).is_none(), "on {backend}");
        let bytes = build_in_process("valid", backend, valid)
            .expect("a failed emission must not poison a later valid emission");
        let symbols = symbol_names(&bytes);
        assert_eq!(
            symbols.iter().filter(|symbol| symbol.contains("__verb_read_5f_5f4")).count(),
            1,
            "on {backend}"
        );
    });
}
