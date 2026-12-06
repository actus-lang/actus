//! The fixture of the publication tests (ADR-0139, ADR-0142): a registry, a package that is
//! a git repository with a commit, and an output directory, in one temporary directory.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::file_url;

/// The `repository` of the manifest that [`World::package`] writes.
pub const REPOSITORY: &str = "https://github.com/work/wire";

/// Runs `git` in `directory` as the compiler's source gate does: no shell and no
/// `GIT_*` variable, so a surrounding hook or `GIT_DIR` cannot redirect it, with a
/// fixed identity and no signing or line-ending conversion.
pub fn git(directory: &Path, arguments: &[&str]) -> String {
    let mut command = Command::new("git");
    command.current_dir(directory).args([
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.com",
        "-c",
        "commit.gpgsign=false",
        "-c",
        "core.autocrlf=false",
    ]);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    let output = command.args(arguments).output().expect("run git");
    assert!(output.status.success(), "git {arguments:?}: {}", stderr(&output));
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A registry, a package and an output directory, in one temporary directory.
pub struct World {
    pub root: PathBuf,
}

impl World {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-publish-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("pkg")).expect("create the world");
        let world = Self { root };
        git(&world.package_dir(), &["init", "--quiet"]);
        git(&world.package_dir(), &["commit", "--quiet", "--allow-empty", "-m", "start"]);
        world.write(
            "registry/config.json",
            &format!(
                "{{\"dl\":\"{}/archives/{{owner}}/{{name}}/{{version}}.tar\"}}",
                world.registry_url()
            ),
        );
        world
    }

    pub fn registry_url(&self) -> String {
        file_url::file_url(&self.root.join("registry"))
    }

    pub fn package_dir(&self) -> PathBuf {
        self.root.join("pkg")
    }

    /// Writes a file and, when it is inside the package, commits every change of
    /// the package, so the package is a clean git work tree.
    pub fn write(&self, relative: &str, text: &str) {
        self.write_uncommitted(relative, text);
        if relative.starts_with("pkg/") {
            self.commit_package();
        }
    }

    /// Writes a file and leaves it for git to see as a change.
    pub fn write_uncommitted(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }

    /// Commits every change below the package directory.
    pub fn commit_package(&self) {
        git(&self.package_dir(), &["add", "--all", "."]);
        git(&self.package_dir(), &["commit", "--quiet", "--allow-empty", "-m", "package"]);
    }

    pub fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.root.join(relative))
            .unwrap_or_else(|error| panic!("{relative}: {error}"))
    }

    /// Writes the package `wire` at `version` with the facade and verbs given.
    pub fn package(&self, version: &str, verbs: &str) {
        self.write_uncommitted(
            "pkg/Actus.toml",
            &format!("[package]\nname = \"wire\"\nversion = \"{version}\"\nkind = \"library\"\nrepository = \"{REPOSITORY}\"\n"),
        );
        self.write_uncommitted(
            "pkg/src/lib.act",
            "\"\"\"Re-export the wire module.\"\"\"\nopen wire;\n",
        );
        self.write_uncommitted(
            "pkg/src/wire/wire.act",
            "\"\"\"The wire module.\"\"\"\nopen frames;\n",
        );
        self.write_uncommitted(
            "pkg/src/wire/frames.act",
            &format!("\"\"\"Frame helpers.\"\"\"\n\n{verbs}"),
        );
        self.commit_package();
    }

    /// Runs `actus publish` for the package with this world's registry.
    pub fn publish(&self, extra: &[&str]) -> Output {
        self.publish_to(&self.registry_url(), "work/wire", "out", extra)
    }

    pub fn publish_to(&self, to: &str, package: &str, out: &str, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(["publish", "--package", package, "--to", to, "--out"])
            .arg(self.root.join(out))
            .args(extra)
            .current_dir(self.package_dir())
            .env("ACTUS_HOME", self.root.join("home"))
            .output()
            .expect("run the compiler")
    }

    /// Makes the directory `out` written by a publication part of the
    /// registry, as the index repository does after the pull request.
    pub fn accept(&self, out: &str) {
        copy_tree(&self.root.join(out), &self.root.join("registry"));
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create directory");
    for entry in fs::read_dir(from).expect("read directory") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub const FRAME: &str = "\"\"\"Adds two to a value.\n\nInputs: `value` is observed.\nOutputs: the sum.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb frame(abs value: Int) -> Int { return value + 2; }\n";
