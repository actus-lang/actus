//! ADR-0145 rule Y1: `actus yank` sends the request to the service of a
//! registry and waits for the outcome. No test touches the network: the test
//! writes a script named `curl` into a directory that it puts first on `PATH`
//! of the child process, as `registry_publish_service.rs` does. The script
//! answers by method and URL from files of the test and logs every call, with
//! the contents of the header and body files that `curl` was given, so a test
//! can see that no token is on the command line.
#![cfg(unix)]

#[path = "support/file_url.rs"]
mod file_url;
#[path = "support/publish_world.rs"]
mod publish_world;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

use publish_world::{World, stderr, stdout};

const REGISTRY: &str = "https://registry.test";
const SERVICE: &str = "https://service.test";
const TARGET: &str = "work/wire@1.0.0";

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

fn yank(fake: &Fake, extra: &[&str]) -> Output {
    let mut arguments = vec!["yank", TARGET, "--registry", REGISTRY];
    arguments.extend_from_slice(extra);
    fake.run(&arguments)
}

fn accept_yank(fake: &Fake) {
    fake.answer(
        "POST",
        &format!("{SERVICE}/v1/yanks"),
        202,
        "{\"id\":7,\"url\":\"https://github.com/actus-lang/registry-index/pull/7\"}",
    );
}

fn status(state: &str, findings: &str) -> String {
    format!(
        "{{\"state\":\"{state}\",\"url\":\"https://github.com/actus-lang/registry-index/pull/7\",\"findings\":{findings}}}"
    )
}

fn signed_in() -> Fake {
    let fake = Fake::new();
    fake.sign_in("2099-01-01T00:00:00.000Z");
    fake
}

/// The JSON body that the compiler posted to `/v1/yanks`.
fn posted_body(fake: &Fake) -> serde_json::Value {
    let posted = fake
        .log()
        .lines()
        .find_map(|line| line.strip_prefix("BODY ").map(str::to_owned))
        .expect("the posted body");
    serde_json::from_str(&posted).expect("JSON")
}

/// REQ-CLI-0029
#[test]
fn a_yank_is_posted_and_waited_for_until_the_pull_request_is_merged() {
    let fake = signed_in();
    accept_yank(&fake);
    fake.answer("GET", &format!("{SERVICE}/v1/publications/7"), 200, &status("published", "[]"));
    let output = yank(&fake, &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "accepted yank of work/wire 1.0.0: publication 7, https://github.com/actus-lang/registry-index/pull/7\nyanked work/wire 1.0.0\n"
    );
    assert_eq!(
        posted_body(&fake),
        serde_json::json!({"name":"work/wire","version":"1.0.0","yanked":true})
    );
    assert!(fake.log().contains("HEADER Authorization: Bearer actus_TOKEN"), "{}", fake.log());
    assert!(!fake.calls().join("\n").contains("actus_TOKEN"), "no token on the command line");
}

/// REQ-CLI-0029
#[test]
fn undo_posts_false_and_reports_unyanked() {
    let fake = signed_in();
    accept_yank(&fake);
    fake.answer("GET", &format!("{SERVICE}/v1/publications/7"), 200, &status("published", "[]"));
    let output = yank(&fake, &["--undo"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.starts_with("accepted undo of work/wire 1.0.0: publication 7"), "{text}");
    assert!(text.ends_with("unyanked work/wire 1.0.0\n"), "{text}");
    assert_eq!(posted_body(&fake)["yanked"], false);
}

/// REQ-CLI-0029
#[test]
fn no_wait_returns_when_the_service_accepted_the_yank() {
    let fake = signed_in();
    accept_yank(&fake);
    let output = yank(&fake, &["--no-wait"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("publication 7"), "{}", stdout(&output));
    assert!(
        !fake.calls().iter().any(|call| call.contains("/v1/publications/")),
        "no status was asked"
    );
}

/// REQ-CLI-0029
#[test]
fn a_reason_is_sent_in_the_body() {
    let fake = signed_in();
    accept_yank(&fake);
    let output = yank(&fake, &["--no-wait", "--reason", "leaks a file handle"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(posted_body(&fake)["reason"], "leaks a file handle");
}

/// REQ-CLI-0029
#[test]
fn an_empty_or_too_long_reason_is_refused_before_anything_is_asked() {
    let fake = signed_in();
    let too_long = "x".repeat(501);
    for reason in ["", too_long.as_str()] {
        let output = yank(&fake, &["--reason", reason]);
        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
        assert!(stderr(&output).contains("--reason"), "{}", stderr(&output));
    }
    assert!(fake.calls().is_empty(), "nothing was asked: {:?}", fake.calls());
    let longest = "x".repeat(500);
    accept_yank(&fake);
    let allowed = yank(&fake, &["--no-wait", "--reason", &longest]);
    assert!(allowed.status.success(), "{}", stderr(&allowed));
}

/// REQ-CLI-0029
#[test]
fn a_refused_yank_exits_one_and_lists_each_finding() {
    let fake = signed_in();
    accept_yank(&fake);
    let findings = "[{\"code\":\"NOT_A_PERSON\",\"message\":\"a person must yank\"},{\"code\":\"OTHER\",\"message\":\"second\"}]";
    fake.answer("GET", &format!("{SERVICE}/v1/publications/7"), 200, &status("refused", findings));
    let output = yank(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    let message = stderr(&output);
    assert!(message.contains("refused yank of work/wire 1.0.0"), "{message}");
    assert!(message.contains("  NOT_A_PERSON: a person must yank"), "{message}");
    assert!(message.contains("  OTHER: second"), "{message}");
}

/// REQ-CLI-0029
#[test]
fn a_failed_yank_exits_one_with_the_address() {
    let fake = signed_in();
    accept_yank(&fake);
    fake.answer("GET", &format!("{SERVICE}/v1/publications/7"), 200, &status("failed", "[]"));
    let output = yank(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("failed yank of work/wire 1.0.0"), "{}", stderr(&output));
    assert!(stderr(&output).contains("pull/7"), "{}", stderr(&output));
}

/// REQ-CLI-0029, REQ-CLI-0018
#[test]
fn the_error_of_the_service_is_reported_with_its_code_and_message() {
    let fake = signed_in();
    fake.answer(
        "POST",
        &format!("{SERVICE}/v1/yanks"),
        403,
        "{\"error\":{\"code\":\"NOT_OWNER\",\"message\":\"you do not own work/wire\"}}",
    );
    let output = yank(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("NOT_OWNER: you do not own work/wire"), "{}", stderr(&output));
    assert!(!fake.calls().join("\n").contains("actus_TOKEN"));
}

/// REQ-CLI-0029
#[test]
fn a_yank_without_a_valid_sign_in_asks_to_run_login_and_sends_nothing() {
    let fake = Fake::new();
    let missing = yank(&fake, &[]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("actus login"), "{}", stderr(&missing));
    fake.sign_in("2020-01-01T00:00:00.000Z");
    let expired = yank(&fake, &[]);
    assert_eq!(expired.status.code(), Some(1));
    assert!(stderr(&expired).contains("expired") && stderr(&expired).contains("actus login"));
    assert!(!fake.calls().iter().any(|call| call.contains(SERVICE)), "{:?}", fake.calls());
}

/// REQ-CLI-0029, REQ-CLI-0023
#[test]
fn offline_refuses_to_send() {
    let fake = signed_in();
    let output = yank(&fake, &["--offline"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("needs the network"), "{}", stderr(&output));
    assert!(fake.calls().is_empty(), "nothing was asked: {:?}", fake.calls());
}

/// REQ-CLI-0029
#[test]
fn a_registry_without_a_service_cannot_be_yanked_through_a_service() {
    let fake = signed_in();
    fake.answer("GET", &format!("{REGISTRY}/config.json"), 200, &config(false));
    let output = yank(&fake, &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("cannot be yanked through a service"), "{}", stderr(&output));
    assert!(!fake.calls().iter().any(|call| call.contains(SERVICE)), "{:?}", fake.calls());
}

/// REQ-CLI-0029
#[test]
fn usage_errors_exit_two_before_anything_is_asked() {
    let fake = signed_in();
    let cases: [&[&str]; 11] = [
        &["yank"],
        &["yank", "work/wire"],
        &["yank", "wire@1.0.0"],
        &["yank", "work/wire@1.0"],
        &["yank", "work/wire@latest"],
        &["yank", TARGET, "other/pkg@1.0.0"],
        &["yank", TARGET, "--no-wait", "--no-wait"],
        &["yank", TARGET, "--undo", "--undo"],
        &["yank", TARGET, "--reason"],
        &["yank", TARGET, "--reason", "a", "--reason", "b"],
        &["yank", TARGET, "--bogus"],
    ];
    for arguments in cases {
        let output = fake.run(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}: {}", stderr(&output));
    }
    let twice = fake.run(&["yank", TARGET, "--registry", REGISTRY, "--registry", REGISTRY]);
    assert_eq!(twice.status.code(), Some(2));
    assert!(fake.calls().is_empty(), "nothing was asked: {:?}", fake.calls());
}

/// REQ-CLI-0029
#[test]
fn a_registry_named_in_the_manifest_is_its_base_url() {
    let fake = signed_in();
    fake.world.write("pkg/Actus.toml", &format!("[registries]\nmain = \"{REGISTRY}\"\n"));
    accept_yank(&fake);
    let named = fake.run(&["yank", TARGET, "--registry", "main", "--no-wait"]);
    assert!(named.status.success(), "{}", stderr(&named));
    let unknown = fake.run(&["yank", TARGET, "--registry", "other"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(stderr(&unknown).contains("`--registry other` is neither"), "{}", stderr(&unknown));
}
