//! ADR-0139 rules R3, R4 and R5: the dependency forms of `Actus.toml`, the
//! names of registry packages and the `[registries]` table.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{CompilerConfiguration, registry_requirements};

/// A manifest in a temporary directory, removed when the test ends.
struct Project {
    root: PathBuf,
}

impl Project {
    /// A project whose manifest is a package `fixture` followed by `body`.
    fn with(body: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-dependency-manifest-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create project root");
        fs::write(
            root.join("Actus.toml"),
            format!("[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n\n{body}"),
        )
        .expect("write manifest");
        Self { root }
    }

    fn manifest(&self) -> PathBuf {
        self.root.join("Actus.toml")
    }

    /// The names the lockfile records, or the message of the rejection.
    fn locked_names(&self) -> Result<Vec<String>, String> {
        CompilerConfiguration::from_manifest_read_only(&self.manifest())
            .map_err(|error| error.to_string())?;
        registry_requirements(&self.manifest())
            .map(|requirements| {
                requirements.into_iter().map(|requirement| requirement.local_name).collect()
            })
            .map_err(|error| error.to_string())
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn accepted_names(body: &str) -> Vec<String> {
    Project::with(body).locked_names().unwrap_or_else(|error| panic!("must be accepted: {error}"))
}

/// The rejection message of a manifest that must be rejected.
fn rejection(body: &str) -> String {
    Project::with(body).locked_names().expect_err("the manifest must be rejected")
}

fn registry_dependency(local_name: &str, package: &str) -> String {
    format!("[dependencies]\n{local_name} = {{ package = \"{package}\", version = \"^1.0\" }}\n")
}

/// REQ-PKG-0009
#[test]
fn a_registry_dependency_is_a_package_and_a_version() {
    assert_eq!(accepted_names(&registry_dependency("wire", "work/wire")), ["wire"]);
}

/// REQ-PKG-0008
#[test]
fn two_owners_packages_of_one_name_live_under_two_local_names() {
    let names = accepted_names(
        "[dependencies]\nwire_work = { package = \"work/wire\", version = \"1.0.0\" }\nwire_home = { package = \"home/wire\", version = \"2.0.0\" }\n",
    );
    assert_eq!(names, ["wire_home", "wire_work"]);
}

/// REQ-PKG-0009
#[test]
fn a_bare_version_string_names_no_owner_and_is_rejected() {
    let message = rejection("[dependencies]\nwire = \"1.0\"\n");
    assert!(message.contains("bare version string"), "{message}");
    assert!(message.contains("package = \"<owner>/<name>\""), "{message}");
}

/// REQ-PKG-0009
#[test]
fn the_package_dependencies_key_is_rejected_with_the_table_form() {
    let message = rejection("[package.dependencies]\nwire = \"1.0\"\n");
    assert!(message.contains("`[package] dependencies` is not a manifest key"), "{message}");
    assert!(message.contains("version = \"<requirement>\""), "{message}");
}

/// REQ-PKG-0009
#[test]
fn a_path_dependency_and_a_package_dependency_are_exclusive() {
    let message = rejection(
        "[dependencies]\nwire = { package = \"work/wire\", version = \"1.0\", path = \"../wire\" }\n",
    );
    assert!(message.contains("mutually exclusive"), "{message}");
}

/// REQ-PKG-0009
#[test]
fn a_package_dependency_needs_a_version() {
    let message = rejection("[dependencies]\nwire = { package = \"work/wire\" }\n");
    assert!(message.contains("needs a `version`"), "{message}");
}

/// REQ-PKG-0009
#[test]
fn a_dependency_with_neither_package_nor_path_is_rejected() {
    let message = rejection("[dependencies]\nwire = { version = \"1.0\" }\n");
    assert!(message.contains("`package` and `version`, or `path`"), "{message}");
}

/// REQ-PKG-0009, REQ-PKG-0003
#[test]
fn a_package_version_must_be_a_requirement() {
    let message = rejection(
        "[dependencies]\nwire = { package = \"work/wire\", version = \"not a version\" }\n",
    );
    assert!(message.contains("invalid version requirement"), "{message}");
}

/// REQ-PKG-0009
#[test]
fn registry_and_effects_belong_to_package_dependencies() {
    for field in ["registry = \"work\"", "effects = [\"clock\"]"] {
        let message = rejection(&format!(
            "[registries]\nwork = \"https://packages.example.com\"\n\n[dependencies]\nboard = {{ path = \"../board\", {field} }}\n"
        ));
        assert!(message.contains("belong to a `package` dependency"), "{message}");
    }
}

/// REQ-PKG-0006
#[test]
fn package_names_follow_the_owner_and_name_syntax() {
    let longest_name = "a".repeat(64);
    let longest_owner = "a".repeat(39);
    let valid = [
        "work/wire",
        "w1/serial_io",
        "actus-lang/wire",
        "a-b-c/wire",
        "9work/wire",
        &format!("{longest_owner}/{longest_name}"),
    ];
    for valid in valid {
        assert_eq!(accepted_names(&registry_dependency("wire", valid)), ["wire"], "{valid}");
    }
    let invalid = [
        "wire",
        "work/",
        "/wire",
        "work/wire/extra",
        "Work/wire",
        "work/Wire",
        "work/1wire",
        "_work/wire",
        "a_b/wire",
        "A/wire",
        "-a/wire",
        "a-/wire",
        "a--b/wire",
        "work/wi-re",
        &format!("{}/wire", "a".repeat(40)),
        &format!("work/{}", "a".repeat(65)),
    ];
    for invalid in invalid {
        let message = rejection(&registry_dependency("wire", invalid));
        assert!(message.contains(invalid) || message.contains("<owner>/<name>"), "{message}");
    }
}

/// REQ-PKG-0007
#[test]
fn the_owner_actus_and_the_names_std_and_core_are_reserved() {
    for reserved in ["actus/wire", "work/std", "work/core"] {
        let message = rejection(&registry_dependency("wire", reserved));
        assert!(message.contains("reserved"), "{message}");
    }
    assert_eq!(accepted_names(&registry_dependency("wire", "actus-lang/wire")), ["wire"]);
    assert_eq!(accepted_names(&registry_dependency("wire", "work/standard")), ["wire"]);
}

/// REQ-PKG-0008
#[test]
fn the_local_name_of_a_registry_dependency_is_a_module_name() {
    for invalid in ["1wire", "wire-two", "verb", "wi re"] {
        let message = rejection(&registry_dependency(&format!("\"{invalid}\""), "work/wire"));
        assert!(message.contains("valid module name"), "{invalid}: {message}");
    }
    assert_eq!(accepted_names(&registry_dependency("_wire2", "work/wire")), ["_wire2"]);
}

/// REQ-PKG-0010
#[test]
fn a_registry_dependency_names_a_declared_registry() {
    let body = "[registries]\nwork = \"https://packages.example.com\"\nlocal = \"file:///srv/registry\"\n\n[dependencies]\nserial = { package = \"work/serial\", version = \"^1.2\", registry = \"work\" }\nbench = { package = \"work/bench\", version = \"1\", registry = \"local\" }\n";
    assert_eq!(accepted_names(body), ["bench", "serial"]);
}

/// REQ-PKG-0010
#[test]
fn an_undeclared_registry_is_rejected() {
    let message = rejection(
        "[dependencies]\nserial = { package = \"work/serial\", version = \"1\", registry = \"work\" }\n",
    );
    assert!(message.contains("registry `work` is not declared"), "{message}");
}

/// REQ-PKG-0010
#[test]
fn a_registry_url_is_https_or_file() {
    for url in ["https://packages.example.com", "file:///srv/registry"] {
        assert!(Project::with(&format!("[registries]\nwork = \"{url}\"\n")).locked_names().is_ok());
    }
    for url in
        ["http://packages.example.com", "ftp://x", "packages.example.com", "https://", "file://"]
    {
        let message = rejection(&format!("[registries]\nwork = \"{url}\"\n"));
        assert!(message.contains("`https://` or `file://`"), "{url}: {message}");
    }
}

/// REQ-PKG-0011
#[test]
fn effects_are_names_of_the_effect_vocabulary() {
    let body = "[dependencies]\nwire = { package = \"work/wire\", version = \"1\", effects = [\"clock\", \"network\"] }\n";
    assert_eq!(accepted_names(body), ["wire"]);
    let message = rejection(
        "[dependencies]\nwire = { package = \"work/wire\", version = \"1\", effects = [\"teleport\"] }\n",
    );
    assert!(message.contains("unknown effect `teleport`"), "{message}");
}

/// REQ-PKG-0009
#[test]
fn a_path_dependency_keeps_its_optional_version() {
    let project =
        Project::with("[dependencies]\nboard = { path = \"../missing\", version = \"^1\" }\n");
    let message = project.locked_names().expect_err("the path does not exist");
    assert!(message.contains("InvalidDependencyPath"), "{message}");
}

/// REQ-PKG-0010
#[test]
fn a_registry_needs_a_name() {
    let message = rejection("[registries]\n\"\" = \"https://packages.example.com\"\n");
    assert!(message.contains("has no name"), "{message}");
}
