//! ADR-0142 rules O8, O9 and O12: the `repository` key, the git source gate of
//! `actus publish --package`, the provenance record and the frozen archive format.

#[path = "support/file_url.rs"]
mod file_url;
#[path = "support/publish_world.rs"]
mod publish_world;

use std::fs;
use std::process::Command;

use actus::packages::archive::create_package_archive;
use actus::packages::integrity::sha256_checksum;
use publish_world::{FRAME, REPOSITORY, World, git, stderr};

fn check_manifest(world: &World, repository: &str) -> std::process::Output {
    world.write_uncommitted(
        "pkg/Actus.toml",
        &format!(
            "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nkind = \"library\"\nrepository = \"{repository}\"\n"
        ),
    );
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(world.package_dir())
        .output()
        .expect("run check")
}

/// REQ-PKG-0073
#[test]
fn a_well_formed_repository_is_accepted_by_check() {
    for repository in [
        REPOSITORY,
        "https://github.com/a/b",
        "https://github.com/Work-1/wire.rs_x-y",
        "https://github.com/work/.github",
    ] {
        let world = World::new();
        world.package("1.0.0", FRAME);
        let check = check_manifest(&world, repository);
        assert!(check.status.success(), "{repository}: {}", stderr(&check));
    }
}

/// REQ-PKG-0073
#[test]
fn a_malformed_repository_is_refused_with_e1800_naming_the_key_and_the_form() {
    let too_long = format!("https://github.com/{}/wire", "a".repeat(40));
    for repository in [
        "https://github.com/work/wire.git",
        "https://github.com/work/wire/",
        "http://github.com/work/wire",
        "https://gitlab.com/work/wire",
        "https://github.com/-work/wire",
        "https://github.com/work-/wire",
        "https://github.com/wo--rk/wire",
        "https://github.com/wo_rk/wire",
        "https://github.com/work/wire?x=1",
        "https://github.com/work/wire#frag",
        "https://github.com/work/..",
        "https://github.com/work",
        "https://github.com/work/a/b",
        too_long.as_str(),
    ] {
        let world = World::new();
        world.package("1.0.0", FRAME);
        let check = check_manifest(&world, repository);
        let message = stderr(&check);
        assert!(!check.status.success(), "{repository}");
        assert!(message.contains("E1800"), "{repository}: {message}");
        assert!(message.contains("repository"), "{repository}: {message}");
        assert!(message.contains("https://github.com/<account>/<repository>"), "{message}");
    }
}

/// REQ-PKG-0073
#[test]
fn a_repository_directory_key_is_still_an_unknown_field() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write_uncommitted(
        "pkg/Actus.toml",
        "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nrepository_directory = \"libs\"\n",
    );
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(world.package_dir())
        .output()
        .expect("run check");
    assert!(!check.status.success());
    assert!(stderr(&check).contains("repository_directory"), "{}", stderr(&check));
}

/// REQ-PKG-0074
#[test]
fn publishing_to_a_remote_registry_needs_the_repository_and_names_the_form() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write(
        "pkg/Actus.toml",
        "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nkind = \"library\"\n",
    );
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `manifest`"), "{message}");
    assert!(message.contains("https://github.com/<account>/<repository>"), "{message}");
    assert!(message.contains("remote registry"), "{message}");
    assert!(!world.root.join("out").exists());
    let check = Command::new(env!("CARGO_BIN_EXE_actus"))
        .arg("check")
        .current_dir(world.package_dir())
        .output()
        .expect("run check");
    assert!(check.status.success(), "the key is optional elsewhere: {}", stderr(&check));
}

/// REQ-PKG-0074
#[test]
fn the_local_publish_does_not_need_a_repository_or_git() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write(
        "pkg/Actus.toml",
        "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nkind = \"library\"\n",
    );
    fs::remove_dir_all(world.package_dir().join(".git")).expect("remove git");
    let local = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--registry"])
        .arg(world.root.join("local-registry"))
        .arg("--cache")
        .arg(world.root.join("local-cache"))
        .current_dir(world.package_dir())
        .env("ACTUS_HOME", world.root.join("home"))
        .output()
        .expect("run");
    assert!(local.status.success(), "{}", stderr(&local));
}

/// REQ-PKG-0075
#[test]
fn a_package_outside_a_git_work_tree_is_refused_at_the_source_gate() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    fs::remove_dir_all(world.package_dir().join(".git")).expect("remove git");
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `source`"), "{message}");
    assert!(message.contains("git repository with a commit"), "{message}");
    assert!(!world.root.join("out").exists());
}

/// REQ-PKG-0075
#[test]
fn a_repository_without_a_commit_is_refused_at_the_source_gate() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    fs::remove_dir_all(world.package_dir().join(".git")).expect("remove git");
    git(&world.package_dir(), &["init", "--quiet"]);
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    assert!(stderr(&publish).contains("the gate `source`"), "{}", stderr(&publish));
    assert!(stderr(&publish).contains("no commit"), "{}", stderr(&publish));
}

/// REQ-PKG-0075
#[test]
fn a_git_dir_in_the_environment_cannot_redirect_the_source_gate() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let other = world.root.join("other");
    fs::create_dir_all(&other).expect("create other");
    git(&other, &["init", "--quiet", "--bare"]);
    let publish = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--package", "work/wire", "--to", &world.registry_url(), "--out"])
        .arg(world.root.join("out"))
        .current_dir(world.package_dir())
        .env("ACTUS_HOME", world.root.join("home"))
        .env("GIT_DIR", &other)
        .env("GIT_WORK_TREE", &other)
        .output()
        .expect("run the compiler");
    assert!(publish.status.success(), "{}", stderr(&publish));
}

/// REQ-PKG-0075
#[test]
fn a_git_that_cannot_be_started_is_refused_at_the_source_gate() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let publish = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--package", "work/wire", "--to", &world.registry_url(), "--out"])
        .arg(world.root.join("out"))
        .current_dir(world.package_dir())
        .env("ACTUS_HOME", world.root.join("home"))
        .env("PATH", world.root.join("no-such-directory"))
        .output()
        .expect("run the compiler");
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `source`"), "{message}");
    assert!(message.contains("cannot run `git`"), "{message}");
}

fn refused_files(world: &World) -> String {
    let publish = world.publish(&[]);
    assert!(!publish.status.success(), "the publication is refused");
    let message = stderr(&publish);
    assert!(message.contains("the gate `source`"), "{message}");
    assert!(!world.root.join("out").exists(), "nothing is written");
    message
}

/// REQ-PKG-0076
#[test]
fn an_untracked_archived_file_is_refused_with_the_file_listed() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write_uncommitted("pkg/src/wire/extra.act", "\"\"\"Extra.\"\"\"\n");
    world.write_uncommitted("pkg/README.md", "read me\n");
    let message = refused_files(&world);
    assert!(message.contains("README.md, src/wire/extra.act"), "{message}");
}

/// REQ-PKG-0076
#[test]
fn a_modified_archived_file_is_refused_with_the_file_listed() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write_uncommitted("pkg/src/wire/frames.act", "\"\"\"Frame helpers.\"\"\"\n\n");
    let message = refused_files(&world);
    assert!(message.contains("src/wire/frames.act"), "{message}");
    assert!(!message.contains("lib.act"), "{message}");
}

/// REQ-PKG-0076
#[test]
fn a_staged_but_uncommitted_archived_file_is_refused() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write_uncommitted("pkg/src/wire/frames.act", "\"\"\"Frame helpers.\"\"\"\n\n");
    git(&world.package_dir(), &["add", "src/wire/frames.act"]);
    assert!(refused_files(&world).contains("src/wire/frames.act"));
}

/// REQ-PKG-0076
#[test]
fn a_gitignored_file_inside_src_is_refused_with_the_file_listed() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write("pkg/.gitignore", "generated.act\n");
    world.write_uncommitted("pkg/src/wire/generated.act", "\"\"\"Generated.\"\"\"\n");
    let message = refused_files(&world);
    assert!(message.contains("src/wire/generated.act"), "{message}");
}

/// REQ-PKG-0076
#[test]
fn a_changed_file_that_is_not_archived_does_not_refuse() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write("pkg/notes.txt", "first\n");
    world.write_uncommitted("pkg/notes.txt", "changed\n");
    world.write_uncommitted("pkg/scratch.txt", "untracked\n");
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
}

/// REQ-PKG-0077
#[test]
fn a_package_at_the_root_is_recorded_with_the_tag_v_version_and_an_empty_directory() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    let commit = git(&world.package_dir(), &["rev-parse", "HEAD"]);
    assert_eq!(commit.len(), 40);
    assert_eq!(
        world.read("out/provenance/work/wire/1.0.0.json"),
        format!(
            "{{\"commit\":\"{commit}\",\"directory\":\"\",\"repository\":\"{REPOSITORY}\",\"tag\":\"v1.0.0\"}}\n"
        )
    );
    let printed = std::path::Path::new("provenance").join("work").join("wire").join("1.0.0.json");
    assert!(
        publish_stdout(&publish).contains(&printed.display().to_string()),
        "{}",
        publish_stdout(&publish)
    );
}

fn publish_stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Moves the package into `libs/wire` of its repository and commits; returns the
/// work-tree root and the package directory.
fn nested_package(world: &World) -> (std::path::PathBuf, std::path::PathBuf) {
    world.package("1.0.0", FRAME);
    let root = world.root.join("pkg");
    let directory = root.join("libs/wire");
    fs::create_dir_all(&directory).expect("create libs/wire");
    for entry in ["Actus.toml", "src"] {
        fs::rename(root.join(entry), directory.join(entry)).expect("move into libs/wire");
    }
    git(&root, &["add", "--all", "."]);
    git(&root, &["commit", "--quiet", "-m", "move"]);
    (root, directory)
}

fn publish_from(world: &World, directory: &std::path::Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--package", "work/wire", "--to", &world.registry_url(), "--out"])
        .arg(world.root.join("out"))
        .current_dir(directory)
        .env("ACTUS_HOME", world.root.join("home"))
        .output()
        .expect("run the compiler")
}

/// REQ-PKG-0076
#[test]
fn changed_files_of_a_package_below_the_root_are_listed_package_relative() {
    let world = World::new();
    let (_, directory) = nested_package(&world);
    fs::write(directory.join("src/lib.act"), "\"\"\"Changed.\"\"\"\nopen wire;\n").expect("modify");
    let modified = publish_from(&world, &directory);
    assert!(!modified.status.success());
    let message = stderr(&modified);
    assert!(message.contains("the gate `source`"), "{message}");
    assert!(message.contains(": src/lib.act"), "{message}");
    assert!(!message.contains("libs/wire/src"), "{message}");
    git(&directory, &["checkout", "--", "."]);
    fs::write(directory.join("src/wire/new.act"), "\"\"\"New.\"\"\"\n").expect("create");
    let untracked = publish_from(&world, &directory);
    assert!(!untracked.status.success());
    let message = stderr(&untracked);
    assert!(message.contains(": src/wire/new.act"), "{message}");
    assert!(!message.contains("libs/wire/src"), "{message}");
}

/// REQ-PKG-0077
#[test]
fn a_package_below_the_root_is_recorded_with_its_directory_in_the_tag() {
    let world = World::new();
    let (root, directory) = nested_package(&world);
    let publish = publish_from(&world, &directory);
    assert!(publish.status.success(), "{}", stderr(&publish));
    let commit = git(&root, &["rev-parse", "HEAD"]);
    assert_eq!(
        world.read("out/provenance/work/wire/1.0.0.json"),
        format!(
            "{{\"commit\":\"{commit}\",\"directory\":\"libs/wire\",\"repository\":\"{REPOSITORY}\",\"tag\":\"libs/wire/v1.0.0\"}}\n"
        )
    );
}

/// REQ-PKG-0078
#[test]
fn the_archive_of_a_fixed_package_has_a_frozen_checksum() {
    let world = World::new();
    world.write_uncommitted(
        "pkg/Actus.toml",
        "[package]\nname = \"frozen\"\nversion = \"1.2.3\"\nkind = \"library\"\n",
    );
    world.write_uncommitted("pkg/src/lib.act", "open frozen;\n");
    world.write_uncommitted("pkg/src/frozen/frozen.act", "open ping;\n");
    world.write_uncommitted(
        "pkg/src/frozen/ping.act",
        "\"\"\"Returns one.\"\"\"\nopen verb ping() -> Int { return 1; }\n",
    );
    world.write_uncommitted("pkg/README.md", "# frozen\n");
    world.write_uncommitted("pkg/LICENSE", "MIT\n");
    world.write_uncommitted("pkg/notes.txt", "not archived\n");
    let output = world.root.join("frozen.tar");
    let archive = create_package_archive(&world.package_dir(), &output).expect("archive");
    assert_eq!(
        archive.files,
        [
            "Actus.toml",
            "LICENSE",
            "README.md",
            "src/frozen/frozen.act",
            "src/frozen/ping.act",
            "src/lib.act"
        ]
    );
    assert_eq!(
        archive.checksum,
        "sha256:1b0016fea8c706606854eee051f8045aedaea7954c5dd10cf467774722922f6d"
    );
    assert_eq!(archive.checksum, sha256_checksum(&fs::read(&output).expect("read")));
}
