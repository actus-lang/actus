//! `-o` with a symbolic link names the file that the link names: the link stays, and the file is
//! replaced as a whole (ADR-0155).
#![cfg(unix)]

#[path = "support/executable_script.rs"]
mod executable_script;
#[path = "cli/scratch_world.rs"]
mod scratch_world;

use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Output;

use scratch_world::{World, names, status_of};

/// The files that a build with the output `out/app` writes beside it, with the output itself.
const BESIDE: [&str; 3] = ["app", "app.actmeta", "app.symbols"];

fn build(world: &World, status: i32, emit: &str) -> Output {
    let source = world.source("app.act", status);
    let source = source.to_string_lossy();
    world.actus(&["build", &source, "--emit", emit, "-o", "out/app"]).output().expect("a build")
}

fn succeeds(built: &Output) {
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
}

fn link(world: &World, target: impl AsRef<Path>) -> PathBuf {
    let link = world.path("out/app");
    symlink(target, &link).expect("a link");
    link
}

/// Through a relative link, an absolute one and a link to a link.
///
/// REQ-CLI-0039, REQ-CLI-0036
#[test]
fn a_build_replaces_the_file_that_a_link_names() {
    for (label, second) in [("relative", None), ("absolute", None), ("chain", Some("../tmp/next"))]
    {
        for emit in ["exe", "obj"] {
            let world = World::new("links");
            let real = world.write("real/program", "before");
            let target = match (label, second) {
                ("absolute", _) => real.clone(),
                (_, None) => PathBuf::from("../real/program"),
                (_, Some(next)) => {
                    symlink("../real/program", world.path("tmp/next")).expect("a link");
                    PathBuf::from(next)
                }
            };
            let app = link(&world, &target);
            let before = fs::File::open(&real).expect("the file");
            succeeds(&build(&world, 7, emit));
            assert_eq!(fs::read_link(&app).expect("the link stays"), target, "{label} {emit}");
            assert!(!real.is_symlink());
            assert_eq!(world.names("real"), names(&["program"]), "{label} {emit}");
            assert_eq!(world.names("out"), names(&BESIDE), "{label} {emit}");
            // Whoever has the old file open still has it: nobody sees a part of the new one.
            let kept = before.metadata().expect("the old file");
            assert_eq!((kept.len(), kept.nlink()), (6, 0), "{label} {emit}");
            if emit == "exe" {
                assert_eq!(status_of(&app), Some(7), "{label}");
            }
        }
    }
}

/// REQ-CLI-0039
#[test]
fn a_build_makes_the_file_that_a_link_names() {
    let world = World::new("link-to-nothing");
    fs::create_dir(world.path("real")).expect("a directory");
    let app = link(&world, "../real/program");
    succeeds(&build(&world, 6, "exe"));
    assert!(app.is_symlink());
    assert_eq!(status_of(&world.path("real/program")), Some(6));
    assert_eq!(world.names("out"), names(&BESIDE));
}

/// REQ-CLI-0039
#[test]
fn a_build_through_links_in_a_circle_fails() {
    let world = World::new("link-circle");
    let app = link(&world, "other");
    symlink("app", world.path("out/other")).expect("a link");
    let built = build(&world, 0, "exe");
    assert_eq!(built.status.code(), Some(1));
    let errors = String::from_utf8_lossy(&built.stderr).into_owned();
    assert!(errors.contains("error: cannot write `out/app`: its symbolic links"), "{errors}");
    assert!(app.is_symlink());
    assert_eq!(world.names("out"), names(&["app", "other"]));
}

/// A build that fails changes neither the link nor the file that it names.
///
/// REQ-CLI-0039, REQ-CLI-0036
#[test]
fn a_failed_build_leaves_the_file_that_a_link_names() {
    let world = World::new("link-failed");
    let real = world.write("real/program", "before");
    let app = link(&world, "../real/program");
    let failing = world.script("bin/failing", "exit 1\n");
    let source = world.source("app.act", 0);
    let source = source.to_string_lossy();
    let mut build = world.actus(&["build", &source, "--emit", "exe", "-o", "out/app"]);
    let built = build.env("ACTUS_LINKER", failing).output().expect("a build");
    assert_eq!(built.status.code(), Some(1));
    assert!(app.is_symlink());
    assert_eq!(fs::read_to_string(real).expect("the file"), "before");
    assert_eq!(world.names("real"), names(&["program"]));
    assert_eq!(world.names("out"), names(&["app"]));
}
