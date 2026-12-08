//! ADR-0144 rules S3, S4 and S8, and the `whoami` paragraph of rule P5 of
//! ADR-0143: `actus search`, `actus info` and `actus whoami`. Registries are
//! temporary directories read through `file://` with a `search.json` written by
//! the test; nothing touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const CATALOG: &str = "{\"version\":1,\"packages\":[\
{\"name\":\"magradze/greeting\",\"description\":\"Returns a greeting text.\",\"version\":\"0.1.4\",\"versions\":[\"0.1.0\",\"0.1.2\",\"0.1.4\"],\"runtime\":\"std\",\"effects\":[],\"repository\":\"https://github.com/magradze/actus-greeting\"},\
{\"name\":\"work/arbor\",\"description\":\"A JSON-like tree.\\u001b[31m red\",\"version\":\"0.3.0\",\"versions\":[\"0.3.0\"],\"runtime\":\"core\",\"effects\":[]},\
{\"name\":\"work/json\",\"description\":\"Parses JSON text.\",\"version\":\"1.0.0\",\"versions\":[\"1.0.0\"],\"runtime\":\"core\",\"effects\":[\"file\",\"network\"]},\
{\"name\":\"work/jsonlines\",\"version\":\"2.0.0\",\"versions\":[\"2.0.0\"],\"runtime\":\"core\",\"effects\":[]}\
]}";

struct World {
    root: PathBuf,
}

impl World {
    fn new(search: Option<&str>) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-catalog-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("registry")).expect("registry");
        fs::create_dir_all(root.join("work")).expect("work directory");
        fs::create_dir_all(root.join("home")).expect("home");
        if let Some(search) = search {
            fs::write(root.join("registry/search.json"), search).expect("search.json");
        }
        Self { root }
    }

    fn registry(&self) -> String {
        file_url::file_url(&self.root.join("registry"))
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_actus"))
            .args(arguments)
            .current_dir(self.root.join("work"))
            .env("ACTUS_HOME", self.root.join("home"))
            .output()
            .expect("run the compiler")
    }

    fn sign_in(&self, registry: &str, expires_at: &str) {
        fs::write(
            self.root.join("home/credentials.toml"),
            format!("[\"{registry}\"]\ntoken = \"actus_SECRET_TOKEN\"\nlogin = \"magradze\"\naccount_id = 42\nexpires_at = \"{expires_at}\"\n"),
        )
        .expect("credentials");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("exit code")
}

/// REQ-CLI-0025
#[test]
fn search_lists_the_matches_with_the_name_first_and_the_description_last() {
    let world = World::new(Some(CATALOG));
    let output = world.run(&["search", "json", "--registry", &world.registry()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let lines: Vec<String> = out(&output).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        [
            "work/json 1.0.0  Parses JSON text.",
            "work/jsonlines 2.0.0",
            "work/arbor 0.3.0  A JSON-like tree. [31m red",
        ]
    );
}

/// REQ-CLI-0025
#[test]
fn search_needs_every_word_and_ignores_case() {
    let world = World::new(Some(CATALOG));
    let output = world.run(&["search", "GREETING", "text", "--registry", &world.registry()]);
    assert_eq!(out(&output), "magradze/greeting 0.1.4  Returns a greeting text.\n");
    let none = world.run(&["search", "greeting", "banana", "--registry", &world.registry()]);
    assert_eq!(code(&none), 0);
    assert!(out(&none).contains("no package"), "{}", out(&none));
    assert!(!out(&none).contains("magradze/greeting"));
}

/// REQ-CLI-0025
#[test]
fn search_reads_the_registry_named_in_the_manifest() {
    let world = World::new(Some(CATALOG));
    fs::write(
        world.root.join("work/Actus.toml"),
        format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[registries]\nlocal = \"{}\"\n",
            world.registry()
        ),
    )
    .expect("manifest");
    let output = world.run(&["search", "tree", "--registry", "local"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(out(&output).starts_with("work/arbor 0.3.0"), "{}", out(&output));
    let unknown = world.run(&["search", "tree", "--registry", "nowhere"]);
    assert_eq!(code(&unknown), 2);
    assert!(err(&unknown).contains("nowhere"), "{}", err(&unknown));
}

/// REQ-CLI-0025
#[test]
fn search_refuses_offline_a_missing_word_and_an_unknown_option() {
    let world = World::new(Some(CATALOG));
    let registry = world.registry();
    let offline = world.run(&["search", "json", "--offline", "--registry", &registry]);
    assert_eq!(code(&offline), 2);
    assert!(err(&offline).contains("--offline"), "{}", err(&offline));
    assert!(out(&offline).is_empty());
    let no_word = world.run(&["search", "--registry", &registry]);
    assert_eq!(code(&no_word), 2);
    assert!(err(&no_word).contains("at least one word"), "{}", err(&no_word));
    let unknown = world.run(&["search", "json", "--color"]);
    assert_eq!(code(&unknown), 2);
    assert!(err(&unknown).contains("--color"), "{}", err(&unknown));
    let twice = world.run(&["search", "json", "--registry", &registry, "--registry", &registry]);
    assert_eq!(code(&twice), 2);
}

/// REQ-CLI-0025
#[test]
fn search_names_a_registry_without_a_catalog_and_refuses_another_format_version() {
    let world = World::new(None);
    let missing = world.run(&["search", "json", "--registry", &world.registry()]);
    assert_eq!(code(&missing), 1);
    assert!(err(&missing).contains("search.json"), "{}", err(&missing));
    assert!(err(&missing).contains(&world.registry()), "{}", err(&missing));
    fs::write(world.root.join("registry/search.json"), "{\"version\":2,\"packages\":[]}")
        .expect("search.json");
    let newer = world.run(&["search", "json", "--registry", &world.registry()]);
    assert_eq!(code(&newer), 1);
    assert!(err(&newer).contains("format version 2"), "{}", err(&newer));
}

/// REQ-CLI-0027
#[test]
fn info_prints_one_fact_per_line_and_the_command_that_adds_the_package() {
    let world = World::new(Some(CATALOG));
    let output = world.run(&["info", "magradze/greeting", "--registry", &world.registry()]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        out(&output),
        "name: magradze/greeting\n\
description: Returns a greeting text.\n\
version: 0.1.4\n\
other versions: 0.1.0, 0.1.2\n\
runtime: std\n\
effects: none\n\
repository: https://github.com/magradze/actus-greeting\n\
add: actus add magradze/greeting\n"
    );
    let plain = world.run(&["info", "work/json", "--registry", &world.registry()]);
    let text = out(&plain);
    assert!(text.contains("effects: file, network\n") && text.contains("other versions: none\n"));
    let bare = out(&world.run(&["info", "work/jsonlines", "--registry", &world.registry()]));
    assert!(!bare.contains("description:") && !bare.contains("repository:"), "{bare}");
}

/// REQ-CLI-0027
#[test]
fn info_refuses_an_unknown_package_offline_and_the_wrong_number_of_names() {
    let world = World::new(Some(CATALOG));
    let registry = world.registry();
    let unknown = world.run(&["info", "work/missing", "--registry", &registry]);
    assert_eq!(code(&unknown), 1);
    assert!(err(&unknown).contains("work/missing"), "{}", err(&unknown));
    let offline = world.run(&["info", "work/json", "--offline", "--registry", &registry]);
    assert_eq!(code(&offline), 2);
    assert!(err(&offline).contains("--offline"), "{}", err(&offline));
    assert_eq!(code(&world.run(&["info", "--registry", &registry])), 2);
    assert_eq!(code(&world.run(&["info", "work/json", "work/arbor", "--registry", &registry])), 2);
}

/// REQ-CLI-0028
#[test]
fn whoami_prints_the_account_and_the_date_without_the_token() {
    let world = World::new(None);
    let registry = world.registry();
    world.sign_in(&registry, "2099-01-01T00:00:00.000Z");
    let output = world.run(&["whoami", "--registry", &registry]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        out(&output),
        format!("magradze (github:42) on {registry}, valid until 2099-01-01\n")
    );
    assert!(!out(&output).contains("SECRET") && !err(&output).contains("SECRET"));
}

/// REQ-CLI-0028
#[test]
fn whoami_says_when_the_sign_in_has_expired() {
    let world = World::new(None);
    let registry = world.registry();
    world.sign_in(&registry, "2020-02-03T04:05:06.000Z");
    let output = world.run(&["whoami", "--registry", &registry]);
    assert_eq!(
        out(&output),
        format!("magradze (github:42) on {registry}, expired on 2020-02-03\n")
    );
    assert!(!out(&output).contains("SECRET"));
}

/// REQ-CLI-0028
#[test]
fn whoami_without_a_sign_in_exits_with_status_1() {
    let world = World::new(None);
    let registry = world.registry();
    let output = world.run(&["whoami", "--registry", &registry]);
    assert_eq!(code(&output), 1);
    assert_eq!(out(&output), format!("not signed in to {registry}\n"));
    world.sign_in("https://other.test", "2099-01-01T00:00:00.000Z");
    let other = world.run(&["whoami", "--registry", &registry]);
    assert_eq!(code(&other), 1, "a sign-in to another registry is not this one");
    let extra = world.run(&["whoami", "somebody"]);
    assert_eq!(code(&extra), 1);
}

/// REQ-CLI-0025, REQ-CLI-0027, REQ-CLI-0028
#[test]
fn the_new_commands_are_listed_and_have_help() {
    let world = World::new(None);
    let top = out(&world.run(&["--help"]));
    for command in ["search", "info", "whoami"] {
        assert!(top.contains(&format!("  {command} ")), "{command} is not in the command list");
        let help = world.run(&[command, "--help"]);
        assert_eq!(code(&help), 0);
        assert!(out(&help).starts_with(&format!("usage: actus {command}")), "{}", out(&help));
    }
}
