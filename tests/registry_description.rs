//! ADR-0144 rule S1: the optional `description` of `[package]` and its place in
//! the index line that `actus publish --package` writes. Registries are
//! temporary directories read through `file://`; nothing touches the network.

#[path = "support/file_url.rs"]
mod file_url;
#[path = "support/publish_world.rs"]
mod publish_world;

use std::process::{Command, Output};

use publish_world::{FRAME, REPOSITORY, World, stderr};

fn write_manifest(world: &World, description_line: &str) {
    world.write_uncommitted(
        "pkg/Actus.toml",
        &format!(
            "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nkind = \"library\"\n{description_line}repository = \"{REPOSITORY}\"\n"
        ),
    );
    world.commit_package();
}

fn check(world: &World) -> Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(world.package_dir())
        .output()
        .expect("run check")
}

/// REQ-PKG-0082
#[test]
fn check_accepts_a_description_of_one_line() {
    for line in [
        "description = \"Frames a wire.\"\n",
        "description = \"x\"\n",
        "description = \"Rahmen für einen Draht\"\n",
    ] {
        let world = World::new();
        world.package("1.0.0", FRAME);
        write_manifest(&world, line);
        let output = check(&world);
        assert!(output.status.success(), "{line}: {}", stderr(&output));
    }
}

/// REQ-PKG-0082
#[test]
fn check_refuses_an_empty_long_or_multi_line_description_with_e1800_at_the_value() {
    let long = format!("description = \"{}\"\n", "x".repeat(201));
    for line in [
        "description = \"\"\n",
        long.as_str(),
        "description = \"two\\nlines\"\n",
        "description = \"tab\\there\"\n",
        "description = \"\"\"\nmulti\n\"\"\"\n",
    ] {
        let world = World::new();
        world.package("1.0.0", FRAME);
        write_manifest(&world, line);
        let output = check(&world);
        let message = stderr(&output);
        assert!(!output.status.success(), "{line}");
        assert!(message.contains("E1800"), "{line}: {message}");
        assert!(message.contains("description"), "{line}: {message}");
    }
}

/// REQ-PKG-0083
#[test]
fn publish_writes_the_description_between_dependencies_and_effects() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    write_manifest(&world, "description = \"Frames a wire; \\\"quoted\\\".\"\n");
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    let text = world.read("out/index/work/wire");
    let line: serde_json::Value = serde_json::from_str(text.trim_end()).expect("JSON");
    assert_eq!(line["description"], "Frames a wire; \"quoted\".");
    let keys: Vec<&str> = line.as_object().expect("object").keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "compiler",
            "dependencies",
            "description",
            "effects",
            "interface",
            "name",
            "runtime",
            "sha256",
            "version",
            "yanked"
        ]
    );
    assert!(text.contains("\"dependencies\":[],\"description\":\"Frames"), "{text}");
}

/// REQ-PKG-0083
#[test]
fn publish_leaves_the_key_out_without_a_description() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    assert!(!world.read("out/index/work/wire").contains("description"));
}

/// REQ-PKG-0083, REQ-PKG-0015
#[test]
fn a_registry_with_a_description_in_its_index_is_still_read_by_add() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    write_manifest(&world, "description = \"Frames a wire.\"\n");
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    world.accept("out");
    let project = world.root.join("app");
    std::fs::create_dir_all(project.join("src")).expect("project");
    std::fs::write(project.join("Actus.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n")
        .expect("manifest");
    std::fs::write(project.join("src/main.act"), "open verb main() -> Int { return 0; }\n")
        .expect("main");
    let registry = world.registry_url();
    std::fs::write(
        project.join("Actus.toml"),
        format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{registry}\"\n"),
    )
    .expect("manifest");
    let add = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["add", "work/wire", "--registry", "local"])
        .current_dir(&project)
        .env("ACTUS_HOME", world.root.join("home"))
        .output()
        .expect("run add");
    assert!(add.status.success(), "{}", stderr(&add));
}
