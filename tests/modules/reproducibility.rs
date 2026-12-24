use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process id and a counter unique in this test process, so that tests
/// running in parallel never share a temporary file, even with the same label
/// (bug #149).
fn unique_suffix() -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn write_fixture(root: &Path) {
    fs::create_dir_all(root.join("src/alpha")).unwrap();
    fs::create_dir_all(root.join("src/zeta")).unwrap();
    fs::write(
        root.join("Actus.toml"),
        "[package]\nname = \"reproducibility\"\nversion = \"0.1.0\"\nsource_root = \"src\"\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.act"),
        "import zeta; import alpha;\n\"\"\"Entry point that returns the sum of aye in the alpha module and zed in the zeta module.\"\"\"\nverb main() -> Int { return alpha::aye() + zeta::zed(); }\n",
    )
    .unwrap();
    fs::write(
        root.join("src/alpha/alpha.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .unwrap();
    fs::write(root.join("src/alpha/api.act"), "\"\"\"Return the fixed integer value 1 for the reproducibility fixture.\"\"\" open verb aye() -> Int { return 1; }\n").unwrap();
    fs::write(
        root.join("src/zeta/zeta.act"),
        "\"\"\"Re-export the api module declarations for the fixture project.\"\"\" open api;\n",
    )
    .unwrap();
    fs::write(root.join("src/zeta/api.act"), "\"\"\"Return the fixed integer value 2 for the reproducibility fixture.\"\"\" open verb zed() -> Int { return 2; }\n").unwrap();
}

fn build_objects(root: &Path, input: &Path, output: &Path) {
    let result = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["build", input.to_str().unwrap(), "--strict", "--emit", "obj", "-o"])
        .arg(output)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(result.status.success(), "build stderr: {}", String::from_utf8_lossy(&result.stderr));
}

#[test]
fn repeated_builds_have_identical_objects_and_symbol_manifests() {
    let root = std::env::temp_dir().join(format!("actus-reproducibility-{}", unique_suffix()));
    fs::create_dir_all(&root).unwrap();
    write_fixture(&root);
    let input = root.join("src/main.act");
    let first = root.join("first.obj");
    let second = root.join("second.obj");
    build_objects(&root, &input, &first);
    build_objects(&root, &input, &second);

    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    assert_eq!(
        fs::read_to_string(root.join("first.obj.symbols")).unwrap(),
        fs::read_to_string(root.join("second.obj.symbols")).unwrap()
    );
    let manifest = fs::read_to_string(root.join("first.obj.symbols")).unwrap();
    assert!(manifest.contains("actus_mod_15_reproducibility_5_alpha__verb_aye"));
    assert!(manifest.contains("actus_mod_15_reproducibility_4_zeta__verb_zed"));
    assert_eq!(manifest.matches("[[objects]]").count(), 1, "manifest: {manifest}");
    assert!(!root.join("first.module.actus_mod_15_reproducibility_5_alpha.obj").exists());
    assert!(!root.join("first.module.actus_mod_15_reproducibility_4_zeta.obj").exists());
    fs::remove_dir_all(root).unwrap();
}
