//! ADR-0139 rule R1: reading `config.json` and the index files of a registry.
//! Every registry here is a temporary directory read through `file://`; no
//! test touches the network.

#[path = "support/file_url.rs"]
mod file_url;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use actus::ast::Effect;
use actus::configuration::{PackageName, RuntimeProfile, Version};
use actus::packages::registry::{FetchError, IndexError, RegistryReader, RegistryTransport};

const CHECKSUM: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// A registry in a temporary directory, removed when the test ends.
struct Registry {
    root: PathBuf,
}

impl Registry {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "actus-registry-index-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("create registry root");
        Self { root }
    }

    /// A registry that serves `config.json` with the template `dl`.
    fn with_config(dl: &str) -> Self {
        let registry = Self::new();
        registry.write("config.json", &format!("{{\"dl\": \"{dl}\"}}"));
        registry
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        fs::write(path, text).expect("write registry file");
    }

    fn write_index(&self, package: &str, lines: &str) {
        self.write(&format!("index/{package}"), lines);
    }

    fn url(&self) -> String {
        file_url(&self.root)
    }

    fn reader(&self) -> RegistryReader {
        RegistryReader::open(&self.url()).expect("a file registry opens")
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn file_url(path: &Path) -> String {
    file_url::file_url(path)
}

fn package(text: &str) -> PackageName {
    PackageName::parse(text).expect("a valid package name")
}

/// One index line for `work/wire` at `version`, with `extra` added inside the
/// object.
fn line(version: &str, extra: &str) -> String {
    format!(
        "{{\"name\":\"work/wire\",\"version\":\"{version}\",\"sha256\":\"{CHECKSUM}\",\"compiler\":\"0.3.0\",\"runtime\":\"core\"{extra}}}"
    )
}

fn versions_of(registry: &Registry, text: &str) -> Result<Vec<String>, IndexError> {
    registry.write_index("work/wire", text);
    registry
        .reader()
        .versions(&package("work/wire"))
        .map(|entries| entries.iter().map(|entry| entry.version.to_string()).collect())
}

fn rejection(text: &str) -> IndexError {
    versions_of(&Registry::new(), text).expect_err("the index must be rejected")
}

/// REQ-PKG-0012
#[test]
fn config_json_names_the_download_template() {
    let registry = Registry::with_config("https://dl.example.com/{owner}/{name}/{version}.tar");
    let config = registry.reader().config().expect("config.json is valid");
    assert_eq!(config.download_template(), "https://dl.example.com/{owner}/{name}/{version}.tar");
    let version = Version::parse("1.2.3-beta.1").expect("version");
    assert_eq!(
        config.archive_url(&package("work/wire"), &version),
        "https://dl.example.com/work/wire/1.2.3-beta.1.tar"
    );
}

/// REQ-PKG-0012
#[test]
fn a_bad_config_json_is_rejected_with_its_url() {
    let url_of = |registry: &Registry| format!("{}/config.json", registry.url());
    for (text, problem) in [
        ("not json", "not a valid config.json"),
        ("{}", "not a valid config.json"),
        ("{\"dl\": 3}", "not a valid config.json"),
        ("{\"dl\": \"http://x/{owner}/{name}/{version}\"}", "starts with `https://` or `file://`"),
        ("{\"dl\": \"https://x/{owner}/{name}\"}", "holds {version}"),
        ("{\"dl\": \"https://x/{name}/{version}\"}", "holds {owner}"),
    ] {
        let registry = Registry::new();
        registry.write("config.json", text);
        let error = registry.reader().config().expect_err("config.json must be rejected");
        assert!(error.to_string().contains(problem), "{text}: {error}");
        assert_eq!(error.url(), url_of(&registry));
        assert!(!error.is_missing());
    }
}

/// REQ-PKG-0012, REQ-PKG-0016
#[test]
fn a_registry_without_config_json_is_missing_it() {
    let registry = Registry::new();
    let error = registry.reader().config().expect_err("there is no config.json");
    assert!(error.is_missing());
    assert!(error.to_string().starts_with(&format!("{}/config.json: ", registry.url())));
}

/// REQ-PKG-0013
#[test]
fn the_index_file_of_a_package_is_under_index_owner_name() {
    let registry = Registry::new();
    assert_eq!(
        registry.reader().index_url(&package("actus-lang/wire")),
        format!("{}/index/actus-lang/wire", registry.url())
    );
    let slash = RegistryReader::open("file:///srv/registry/").expect("opens");
    assert_eq!(slash.config_url(), "file:///srv/registry/config.json");
}

/// REQ-PKG-0013
#[test]
fn the_scheme_of_the_base_url_chooses_the_transport() {
    assert!(RegistryReader::open("file:///srv/registry").is_ok());
    assert!(RegistryReader::open("https://packages.example.com").is_ok());
    for url in ["http://packages.example.com", "ftp://x", "packages.example.com", ""] {
        let error = RegistryReader::open(url).err().expect("the scheme is not read");
        assert!(error.to_string().contains("`https://` or `file://`"), "{url}: {error}");
    }
}

/// REQ-PKG-0013
#[test]
fn a_package_the_registry_does_not_serve_is_missing() {
    let registry = Registry::with_config("file:///x/{owner}/{name}/{version}");
    let error = registry.reader().versions(&package("work/wire")).expect_err("no index file");
    assert!(error.is_missing());
    assert_eq!(error.line(), None);
    assert_eq!(error.url(), format!("{}/index/work/wire", registry.url()));
}

/// REQ-PKG-0013
#[test]
fn a_file_url_may_escape_characters_and_a_directory_is_not_a_file() {
    let registry = Registry::new();
    registry.write("with space/index/work/wire", &line("1.0.0", ""));
    let escaped = format!("{}/with%20space", registry.url());
    let reader = RegistryReader::open(&escaped).expect("opens");
    assert_eq!(reader.versions(&package("work/wire")).expect("reads").len(), 1);
    registry.write("index/work/wire/inner", "");
    let error = registry.reader().versions(&package("work/wire")).expect_err("a directory");
    assert!(error.is_missing());
}

/// REQ-PKG-0013
#[test]
fn a_reader_fetches_through_the_transport_it_is_given() {
    struct Fixed;
    impl RegistryTransport for Fixed {
        fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
            match url {
                "https://registry.test/index/work/wire" => Ok(line("1.0.0", "").into_bytes()),
                _ => Err(FetchError::NotFound),
            }
        }
    }
    let reader = RegistryReader::with_transport("https://registry.test", Box::new(Fixed));
    assert_eq!(reader.versions(&package("work/wire")).expect("reads").len(), 1);
    assert!(reader.versions(&package("work/other")).expect_err("not served").is_missing());
}

/// REQ-PKG-0014
#[test]
fn an_index_line_has_every_field() {
    let registry = Registry::new();
    let extra = format!(
        ",\"dependencies\":[{{\"name\":\"codec\",\"package\":\"actus-lang/codec\",\"requirement\":\"^2.1\"}},{{\"name\":\"board\",\"package\":\"work/board\",\"requirement\":\">=1, <3\",\"registry\":\"https://other.example.com\"}}],\"effects\":[\"clock\",\"network\"],\"interface\":\"{CHECKSUM}\",\"yanked\":true"
    );
    registry.write_index("work/wire", &format!("{}\n", line("1.4.0-rc.1", &extra)));
    let entries = registry.reader().versions(&package("work/wire")).expect("reads");
    let entry = &entries[0];
    assert_eq!(entry.package, package("work/wire"));
    assert_eq!(entry.version.to_string(), "1.4.0-rc.1");
    assert_eq!(entry.checksum, CHECKSUM);
    assert_eq!(entry.compiler.to_string(), "0.3.0");
    assert_eq!(entry.runtime, RuntimeProfile::Core);
    assert_eq!(entry.effects, [Effect::Clock, Effect::Network]);
    assert_eq!(entry.interface_hash.as_deref(), Some(CHECKSUM));
    assert!(entry.yanked);
    assert_eq!(entry.dependencies.len(), 2);
    assert_eq!(entry.dependencies[0].local_name, "codec");
    assert_eq!(entry.dependencies[0].package, package("actus-lang/codec"));
    assert_eq!(entry.dependencies[0].requirement.to_string(), "^2.1");
    assert_eq!(entry.dependencies[0].registry, None);
    assert_eq!(entry.dependencies[1].registry.as_deref(), Some("https://other.example.com"));
}

/// REQ-PKG-0014
#[test]
fn the_optional_fields_default_to_none() {
    let registry = Registry::new();
    registry.write_index("work/wire", &line("1.0.0", ""));
    let entry = registry.reader().versions(&package("work/wire")).expect("reads").remove(0);
    assert!(entry.dependencies.is_empty());
    assert!(entry.effects.is_empty());
    assert_eq!(entry.interface_hash, None);
    assert!(!entry.yanked);
}

/// REQ-PKG-0014
#[test]
fn every_runtime_profile_is_read() {
    for (name, profile) in [
        ("core", RuntimeProfile::Core),
        ("freestanding", RuntimeProfile::Freestanding),
        ("std", RuntimeProfile::Std),
    ] {
        let registry = Registry::new();
        registry.write_index(
            "work/wire",
            &line("1.0.0", "").replace("\"core\"", &format!("\"{name}\"")),
        );
        let entry = registry.reader().versions(&package("work/wire")).expect("reads").remove(0);
        assert_eq!(entry.runtime, profile);
    }
}

/// REQ-PKG-0014
#[test]
fn a_missing_required_field_is_rejected() {
    for field in ["name", "version", "sha256", "compiler", "runtime"] {
        let mut object: serde_json::Value =
            serde_json::from_str(&line("1.0.0", "")).expect("a JSON line");
        object.as_object_mut().expect("object").remove(field);
        let error = rejection(&object.to_string());
        assert!(error.to_string().contains(&format!("missing field `{field}`")), "{error}");
    }
}

/// REQ-PKG-0014
#[test]
fn an_invalid_value_is_rejected_with_its_problem() {
    let cases = [
        (line("1.0.0", "").replace("work/wire", "Work/wire"), "lower case"),
        (line("1.0.0", "").replace("work/wire", "wire"), "<owner>/<name>"),
        (line("1.0", ""), "invalid version `1.0`"),
        (line("1.0.0+build", ""), "invalid version `1.0.0+build`"),
        (line("1.0.0", "").replace(CHECKSUM, "abc"), "`sha256` is `abc`"),
        (line("1.0.0", "").replace("sha256:", "md5:"), "`sha256` is"),
        (line("1.0.0", "").replace("\"0.3.0\"", "\"new\""), "invalid compiler version `new`"),
        (line("1.0.0", "").replace("\"core\"", "\"hosted\""), "hosted"),
        (line("1.0.0", ",\"effects\":[\"teleport\"]"), "unknown effect `teleport`"),
        (line("1.0.0", ",\"interface\":\"abc\""), "`interface` is `abc`"),
        (line("1.0.0", ",\"yanked\":\"no\""), "invalid type"),
    ];
    for (text, problem) in cases {
        let error = rejection(&text);
        assert!(error.to_string().contains(problem), "{text}: {error}");
    }
}

/// REQ-PKG-0014
#[test]
fn an_invalid_dependency_is_rejected() {
    let dependency = |fields: &str| line("1.0.0", &format!(",\"dependencies\":[{{{fields}}}]"));
    let valid = "\"name\":\"codec\",\"package\":\"work/codec\",\"requirement\":\"^1\"";
    assert!(versions_of(&Registry::new(), &dependency(valid)).is_ok());
    for (fields, problem) in [
        (valid.replace("\"codec\"", "\"1codec\""), "not a valid module name"),
        (valid.replace("work/codec", "codec"), "dependency `codec`"),
        (valid.replace("work/codec", "actus/codec"), "reserved"),
        (valid.replace("^1", "one"), "invalid requirement `one`"),
        (format!("{valid},\"registry\":\"http://x\""), "not an `https://` or `file://`"),
        ("\"name\":\"codec\",\"package\":\"work/codec\"".to_owned(), "missing field `requirement`"),
    ] {
        let error = rejection(&dependency(&fields));
        assert!(error.to_string().contains(problem), "{fields}: {error}");
    }
}

/// REQ-PKG-0015
#[test]
fn unknown_fields_are_ignored() {
    let registry = Registry::new();
    registry.write("config.json", "{\"dl\":\"file:///x/{owner}/{name}/{version}\",\"api\":\"v2\"}");
    assert!(registry.reader().config().is_ok());
    let extra = ",\"license\":\"MIT\",\"features\":{\"a\":[1,2]},\"dependencies\":[{\"name\":\"codec\",\"package\":\"work/codec\",\"requirement\":\"1\",\"optional\":true}]";
    assert_eq!(versions_of(&registry, &line("1.0.0", extra)).expect("reads"), ["1.0.0"]);
}

/// REQ-PKG-0016
#[test]
fn a_malformed_line_names_the_url_and_the_line_number() {
    let registry = Registry::new();
    let text = format!("{}\n\n{}\n{{not json}}\n", line("1.0.0", ""), line("1.1.0", ""));
    let error = versions_of(&registry, &text).expect_err("line 4 is not JSON");
    assert_eq!(error.line(), Some(4));
    assert_eq!(error.url(), format!("{}/index/work/wire", registry.url()));
    assert!(!error.is_missing());
    assert!(
        error.to_string().starts_with(&format!("{}/index/work/wire line 4: ", registry.url())),
        "{error}"
    );
}

/// REQ-PKG-0016
#[test]
fn a_registry_file_that_is_not_text_is_rejected() {
    let registry = Registry::new();
    fs::create_dir_all(registry.root.join("index/work")).expect("directory");
    fs::write(registry.root.join("index/work/wire"), [0xff, 0xfe, 0x00]).expect("write");
    let error = registry.reader().versions(&package("work/wire")).expect_err("not UTF-8");
    assert!(error.to_string().contains("not UTF-8"), "{error}");
}

/// REQ-PKG-0014, REQ-PKG-0017
#[test]
fn the_versions_come_back_in_file_order_and_blank_lines_are_skipped() {
    let text = format!(
        "{}\n\n{}\n  \n{}",
        line("1.10.0", ""),
        line("1.2.0", ""),
        line("2.0.0-alpha.1", "")
    );
    assert_eq!(
        versions_of(&Registry::new(), &text).expect("reads"),
        ["1.10.0", "1.2.0", "2.0.0-alpha.1"]
    );
    assert_eq!(versions_of(&Registry::new(), "").expect("an empty file"), Vec::<String>::new());
}

/// REQ-PKG-0017
#[test]
fn a_version_listed_twice_is_rejected() {
    let text = format!("{}\n{}\n{}\n", line("1.0.0", ""), line("1.1.0", ""), line("1.0.0", ""));
    let error = rejection(&text);
    assert_eq!(error.line(), Some(3));
    assert!(
        error.to_string().contains("version 1.0.0 is listed again; it is on line 1"),
        "{error}"
    );
}

/// REQ-PKG-0017
#[test]
fn a_line_for_another_package_is_rejected() {
    let text = format!(
        "{}\n{}\n",
        line("1.0.0", ""),
        line("1.1.0", "").replace("work/wire", "work/other")
    );
    let error = rejection(&text);
    assert_eq!(error.line(), Some(2));
    assert!(error.to_string().contains("is for `work/other`, not for `work/wire`"), "{error}");
}
