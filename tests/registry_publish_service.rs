//! ADR-0143 rules P1 to P5 and P16: `actus login`, `actus logout` and `actus
//! publish --package` without `--out` talk to the service of a registry and to
//! GitHub through the system `curl`. No test touches the network: the test
//! writes a script named `curl` into a directory that it puts first on `PATH`
//! of the child process. The script answers by method and URL from files of the
//! test and logs every call, with the contents of the header and body files
//! that `curl` was given, so a test can see that no token is on the command
//! line.
#![cfg(unix)]

#[path = "support/file_url.rs"]
mod file_url;
#[path = "support/publish_world.rs"]
mod publish_world;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use publish_world::{FRAME, World, stderr, stdout};

const REGISTRY: &str = "https://registry.test";
const SERVICE: &str = "https://service.test";

/// The script that stands for `curl`. It reads the arguments the compiler gives
/// `curl`, logs them with the files they name, and answers from
/// `$FAKE_DIR/<METHOD>_<url with every non-alphanumeric byte as _>`: the first
/// line is the HTTP status and the rest the body. `<key>.<n>` answers the n-th
/// call of that key. A key without a file is a 404. With `--fail` an error
/// status ends with exit status 22 as `curl` does.
const FAKE_CURL: &str = r#"#!/bin/sh
method=GET; headers=""; data=""; output=""; fail=0; url=""
while [ $# -gt 0 ]; do
  case "$1" in
    --request) method="$2"; shift ;;
    --header) headers="${2#@}"; shift ;;
    --data-binary) data="${2#@}"; shift ;;
    --output) output="$2"; shift ;;
    --fail) fail=1 ;;
    --proto|--proto-redir|--connect-timeout|--max-time|--max-filesize|--write-out) shift ;;
  esac
  url="$1"; shift
done
case "$method" in GET|POST|DELETE) ;; *) method=GET ;; esac
key="${method}_$(printf %s "$url" | tr -c 'A-Za-z0-9' '_')"
{
  echo "CALL $method $url"
  [ -n "$headers" ] && sed 's/^/HEADER /' "$headers"
  [ -n "$data" ] && { printf 'BODY '; cat "$data"; echo; }
} >> "$FAKE_LOG"
echo "$method $url" >> "$FAKE_ARGUMENTS"
count=$(cat "$FAKE_DIR/count_$key" 2>/dev/null || echo 0)
count=$((count + 1)); echo "$count" > "$FAKE_DIR/count_$key"
answer="$FAKE_DIR/$key.$count"; [ -f "$answer" ] || answer="$FAKE_DIR/$key"
if [ ! -f "$answer" ]; then printf 404; exit 22; fi
status=$(head -n 1 "$answer")
tail -n +2 "$answer" > "$output"
printf '%s' "$status"
if [ "$fail" = 1 ] && [ "$status" -ge 400 ]; then exit 22; fi
exit 0
"#;

struct Fake {
    world: World,
}

impl Fake {
    fn new() -> Self {
        let fake = Self { world: World::new() };
        fs::create_dir_all(fake.dir()).expect("answers directory");
        fs::create_dir_all(fake.bin()).expect("bin directory");
        let curl = fake.bin().join("curl");
        fs::write(&curl, FAKE_CURL).expect("write the fake curl");
        fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).expect("make it executable");
        fake.answer("GET", &format!("{REGISTRY}/config.json"), 200, &config(true));
        fake
    }

    fn dir(&self) -> PathBuf {
        self.world.root.join("answers")
    }

    fn bin(&self) -> PathBuf {
        self.world.root.join("bin")
    }

    fn home(&self) -> PathBuf {
        self.world.root.join("home")
    }

    fn log(&self) -> String {
        fs::read_to_string(self.world.root.join("calls.log")).unwrap_or_default()
    }

    fn calls(&self) -> Vec<String> {
        let text = fs::read_to_string(self.world.root.join("arguments.log")).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    /// The answer of every call of `method` `url`.
    fn answer(&self, method: &str, url: &str, status: u16, body: &str) {
        self.write_answer(&answer_key(method, url), status, body);
    }

    /// The answer of the `n`-th call of `method` `url`.
    fn answer_nth(&self, method: &str, url: &str, n: u32, status: u16, body: &str) {
        self.write_answer(&format!("{}.{n}", answer_key(method, url)), status, body);
    }

    fn write_answer(&self, name: &str, status: u16, body: &str) {
        fs::write(self.dir().join(name), format!("{status}\n{body}")).expect("write an answer");
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_actus"));
        let path =
            format!("{}:{}", self.bin().display(), std::env::var("PATH").unwrap_or_default());
        command
            .args(arguments)
            .current_dir(self.world.package_dir())
            .env("PATH", path)
            .env("ACTUS_HOME", self.home())
            .env("FAKE_DIR", self.dir())
            .env("FAKE_LOG", self.world.root.join("calls.log"))
            .env("FAKE_ARGUMENTS", self.world.root.join("arguments.log"));
        command
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.command(arguments).output().expect("run the compiler")
    }

    /// Writes `credentials.toml` as `actus login` would for this registry.
    fn sign_in(&self, expires_at: &str) {
        fs::create_dir_all(self.home()).expect("home");
        fs::write(
            self.home().join("credentials.toml"),
            format!("[\"{REGISTRY}\"]\ntoken = \"actus_TOKEN\"\nlogin = \"magradze\"\naccount_id = 42\nexpires_at = \"{expires_at}\"\n"),
        )
        .expect("credentials");
    }

    fn package(&self) {
        self.world.package("1.0.0", FRAME);
    }
}

fn answer_key(method: &str, url: &str) -> String {
    let url: String = url
        .bytes()
        .map(|byte| if byte.is_ascii_alphanumeric() { byte as char } else { '_' })
        .collect();
    format!("{method}_{url}")
}

fn config(with_service: bool) -> String {
    let service = if with_service { format!(",\"service\":\"{SERVICE}\"") } else { String::new() };
    format!(
        "{{\"compiler\":\"0.5.1\",\"dl\":\"{REGISTRY}/archives/{{owner}}/{{name}}/{{version}}.tar\"{service}}}"
    )
}

fn publish(fake: &Fake, extra: &[&str]) -> Output {
    let mut arguments = vec!["publish", "--package", "work/wire", "--to", REGISTRY];
    arguments.extend_from_slice(extra);
    fake.run(&arguments)
}

fn accept_session(fake: &Fake) {
    fake.answer("GET", &format!("{SERVICE}/v1/login"), 200, "{\"github_client_id\":\"Iv1.id\"}");
    fake.answer(
        "POST",
        "https://github.com/login/device/code",
        200,
        "{\"device_code\":\"DC\",\"user_code\":\"ABCD-1234\",\"verification_uri\":\"https://github.com/login/device\",\"expires_in\":900,\"interval\":0}",
    );
    let token_url = "https://github.com/login/oauth/access_token";
    fake.answer_nth("POST", token_url, 1, 200, "{\"error\":\"authorization_pending\"}");
    fake.answer("POST", token_url, 200, "{\"access_token\":\"gho_GITHUBSECRET\"}");
    fake.answer(
        "POST",
        &format!("{SERVICE}/v1/sessions"),
        201,
        "{\"token\":\"actus_TOKEN\",\"account\":{\"id\":42,\"login\":\"magradze\"},\"expires_at\":\"2099-01-01T00:00:00.000Z\"}",
    );
}

/// REQ-CLI-0021, REQ-PKG-0081, REQ-PKG-0080
#[test]
fn login_prints_the_code_and_the_address_and_stores_only_the_registry_token() {
    let fake = Fake::new();
    accept_session(&fake);
    let output = fake.run(&["login", "--registry", REGISTRY]);
    assert!(output.status.success(), "{}", stderr(&output));
    let lines: Vec<String> = stdout(&output).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        [
            "ABCD-1234",
            "https://github.com/login/device",
            "signed in to https://registry.test as magradze"
        ]
    );
    let credentials = fake.home().join("credentials.toml");
    let text = fs::read_to_string(&credentials).expect("credentials.toml");
    assert!(
        text.contains("[\"https://registry.test\"]") && text.contains("token = \"actus_TOKEN\""),
        "{text}"
    );
    assert!(text.contains("login = \"magradze\"") && text.contains("account_id = 42"), "{text}");
    assert!(!text.contains("GITHUBSECRET"), "the GitHub token is never written");
    let mode = fs::metadata(&credentials).expect("metadata").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(fake.log().contains("BODY {\"github_token\":\"gho_GITHUBSECRET\"}"), "{}", fake.log());
    let calls = fake.calls().join("\n");
    assert!(!calls.contains("SECRET") && !calls.contains("actus_TOKEN"), "{calls}");
}

/// REQ-CLI-0021, REQ-PKG-0080
#[test]
fn login_to_a_registry_without_a_service_says_so_and_names_out() {
    let fake = Fake::new();
    fake.answer("GET", &format!("{REGISTRY}/config.json"), 200, &config(false));
    let output = fake.run(&["login", "--registry", REGISTRY]);
    assert!(!output.status.success());
    let message = stderr(&output);
    assert!(message.contains("cannot be signed in to") && message.contains("--out"), "{message}");
    assert!(!fake.home().join("credentials.toml").exists());
}

/// REQ-CLI-0022
#[test]
fn logout_revokes_the_token_with_a_header_file_and_removes_the_entry() {
    let fake = Fake::new();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    fake.answer("DELETE", &format!("{SERVICE}/v1/sessions"), 204, "");
    let output = fake.run(&["logout", "--registry", REGISTRY]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "signed out of https://registry.test\n");
    assert!(fake.log().contains("HEADER Authorization: Bearer actus_TOKEN"), "{}", fake.log());
    assert!(!fake.calls().join("\n").contains("actus_TOKEN"));
    let text = fs::read_to_string(fake.home().join("credentials.toml")).expect("file");
    assert!(!text.contains("actus_TOKEN"), "{text}");
}

/// REQ-CLI-0022
#[test]
fn logout_removes_the_local_entry_even_when_the_service_refuses_the_revocation() {
    let fake = Fake::new();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    fake.answer(
        "DELETE",
        &format!("{SERVICE}/v1/sessions"),
        401,
        "{\"error\":{\"code\":\"INVALID_TOKEN\",\"message\":\"unknown\"}}",
    );
    let output = fake.run(&["logout", "--registry", REGISTRY]);
    assert!(output.status.success());
    assert!(stderr(&output).contains("INVALID_TOKEN"), "{}", stderr(&output));
    assert_eq!(stdout(&output), "signed out of https://registry.test\n");
    let text = fs::read_to_string(fake.home().join("credentials.toml")).expect("file");
    assert!(!text.contains("actus_TOKEN"), "{text}");
}

fn accept_publication(fake: &Fake) {
    fake.answer(
        "POST",
        &format!("{SERVICE}/v1/publications"),
        202,
        "{\"id\":7,\"url\":\"https://github.com/actus-lang/registry-index/pull/7\"}",
    );
}

fn status(state: &str, findings: &str) -> String {
    format!(
        "{{\"state\":\"{state}\",\"url\":\"https://packages.test/work/wire/1.0.0.tar\",\"findings\":{findings}}}"
    )
}

/// REQ-CLI-0018, REQ-CLI-0020, REQ-PKG-0080
#[test]
fn publish_sends_the_bytes_that_out_writes_and_waits_until_it_is_published() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    accept_publication(&fake);
    let url = format!("{SERVICE}/v1/publications/7");
    fake.answer_nth("GET", &url, 1, 200, &status("checking", "[]"));
    fake.answer("GET", &url, 200, &status("published", "[]"));
    let output = publish(&fake, &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(
        stdout(&output)
            .ends_with("published work/wire 1.0.0: https://packages.test/work/wire/1.0.0.tar\n"),
        "{}",
        stdout(&output)
    );
    // The same gates with `--out` write the files whose bytes were sent.
    let written = publish(&fake, &["--out", fake.world.root.join("out").to_str().expect("path")]);
    assert!(written.status.success(), "{}", stderr(&written));
    let index = fake.world.read("out/index/work/wire");
    let provenance = fake.world.read("out/provenance/work/wire/1.0.0.json");
    let posted = fake
        .log()
        .lines()
        .find_map(|line| {
            line.strip_prefix("BODY ").filter(|body| body.contains("index_line")).map(str::to_owned)
        })
        .expect("the posted body");
    let body: serde_json::Value = serde_json::from_str(&posted).expect("JSON");
    assert_eq!(body["index_line"].as_str().map(|line| format!("{line}\n")), Some(index));
    assert_eq!(body["provenance"], provenance);
    assert!(fake.log().contains("HEADER Authorization: Bearer actus_TOKEN"));
    assert!(!fake.calls().join("\n").contains("actus_TOKEN"));
    assert!(!posted.contains("archive"), "the archive is not sent");
}

/// REQ-CLI-0020
#[test]
fn a_refused_publication_exits_one_and_lists_each_finding() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    accept_publication(&fake);
    let findings = "[{\"code\":\"INTERFACE_CHANGED\",\"message\":\"the interface changed\"},{\"code\":\"SOURCE\",\"message\":\"no tag\"}]";
    fake.answer("GET", &format!("{SERVICE}/v1/publications/7"), 200, &status("refused", findings));
    let output = publish(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("refused work/wire 1.0.0"), "{message}");
    assert!(message.contains("INTERFACE_CHANGED: the interface changed"), "{message}");
    assert!(message.contains("SOURCE: no tag"), "{message}");
}

/// REQ-CLI-0020
#[test]
fn no_wait_returns_when_the_service_accepted_the_publication() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    accept_publication(&fake);
    let output = publish(&fake, &["--no-wait"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("publication 7") && text.contains("pull/7"), "{text}");
    assert!(
        !fake.calls().iter().any(|call| call.contains("/v1/publications/")),
        "no status was asked"
    );
}

/// REQ-CLI-0018
#[test]
fn the_error_of_the_service_is_reported_with_its_code_and_message() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    fake.answer(
        "POST",
        &format!("{SERVICE}/v1/publications"),
        409,
        "{\"error\":{\"code\":\"VERSION_EXISTS\",\"message\":\"work/wire 1.0.0 is already published\"}}",
    );
    let output = publish(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("VERSION_EXISTS: work/wire 1.0.0 is already published"), "{message}");
}

/// REQ-CLI-0018
#[test]
fn publish_without_a_valid_sign_in_asks_to_run_login_and_sends_nothing() {
    let fake = Fake::new();
    fake.package();
    let missing = publish(&fake, &[]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("actus login"), "{}", stderr(&missing));
    fake.sign_in("2020-01-01T00:00:00.000Z");
    let expired = publish(&fake, &[]);
    assert_eq!(expired.status.code(), Some(1));
    assert!(stderr(&expired).contains("expired") && stderr(&expired).contains("actus login"));
    assert!(!fake.calls().iter().any(|call| call.contains(SERVICE)), "{:?}", fake.calls());
}

/// REQ-CLI-0019, REQ-CLI-0018
#[test]
fn out_writes_the_files_and_sends_nothing_to_the_service() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    let out = fake.world.root.join("out");
    let output = publish(&fake, &["--out", out.to_str().expect("path")]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(out.join("index/work/wire").is_file());
    assert!(!fake.calls().iter().any(|call| call.contains(SERVICE)), "{:?}", fake.calls());
}

/// REQ-PKG-0080
#[test]
fn a_registry_without_a_service_cannot_be_published_to_directly() {
    let fake = Fake::new();
    fake.package();
    fake.answer("GET", &format!("{REGISTRY}/config.json"), 200, &config(false));
    let output = publish(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(
        message.contains("cannot be published to directly") && message.contains("--out"),
        "{message}"
    );
}

/// REQ-CLI-0023, REQ-CLI-0019
#[test]
fn offline_refuses_to_send_and_still_works_with_out() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    let refused = publish(&fake, &["--offline"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(stderr(&refused).contains("needs the network"), "{}", stderr(&refused));
    assert!(fake.calls().is_empty(), "nothing was asked: {:?}", fake.calls());
    let local = fake.world.publish(&["--offline"]);
    assert!(local.status.success(), "{}", stderr(&local));
    assert!(fake.calls().is_empty());
}

/// REQ-CLI-0020
#[test]
fn no_wait_given_twice_is_refused_before_anything_is_asked() {
    let fake = Fake::new();
    fake.package();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    let output = publish(&fake, &["--no-wait", "--no-wait"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("duplicate `--no-wait` option"), "{}", stderr(&output));
    assert!(fake.calls().is_empty(), "nothing was asked: {:?}", fake.calls());
}

/// REQ-CLI-0020, REQ-CLI-0019
#[test]
fn no_wait_with_out_is_refused_because_out_sends_nothing() {
    let fake = Fake::new();
    fake.package();
    let out = fake.world.root.join("out");
    let output = publish(&fake, &["--no-wait", "--out", out.to_str().expect("path")]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("`--no-wait` has no meaning with `--out`"),
        "{}",
        stderr(&output)
    );
    assert!(!out.exists());
}

/// REQ-CLI-0022, REQ-CLI-0021
#[test]
fn a_registry_named_in_the_manifest_is_its_base_url_and_an_unknown_name_is_refused() {
    let fake = Fake::new();
    fake.world.write("pkg/Actus.toml", &format!("[registries]\nmain = \"{REGISTRY}\"\n"));
    fake.sign_in("2099-01-01T00:00:00.000Z");
    fake.answer("DELETE", &format!("{SERVICE}/v1/sessions"), 204, "");
    let named = fake.run(&["logout", "--registry", "main"]);
    assert!(named.status.success(), "{}", stderr(&named));
    assert_eq!(stdout(&named), "signed out of https://registry.test\n");
    let unknown = fake.run(&["logout", "--registry", "other"]);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("`--registry other` is neither"), "{}", stderr(&unknown));
}
