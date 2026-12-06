//! The `https://` transport: the arguments of `curl` and the reading of its
//! outcome, without any network.

use std::ffi::OsString;
use std::path::Path;

use super::https::{HttpsTransport, curl_arguments, interpret_outcome};
use super::transport::{FetchError, RegistryTransport};

fn strings(arguments: &[OsString]) -> Vec<String> {
    arguments.iter().map(|argument| argument.to_string_lossy().into_owned()).collect()
}

/// REQ-PKG-0018
#[test]
fn curl_is_run_with_https_only_and_the_url_last() {
    let arguments = strings(&curl_arguments(
        "https://packages.example.com/index/work/wire",
        Path::new("/tmp/answer"),
    ));
    let joined = arguments.join(" ");
    for expected in [
        "--proto =https",
        "--proto-redir =https",
        "--tlsv1.2",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-filesize 16777216",
        "--connect-timeout 10",
        "--max-time 60",
        "--write-out %{http_code}",
        "--output /tmp/answer",
    ] {
        assert!(joined.contains(expected), "missing `{expected}` in `{joined}`");
    }
    assert_eq!(
        arguments.last().map(String::as_str),
        Some("https://packages.example.com/index/work/wire")
    );
}

/// REQ-PKG-0018
#[test]
fn a_url_with_spaces_or_quotes_stays_one_argument() {
    let url = "https://x.example.com/a b;c'd\"e$f";
    let arguments = strings(&curl_arguments(url, Path::new("/tmp/answer")));
    assert_eq!(arguments.iter().filter(|argument| argument.as_str() == url).count(), 1);
}

/// REQ-PKG-0018
#[test]
fn an_http_error_of_404_or_410_is_a_missing_file() {
    for status in ["404", "410", " 404\n"] {
        assert_eq!(
            interpret_outcome(Some(22), status, "curl: (22) The requested URL returned error: 404"),
            Err(FetchError::NotFound)
        );
    }
}

/// REQ-PKG-0018
#[test]
fn any_other_end_is_a_failure_with_what_curl_said() {
    assert_eq!(interpret_outcome(Some(0), "200", ""), Ok(()));
    let server_error = interpret_outcome(Some(22), "503", "curl: (22) returned error: 503");
    assert_eq!(server_error, Err(FetchError::Failed("curl: (22) returned error: 503".to_owned())));
    let no_host = interpret_outcome(Some(6), "000", "curl: (6) Could not resolve host: x\n");
    assert_eq!(no_host, Err(FetchError::Failed("curl: (6) Could not resolve host: x".to_owned())));
    let silent = interpret_outcome(Some(63), "", "");
    assert_eq!(silent, Err(FetchError::Failed("curl exited with status 63".to_owned())));
    let killed = interpret_outcome(None, "", "");
    assert_eq!(killed, Err(FetchError::Failed("curl was stopped".to_owned())));
}

/// REQ-PKG-0018
#[test]
fn a_url_that_is_not_https_is_refused_before_curl_runs() {
    let transport = HttpsTransport::with_program("actus-test-program-that-does-not-exist");
    for url in ["http://127.0.0.1:9/config.json", "file:///etc/passwd", "ftp://x/y", "--help"] {
        let Err(FetchError::Failed(reason)) = transport.fetch(url) else {
            panic!("`{url}` must be refused");
        };
        assert!(reason.contains("is not an `https://` URL"), "{reason}");
    }
}

/// REQ-PKG-0018
#[test]
fn a_missing_curl_says_that_curl_is_needed() {
    let transport = HttpsTransport::with_program("actus-test-program-that-does-not-exist");
    let Err(FetchError::Failed(reason)) =
        transport.fetch("https://packages.example.com/config.json")
    else {
        panic!("a program that does not exist cannot run");
    };
    assert!(reason.contains("curl is needed to read the registry over https"), "{reason}");
    assert!(reason.contains("actus-test-program-that-does-not-exist"), "{reason}");
}
