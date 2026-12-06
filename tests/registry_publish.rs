//! ADR-0139 rules R3, R11, R13, R16 and R17: `actus publish --package` checks a
//! package and prepares the pull request to the index. Registries are
//! temporary directories read through `file://`; nothing is uploaded and no
//! test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::configuration::{RuntimeProfile, Version};
use actus::integrity::sha256_checksum;
use actus::package_interface::package_interface;
use actus::publication::{GateRunner, PublishRequest, publish_package};
use actus::registry::RegistryContext;

/// A registry, a package and an output directory, in one temporary directory.
struct World {
    root: PathBuf,
}

impl World {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-publish-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create the world");
        let world = Self { root };
        world.write(
            "registry/config.json",
            &format!(
                "{{\"dl\":\"{}/archives/{{owner}}/{{name}}/{{version}}.tar\"}}",
                world.registry_url()
            ),
        );
        world
    }

    fn registry_url(&self) -> String {
        file_url::file_url(&self.root.join("registry"))
    }

    fn package_dir(&self) -> PathBuf {
        self.root.join("pkg")
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write file");
    }

    fn read(&self, relative: &str) -> String {
        fs::read_to_string(self.root.join(relative))
            .unwrap_or_else(|error| panic!("{relative}: {error}"))
    }

    /// Writes the package `wire` at `version` with the facade and verbs given.
    fn package(&self, version: &str, verbs: &str) {
        self.write(
            "pkg/Actus.toml",
            &format!("[package]\nname = \"wire\"\nversion = \"{version}\"\nkind = \"library\"\n"),
        );
        self.write("pkg/src/lib.act", "\"\"\"Re-export the wire module.\"\"\"\nopen wire;\n");
        self.write("pkg/src/wire/wire.act", "\"\"\"The wire module.\"\"\"\nopen frames;\n");
        self.write("pkg/src/wire/frames.act", &format!("\"\"\"Frame helpers.\"\"\"\n\n{verbs}"));
    }

    /// Runs `actus publish` for the package with this world's registry.
    fn publish(&self, extra: &[&str]) -> Output {
        self.publish_to(&self.registry_url(), "work/wire", "out", extra)
    }

    fn publish_to(&self, to: &str, package: &str, out: &str, extra: &[&str]) -> Output {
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
    fn accept(&self, out: &str) {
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

const FRAME: &str = "\"\"\"Adds two to a value.\n\nInputs: `value` is observed.\nOutputs: the sum.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb frame(abs value: Int) -> Int { return value + 2; }\n";

/// The same verb with another role for its parameter.
const FRAME_DAT: &str = "\"\"\"Adds two to a value.\n\nInputs: `value` is taken.\nOutputs: the sum.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb frame(dat value: Int) -> Int { return value + 2; }\n";

const EXTRA: &str = "\"\"\"Doubles a value.\n\nInputs: `value` is observed.\nOutputs: the double.\nErrors: none.\nSide effects: none.\n\"\"\"\nopen verb double(abs value: Int) -> Int { return value + value; }\n";

/// REQ-PKG-0051, REQ-PKG-0056
#[test]
fn a_new_package_is_prepared_as_the_index_line_the_owner_names_and_the_archive() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let publish = world.publish(&[]);
    assert!(publish.status.success(), "{}", stderr(&publish));
    let archive = fs::read(world.root.join("out/archives/work/wire/1.0.0.tar")).expect("archive");
    let checksum = sha256_checksum(&archive);
    let interface = package_interface(&world.package_dir().join("src")).expect("interface");
    let expected = format!(
        "{{\"compiler\":\"{}\",\"dependencies\":[],\"effects\":[],\"interface\":\"{}\",\"name\":\"work/wire\",\"runtime\":\"core\",\"sha256\":\"{checksum}\",\"version\":\"1.0.0\",\"yanked\":false}}\n",
        env!("CARGO_PKG_VERSION"),
        interface.hash()
    );
    assert_eq!(world.read("out/index/work/wire"), expected);
    assert_eq!(world.read("out/owners/work"), "wire\n");
    let report = stdout(&publish);
    assert!(report.contains(&checksum) && report.contains(&interface.hash()), "{report}");
    let mut files = fs::read_dir(world.root.join("out"))
        .expect("out")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(files, ["archives", "index", "owners"], "nothing else is written");
}

/// REQ-PKG-0056, REQ-EFF-0001
#[test]
fn the_line_records_the_runtime_the_effects_the_minimum_compiler_and_the_dependencies() {
    let world = World::new();
    let url = world.registry_url();
    world.write(
        "pkg/Actus.toml",
        &format!("[package]\nname = \"wire\"\nversion = \"1.0.0\"\nkind = \"library\"\nminimum_compiler = \"0.2.0\"\n\n[build]\nruntime = \"std\"\n\n[registries]\nlocal = \"{url}\"\n\n[dependencies]\ncodec = {{ package = \"work/codec\", version = \"^1.2\", registry = \"local\" }}\nother = {{ package = \"home/other\", version = \"2\" }}\n"),
    );
    world.write("pkg/src/lib.act", "open wire;\n");
    world.write("pkg/src/wire/wire.act", "open send;\n");
    world.write(
        "pkg/src/wire/send.act",
        "meta effect(\"network\")\nopen verb send() -> Int { return 0; }\n",
    );
    let gates = AcceptAll;
    let context = RegistryContext::new(Some(world.root.join("home/cache")), false);
    let compiler = Version::parse("0.9.0").expect("version");
    let out = world.root.join("out");
    let request = PublishRequest {
        manifest: &world.package_dir().join("Actus.toml"),
        package: "work/wire",
        registry_url: &url,
        out: &out,
        compiler: &compiler,
        offline: true,
        context: &context,
    };
    let report = publish_package(&request, &gates).unwrap_or_else(|error| panic!("{error}"));
    let line: serde_json::Value = serde_json::from_str(&report.index_line).expect("JSON");
    assert_eq!(line["compiler"], "0.2.0", "the manifest names the minimum compiler");
    assert_eq!(line["runtime"], RuntimeProfile::Std.to_string());
    assert_eq!(line["effects"], serde_json::json!(["network"]));
    assert_eq!(
        line["dependencies"],
        serde_json::json!([
            {"name": "codec", "package": "work/codec", "registry": url, "requirement": "^1.2"},
            {"name": "other", "package": "home/other", "requirement": "2"},
        ]),
        "the default registry is not written"
    );
    assert_eq!(line["yanked"], false);
}

/// A runner that lets every gate pass, so the rules after the gates can be
/// tested without the compiler.
struct AcceptAll;

impl GateRunner for AcceptAll {
    fn run(&self, _project: &Path, _arguments: &[String]) -> Result<(), String> {
        Ok(())
    }
}

/// A runner that records the gates and fails the ones whose first argument is
/// `failing`.
struct Recording {
    failing: &'static str,
    seen: std::sync::Mutex<Vec<Vec<String>>>,
}

impl GateRunner for Recording {
    fn run(&self, _project: &Path, arguments: &[String]) -> Result<(), String> {
        self.seen.lock().expect("lock").push(arguments.to_vec());
        if arguments[0] == self.failing { Err(format!("{} failed", self.failing)) } else { Ok(()) }
    }
}

/// REQ-PKG-0052
#[test]
fn the_gates_run_in_order_and_a_failure_stops_the_publication_before_anything_is_written() {
    for failing in ["check", "test"] {
        let world = World::new();
        world.package("1.0.0", FRAME);
        let gates = Recording { failing, seen: std::sync::Mutex::new(Vec::new()) };
        let context = RegistryContext::new(Some(world.root.join("home/cache")), false);
        let compiler = Version::parse("0.3.0").expect("version");
        let out = world.root.join("out");
        let url = world.registry_url();
        let request = PublishRequest {
            manifest: &world.package_dir().join("Actus.toml"),
            package: "work/wire",
            registry_url: &url,
            out: &out,
            compiler: &compiler,
            offline: true,
            context: &context,
        };
        let error = publish_package(&request, &gates).expect_err("a gate fails");
        assert_eq!(error.gate(), format!("{failing} --strict"));
        assert!(error.to_string().contains(&format!("{failing} failed")), "{error}");
        let seen = gates.seen.lock().expect("lock").clone();
        let words = seen.iter().map(|arguments| arguments[0].as_str()).collect::<Vec<_>>();
        assert_eq!(words, if failing == "check" { vec!["check"] } else { vec!["check", "test"] });
        assert_eq!(seen[0][1], "--strict");
        assert_eq!(seen[0], ["check", "--strict"], "the check starts from the library root");
        assert!(!out.exists(), "nothing is written");
    }
}

/// REQ-PKG-0052
#[test]
fn the_strict_check_refuses_a_package_with_an_undocumented_verb() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write(
        "pkg/src/wire/frames.act",
        "open verb frame(abs value: Int) -> Int { return value + 1; }\n",
    );
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `check --strict`"), "{message}");
    assert!(message.contains("E1840"), "{message}");
    assert!(!world.root.join("out").exists());
}

/// REQ-PKG-0062
#[test]
fn a_package_that_is_not_a_library_is_refused_before_anything_is_written() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write(
        "pkg/Actus.toml",
        "[package]\nname = \"wire\"\nversion = \"1.0.0\"\nentry = \"main\"\n",
    );
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `package kind`"), "{message}");
    assert!(message.contains("kind = \"library\""), "{message}");
    assert!(!world.root.join("out").exists());
    world.write("pkg/Actus.toml", "[package]\nname = \"wire\"\nversion = \"1.0.0\"\n");
    let without_entry = world.publish(&[]);
    assert!(
        stderr(&without_entry).contains("the gate `package kind`"),
        "{}",
        stderr(&without_entry)
    );
}

/// REQ-PKG-0052, REQ-PKG-0062
#[test]
fn the_gates_start_from_the_library_root_and_not_from_a_module() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    world.write(
        "pkg/src/lib.act",
        "\"\"\"Root.\"\"\"\n\n\"\"\"Re-export a module that does not exist.\"\"\"\nopen absent;\n",
    );
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `check --strict`"), "{message}");
    assert!(message.contains("E1101"), "the root file is the start of the check: {message}");
    assert!(!world.root.join("out").exists());
}

/// REQ-PKG-0053
#[test]
fn a_version_that_is_published_a_path_dependency_and_a_git_source_are_refused() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    assert!(world.publish(&[]).status.success());
    world.accept("out");
    let again = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("the gate `version`"), "{}", stderr(&again));
    assert!(stderr(&again).contains("work/wire 1.0.0 is already published"), "{}", stderr(&again));
    world.package("1.0.1", FRAME);
    let manifest = world.read("pkg/Actus.toml");
    world.write(
        "pkg/Actus.toml",
        &format!("{manifest}\n[dependencies]\nboard = {{ path = \"../board\" }}\n"),
    );
    let path = world.publish_to(&world.registry_url(), "work/wire", "out3", &[]);
    assert!(!path.status.success());
    assert!(stderr(&path).contains("the gate `path dependency`"), "{}", stderr(&path));
    assert!(stderr(&path).contains("`board`"), "{}", stderr(&path));
    world.write(
        "pkg/Actus.toml",
        &format!("{manifest}\n[dependencies]\nboard = {{ git = \"https://example.com/board\" }}\n"),
    );
    let git = world.publish_to(&world.registry_url(), "work/wire", "out4", &[]);
    assert!(!git.status.success());
    assert!(stderr(&git).contains("`board` is a git source"), "{}", stderr(&git));
    assert!(!world.root.join("out3").exists() && !world.root.join("out4").exists());
}

/// REQ-PKG-0054
#[test]
fn a_look_alike_of_an_existing_name_of_the_owner_is_refused() {
    let world = World::new();
    world.write("registry/owners/work", "w_ire\nother\n");
    world.package("1.0.0", FRAME);
    let publish = world.publish(&[]);
    assert!(!publish.status.success());
    let message = stderr(&publish);
    assert!(message.contains("the gate `look-alike name`"), "{message}");
    assert!(
        message.contains("`wire` equals the name `w_ire` of work once `_` is removed"),
        "{message}"
    );
    assert!(!world.root.join("out").exists());
    world.write("registry/owners/work", "wire\nother\n");
    let own = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(own.status.success(), "a name is not a look-alike of itself: {}", stderr(&own));
    assert_eq!(
        world.read("out2/owners/work"),
        "wire\nother\n",
        "the names are kept and not repeated"
    );
    world.write("registry/owners/home", "wire\n");
    let other = world.publish_to(&world.registry_url(), "home/wire", "out3", &[]);
    assert!(other.status.success(), "another owner has its own names: {}", stderr(&other));
}

/// REQ-PKG-0058
#[test]
fn std_core_and_the_owner_actus_are_never_published() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    for package in ["actus/wire", "work/std", "work/core"] {
        let publish = world.publish_to(&world.registry_url(), package, "out", &[]);
        assert!(!publish.status.success(), "{package}");
        assert!(
            stderr(&publish).contains("the gate `package name`"),
            "{package}: {}",
            stderr(&publish)
        );
        assert!(stderr(&publish).contains("reserved"), "{package}: {}", stderr(&publish));
    }
    let renamed = world.publish_to(&world.registry_url(), "work/other", "out", &[]);
    assert!(
        stderr(&renamed).contains("the manifest names the package `wire`"),
        "{}",
        stderr(&renamed)
    );
    let bad = world.publish_to(&world.registry_url(), "Wire", "out", &[]);
    assert!(!bad.status.success());
}

/// REQ-PKG-0055
#[test]
fn the_first_version_of_a_major_has_nothing_to_compare_with() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    assert!(world.publish(&[]).status.success());
    world.accept("out");
    world.package("2.0.0", FRAME_DAT);
    let breaking = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(breaking.status.success(), "a new major may break: {}", stderr(&breaking));
}

/// REQ-PKG-0055
#[test]
fn a_role_change_needs_a_major_version() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    assert!(world.publish(&[]).status.success());
    world.accept("out");
    world.package("1.1.0", FRAME_DAT);
    let refused = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(!refused.status.success());
    let message = stderr(&refused);
    assert!(message.contains("the gate `interface`"), "{message}");
    assert!(message.contains("needs a major step"), "{message}");
    assert!(message.contains("a breaking change needs a new major version"), "{message}");
    assert!(message.contains("parameter `value` was `abs` and is `dat`"), "{message}");
    assert!(!world.root.join("out2").exists());
}

/// REQ-PKG-0055
#[test]
fn an_addition_needs_a_minor_step_and_no_change_a_patch() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    assert!(world.publish(&[]).status.success());
    world.accept("out");
    world.package("1.0.1", &format!("{FRAME}\n{EXTRA}"));
    let patch = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(!patch.status.success());
    assert!(stderr(&patch).contains("needs a minor step"), "{}", stderr(&patch));
    assert!(stderr(&patch).contains("verb wire::double: added"), "{}", stderr(&patch));
    world.package("1.1.0", &format!("{FRAME}\n{EXTRA}"));
    let minor = world.publish_to(&world.registry_url(), "work/wire", "out3", &[]);
    assert!(minor.status.success(), "{}", stderr(&minor));
    world.package("1.0.1", FRAME);
    let same = world.publish_to(&world.registry_url(), "work/wire", "out4", &[]);
    assert!(same.status.success(), "no change is a patch: {}", stderr(&same));
    let index = world.read("out4/index/work/wire");
    assert_eq!(index.lines().count(), 2, "the existing line stays and the new one is added");
}

/// REQ-PKG-0055
#[test]
fn before_1_0_a_breaking_change_needs_a_minor_step() {
    let world = World::new();
    world.package("0.1.0", FRAME);
    assert!(world.publish(&[]).status.success());
    world.accept("out");
    world.package("0.1.1", FRAME_DAT);
    let refused = world.publish_to(&world.registry_url(), "work/wire", "out2", &[]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("needs a minor step"), "{}", stderr(&refused));
    world.package("0.2.0", FRAME_DAT);
    let accepted = world.publish_to(&world.registry_url(), "work/wire", "out3", &[]);
    assert!(accepted.status.success(), "{}", stderr(&accepted));
}

/// REQ-PKG-0057
#[test]
fn publishing_twice_gives_the_same_archive_and_line() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    assert!(world.publish_to(&world.registry_url(), "work/wire", "first", &[]).status.success());
    assert!(world.publish_to(&world.registry_url(), "work/wire", "second", &[]).status.success());
    assert_eq!(
        fs::read(world.root.join("first/archives/work/wire/1.0.0.tar")).expect("archive"),
        fs::read(world.root.join("second/archives/work/wire/1.0.0.tar")).expect("archive")
    );
    assert_eq!(world.read("first/index/work/wire"), world.read("second/index/work/wire"));
}

/// REQ-PKG-0057
#[test]
fn the_output_may_not_be_inside_the_package_except_below_target() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let inside = world.publish_to(&world.registry_url(), "work/wire", "pkg/out", &[]);
    assert!(!inside.status.success());
    assert!(stderr(&inside).contains("the gate `output`"), "{}", stderr(&inside));
    let below = world.publish_to(&world.registry_url(), "work/wire", "pkg/target/out", &[]);
    assert!(below.status.success(), "{}", stderr(&below));
    let default = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--package", "work/wire", "--to", &world.registry_url()])
        .current_dir(world.package_dir())
        .env("ACTUS_HOME", world.root.join("home"))
        .output()
        .expect("run");
    assert!(default.status.success(), "{}", stderr(&default));
    assert!(world.root.join("pkg/target/actus-publish/work-wire/1.0.0/index/work/wire").is_file());
}

/// REQ-PKG-0057, BUG-0196
///
/// The gate compares real directories: an output written through a symlink to the
/// package is inside the package, however the path is spelled (the temporary
/// directory of macOS is such a symlink).
#[cfg(unix)]
#[test]
fn the_output_inside_the_package_through_a_symlink_is_refused() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    std::os::unix::fs::symlink(world.root.join("pkg"), world.root.join("alias"))
        .expect("create the symlink");
    let inside = world.publish_to(&world.registry_url(), "work/wire", "alias/out", &[]);
    assert!(!inside.status.success(), "{}", stderr(&inside));
    assert!(stderr(&inside).contains("the gate `output`"), "{}", stderr(&inside));
    let below = world.publish_to(&world.registry_url(), "work/wire", "alias/target/out", &[]);
    assert!(below.status.success(), "{}", stderr(&below));
}

/// REQ-PKG-0051
#[test]
fn offline_reads_only_a_registry_that_is_a_directory() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let https = world.publish_to("https://registry.invalid", "work/wire", "out", &["--offline"]);
    assert!(!https.status.success());
    assert!(
        stderr(&https).contains("--offline does not allow reading a registry"),
        "{}",
        stderr(&https)
    );
    let file = world.publish(&["--offline"]);
    assert!(file.status.success(), "{}", stderr(&file));
    let named = Command::new(env!("CARGO_BIN_EXE_actus"))
        .args(["publish", "--package", "work/wire", "--to", "nowhere"])
        .current_dir(world.package_dir())
        .output()
        .expect("run");
    assert!(
        stderr(&named).contains("neither a base URL nor a name of `[registries]`"),
        "{}",
        stderr(&named)
    );
}

/// REQ-PKG-0051
#[test]
fn the_remote_options_need_package_and_do_not_mix_with_the_local_form() {
    let world = World::new();
    world.package("1.0.0", FRAME);
    let run = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .arg("publish")
            .args(arguments)
            .current_dir(world.package_dir())
            .output()
            .expect("run")
    };
    let lonely = run(&["--to", "file:///x"]);
    assert_eq!(lonely.status.code(), Some(2));
    assert!(stderr(&lonely).contains("need `--package <owner>/<name>`"), "{}", stderr(&lonely));
    let mixed = run(&["--package", "work/wire", "--registry", "somewhere"]);
    assert_eq!(mixed.status.code(), Some(2));
    assert!(stderr(&mixed).contains("belong to the local form"), "{}", stderr(&mixed));
}

/// REQ-PKG-0051
#[test]
fn the_local_form_still_writes_the_local_registry() {
    let world = World::new();
    world.package("1.0.0", FRAME);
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
    assert!(stdout(&local).contains("published wire@1.0.0"), "{}", stdout(&local));
    assert!(world.root.join("local-registry/index.toml").is_file());
}
