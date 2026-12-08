use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use super::credentials::{CredentialStore, StoredSession, has_expired};
use super::github_device::{DeviceCode, wait_for_github_token};
use super::http::{
    HttpMethod, HttpRequest, HttpResponse, RequestFiles, ServiceHttp, curl_arguments,
};
use super::publication::{
    Accepted, Outcome, STATUS_INTERVAL, STATUS_LIMIT, submit_publication, wait_for_outcome,
};
use super::session::{create_session, revoke_session};
use super::yank::{YANK_REASON_LIMIT, submit_yank};

type Seen = (HttpMethod, String, Vec<(String, String)>, Option<String>);

/// Answers requests from a queue and remembers what it was asked.
struct Fake {
    answers: RefCell<VecDeque<Result<HttpResponse, String>>>,
    seen: RefCell<Vec<Seen>>,
}

impl Fake {
    fn new(answers: Vec<Result<HttpResponse, String>>) -> Self {
        Self { answers: RefCell::new(answers.into()), seen: RefCell::new(Vec::new()) }
    }
}

impl ServiceHttp for Fake {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        self.seen.borrow_mut().push((
            request.method,
            request.url.clone(),
            request.headers.clone(),
            request.body.as_ref().map(|body| String::from_utf8_lossy(body).into_owned()),
        ));
        self.answers.borrow_mut().pop_front().unwrap_or_else(|| Err("no answer left".to_owned()))
    }
}

fn answer(status: u16, body: &str) -> Result<HttpResponse, String> {
    Ok(HttpResponse { status, body: body.as_bytes().to_vec() })
}

fn session() -> StoredSession {
    StoredSession {
        token: "actus_SECRET".to_owned(),
        login: "magradze".to_owned(),
        account_id: 42,
        expires_at: "2099-01-01T00:00:00.000Z".to_owned(),
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    let path =
        std::env::temp_dir().join(format!("actus-service-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("scratch directory");
    path
}

/// REQ-PKG-0080
#[test]
fn a_secret_goes_to_curl_in_private_files_and_never_on_the_command_line() {
    let request = HttpRequest::new(HttpMethod::Post, "https://service.test/v1/sessions")
        .header("Authorization", "Bearer actus_SECRET")
        .body(b"{\"github_token\":\"gho_SECRET\"}".to_vec());
    let files = RequestFiles::create(&request).expect("files");
    let arguments: Vec<String> = curl_arguments(&request, &files)
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    assert!(arguments.iter().all(|argument| !argument.contains("SECRET")), "{arguments:?}");
    let header_file =
        arguments.iter().find_map(|argument| argument.strip_prefix('@')).expect("@headers");
    assert_eq!(
        std::fs::read_to_string(header_file).expect("headers"),
        "Authorization: Bearer actus_SECRET\n"
    );
    let body_position =
        arguments.iter().position(|argument| argument == "--data-binary").expect("body");
    let body_file = arguments[body_position + 1].strip_prefix('@').expect("@body");
    assert!(std::fs::read_to_string(body_file).expect("body").contains("gho_SECRET"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [header_file, body_file] {
            let mode = std::fs::metadata(path).expect("metadata").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{path}");
        }
    }
    assert!(arguments.windows(2).any(|pair| pair == ["--proto", "=https"]));
    drop(files);
    assert!(
        !std::path::Path::new(header_file).exists() && !std::path::Path::new(body_file).exists()
    );
}

/// REQ-PKG-0081
#[test]
fn a_stored_sign_in_is_read_back_by_registry_and_removed() {
    let directory = scratch("credentials");
    let store = CredentialStore::at(directory.join("home/credentials.toml"));
    assert_eq!(store.get("https://registry.test").expect("empty"), None);
    store.put("https://registry.test/", &session()).expect("put");
    assert_eq!(store.get("https://registry.test").expect("get"), Some(session()));
    assert_eq!(store.get("https://other.test").expect("other"), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(store.path()).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(store.remove("https://registry.test").expect("remove"));
    assert!(!store.remove("https://registry.test").expect("again"));
    assert_eq!(store.get("https://registry.test").expect("gone"), None);
    assert!(!format!("{:?}", session()).contains("SECRET"), "the token is not printed");
    let _ = std::fs::remove_dir_all(directory);
}

/// REQ-CLI-0018
#[test]
fn a_sign_in_that_has_expired_or_cannot_be_read_counts_as_expired() {
    // 2030-01-01T00:00:00Z is 1893456000.
    assert!(!has_expired("2030-01-01T00:00:00.000Z", 1_893_455_999));
    assert!(has_expired("2030-01-01T00:00:00.000Z", 1_893_456_000));
    assert!(has_expired("2030-01-01T00:00:00Z", 1_893_456_001));
    assert!(has_expired("tomorrow", 0));
}

fn code(interval: u64, expires_in: u64) -> DeviceCode {
    DeviceCode {
        device_code: "DC".to_owned(),
        user_code: "ABCD-1234".to_owned(),
        verification_uri: "https://github.com/login/device".to_owned(),
        expires_in,
        interval,
    }
}

/// REQ-CLI-0021
#[test]
fn the_device_flow_waits_asks_again_and_slows_down_by_five_seconds() {
    let http = Fake::new(vec![
        answer(200, "{\"error\":\"authorization_pending\"}"),
        answer(200, "{\"error\":\"slow_down\"}"),
        answer(200, "{\"access_token\":\"gho_SECRET\"}"),
    ]);
    let mut pauses = Vec::new();
    let token =
        wait_for_github_token(&http, "Iv1.id", &code(5, 900), &mut |time| pauses.push(time));
    assert_eq!(token.as_deref(), Ok("gho_SECRET"));
    assert_eq!(pauses, [5, 5, 10].map(Duration::from_secs));
    let seen = http.seen.borrow();
    let body = seen[0].3.as_deref().expect("form body");
    assert_eq!(
        body,
        "client_id=Iv1.id&device_code=DC&grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
    );
    assert!(seen[0].2.iter().any(|(name, value)| name == "Accept" && value == "application/json"));
}

/// REQ-CLI-0021
#[test]
fn the_device_flow_stops_on_denial_expiry_and_when_the_code_runs_out() {
    for (reply, wanted) in [
        ("{\"error\":\"access_denied\"}", "was denied in the browser"),
        ("{\"error\":\"expired_token\"}", "expired"),
    ] {
        let http = Fake::new(vec![answer(200, reply)]);
        let error =
            wait_for_github_token(&http, "id", &code(5, 900), &mut |_| {}).expect_err("stops");
        assert!(error.contains(wanted), "{error}");
    }
    let pending = (0..10).map(|_| answer(200, "{\"error\":\"authorization_pending\"}")).collect();
    let http = Fake::new(pending);
    let error = wait_for_github_token(&http, "id", &code(5, 20), &mut |_| {}).expect_err("bounded");
    assert!(error.contains("expired"), "{error}");
    assert_eq!(http.seen.borrow().len(), 4, "20 seconds at 5 seconds is four asks");
}

/// REQ-CLI-0021, REQ-CLI-0022
#[test]
fn a_session_is_created_from_the_github_token_and_revoked_with_the_registry_token() {
    let http = Fake::new(vec![
        answer(
            201,
            "{\"token\":\"actus_SECRET\",\"account\":{\"id\":42,\"login\":\"magradze\"},\"expires_at\":\"2099-01-01T00:00:00.000Z\"}",
        ),
        answer(204, ""),
        answer(
            401,
            "{\"error\":{\"code\":\"INVALID_TOKEN\",\"message\":\"the token is not known\"}}",
        ),
    ]);
    let created = create_session(&http, "https://service.test", "gho_SECRET").expect("session");
    assert_eq!(created, session());
    assert_eq!(revoke_session(&http, "https://service.test", "actus_SECRET"), Ok(()));
    let error = revoke_session(&http, "https://service.test", "actus_SECRET").expect_err("refused");
    assert_eq!(error, "INVALID_TOKEN: the token is not known");
    let seen = http.seen.borrow();
    assert_eq!(seen[0].1, "https://service.test/v1/sessions");
    assert_eq!(seen[0].3.as_deref(), Some("{\"github_token\":\"gho_SECRET\"}"));
    assert_eq!(seen[1].0, HttpMethod::Delete);
    assert!(seen[1].2.contains(&("Authorization".to_owned(), "Bearer actus_SECRET".to_owned())));
}

/// REQ-CLI-0018, REQ-PKG-0080
#[test]
fn a_publication_is_sent_as_json_with_the_token_and_a_refusal_names_code_and_message() {
    let http = Fake::new(vec![
        answer(202, "{\"id\":7,\"url\":\"https://github.com/o/r/pull/7\"}"),
        answer(409, "{\"error\":{\"code\":\"VERSION_EXISTS\",\"message\":\"already published\"}}"),
    ]);
    let accepted = submit_publication(
        &http,
        "https://service.test",
        "actus_SECRET",
        "{\"line\":1}",
        "{\"p\":2}\n",
    );
    assert_eq!(accepted, Ok(Accepted { id: 7, url: "https://github.com/o/r/pull/7".to_owned() }));
    let error = submit_publication(&http, "https://service.test", "actus_SECRET", "x", "y\n")
        .expect_err("409");
    assert_eq!(error, "VERSION_EXISTS: already published");
    let seen = http.seen.borrow();
    assert_eq!(seen[0].1, "https://service.test/v1/publications");
    let body: serde_json::Value =
        serde_json::from_str(seen[0].3.as_deref().expect("body")).expect("JSON");
    assert_eq!(
        body,
        serde_json::json!({"index_line": "{\"line\":1}", "provenance": "{\"p\":2}\n"})
    );
}

fn accepted() -> Accepted {
    Accepted { id: 7, url: "https://github.com/o/r/pull/7".to_owned() }
}

/// REQ-CLI-0020
#[test]
fn the_wait_asks_until_the_publication_is_published_or_refused() {
    let http = Fake::new(vec![
        answer(
            200,
            "{\"state\":\"checking\",\"url\":\"https://github.com/o/r/pull/7\",\"findings\":[]}",
        ),
        answer(
            200,
            "{\"state\":\"publishing\",\"url\":\"https://github.com/o/r/pull/7\",\"findings\":[]}",
        ),
        answer(
            200,
            "{\"state\":\"published\",\"url\":\"https://packages.test/o/n/1.0.0.tar\",\"findings\":[]}",
        ),
    ]);
    let mut pauses = 0;
    let outcome =
        wait_for_outcome(&http, "https://service.test", &accepted(), STATUS_LIMIT, &mut |time| {
            assert_eq!(time, STATUS_INTERVAL);
            pauses += 1;
        });
    assert_eq!(
        outcome,
        Ok(Outcome::Published { url: "https://packages.test/o/n/1.0.0.tar".to_owned() })
    );
    assert_eq!(pauses, 2, "the first ask is made at once");
    assert_eq!(http.seen.borrow()[0].1, "https://service.test/v1/publications/7");
    let refused = Fake::new(vec![answer(
        200,
        "{\"state\":\"refused\",\"url\":\"u\",\"findings\":[{\"code\":\"E1\",\"message\":\"bad\"}]}",
    )]);
    let outcome =
        wait_for_outcome(&refused, "https://service.test", &accepted(), STATUS_LIMIT, &mut |_| {});
    let Ok(Outcome::Refused { findings }) = outcome else { panic!("{outcome:?}") };
    assert_eq!((findings[0].code.as_str(), findings[0].message.as_str()), ("E1", "bad"));
}

/// REQ-CLI-0020
#[test]
fn the_wait_is_bounded_and_reports_the_pull_request_when_the_time_is_up() {
    let answers = (0..400)
        .map(|_| {
            answer(
                200,
                "{\"state\":\"merging\",\"url\":\"https://github.com/o/r/pull/7\",\"findings\":[]}",
            )
        })
        .collect();
    let http = Fake::new(answers);
    let mut waited = Duration::ZERO;
    let outcome =
        wait_for_outcome(&http, "https://service.test", &accepted(), STATUS_LIMIT, &mut |time| {
            waited += time
        });
    assert_eq!(
        outcome,
        Ok(Outcome::StillRunning {
            url: "https://github.com/o/r/pull/7".to_owned(),
            state: "merging".to_owned()
        })
    );
    assert_eq!(waited, STATUS_LIMIT);
}

/// REQ-CLI-0020
#[test]
fn the_wait_gives_up_after_five_failed_asks_in_a_row() {
    let http = Fake::new((0..10).map(|_| Err("no network".to_owned())).collect());
    let error =
        wait_for_outcome(&http, "https://service.test", &accepted(), STATUS_LIMIT, &mut |_| {})
            .expect_err("gives up");
    assert!(error.contains("https://github.com/o/r/pull/7"), "{error}");
    assert_eq!(http.seen.borrow().len(), 5);
}

/// REQ-CLI-0029
#[test]
fn a_yank_posts_the_package_the_version_and_the_flag_with_the_token_in_a_header() {
    let http = Fake::new(vec![answer(202, "{\"id\":9,\"url\":\"https://github.com/o/r/pull/9\"}")]);
    let accepted = submit_yank(
        &http,
        "https://service.test",
        "actus_SECRET",
        "work/wire",
        "1.0.0",
        true,
        Some("a bug"),
    )
    .expect("accepted");
    assert_eq!(accepted.id, 9);
    let seen = http.seen.borrow();
    let (method, url, headers, body) = &seen[0];
    assert_eq!((*method, url.as_str()), (HttpMethod::Post, "https://service.test/v1/yanks"));
    assert!(headers.contains(&("Authorization".to_owned(), "Bearer actus_SECRET".to_owned())));
    let body: serde_json::Value =
        serde_json::from_str(body.as_deref().expect("a body")).expect("JSON");
    assert_eq!(
        body,
        serde_json::json!({"name":"work/wire","version":"1.0.0","yanked":true,"reason":"a bug"})
    );
}

/// REQ-CLI-0029
#[test]
fn an_undo_without_a_reason_sends_false_and_no_reason_key() {
    let http = Fake::new(vec![answer(202, "{\"id\":9,\"url\":\"u\"}")]);
    submit_yank(&http, "https://service.test", "t", "work/wire", "1.0.0", false, None)
        .expect("accepted");
    let seen = http.seen.borrow();
    let body: serde_json::Value =
        serde_json::from_str(seen[0].3.as_deref().expect("a body")).expect("JSON");
    assert_eq!(body, serde_json::json!({"name":"work/wire","version":"1.0.0","yanked":false}));
}

/// REQ-CLI-0029
#[test]
fn an_empty_or_too_long_reason_is_refused_before_anything_is_sent() {
    let http = Fake::new(Vec::new());
    let too_long = "x".repeat(YANK_REASON_LIMIT + 1);
    for reason in ["", "  ", too_long.as_str()] {
        let error = submit_yank(
            &http,
            "https://service.test",
            "t",
            "work/wire",
            "1.0.0",
            true,
            Some(reason),
        )
        .expect_err("refused");
        assert!(error.contains("--reason"), "{error}");
    }
    assert!(http.seen.borrow().is_empty());
    let longest = "x".repeat(YANK_REASON_LIMIT);
    let http = Fake::new(vec![answer(202, "{\"id\":1,\"url\":\"u\"}")]);
    submit_yank(&http, "https://service.test", "t", "work/wire", "1.0.0", true, Some(&longest))
        .expect("500 characters are allowed");
}

/// REQ-CLI-0029, REQ-CLI-0018
#[test]
fn a_service_error_of_a_yank_carries_its_code_and_message() {
    let http = Fake::new(vec![answer(
        403,
        "{\"error\":{\"code\":\"NOT_OWNER\",\"message\":\"not your package\"}}",
    )]);
    let error = submit_yank(&http, "https://service.test", "t", "work/wire", "1.0.0", true, None)
        .expect_err("refused");
    assert_eq!(error, "NOT_OWNER: not your package");
}
