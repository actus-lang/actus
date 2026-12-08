//! The `https://` transport: the arguments of `curl` and the reading of its
//! outcome, without any network.

use std::ffi::OsString;
use std::path::Path;

use super::https::{HttpsTransport, curl_arguments, interpret_outcome};
use super::reader::RegistryReader;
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

fn archive_directory(label: &str) -> std::path::PathBuf {
    let directory =
        std::env::temp_dir().join(format!("actus-archive-route-{label}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("directory");
    directory
}

fn missing_curl() -> Box<dyn RegistryTransport> {
    Box::new(HttpsTransport::with_program("actus-test-program-that-does-not-exist"))
}

/// REQ-PKG-0079, BUG-0198
#[test]
fn an_https_archive_of_a_file_registry_is_read_through_curl() {
    let reader = RegistryReader::open_with_https_archives("file:///registry", missing_curl())
        .expect("opens");
    let error = reader
        .download("https://packages.example.com/archives/work/wire/1.0.0.tar")
        .expect_err("curl does not exist");
    let text = error.to_string();
    assert!(text.contains("curl is needed to read the registry over https"), "{text}");
    assert!(!text.contains("not a file URL"), "{text}");
}

/// REQ-PKG-0079
#[test]
fn a_file_archive_of_a_file_registry_is_read_from_the_file_system() {
    let directory = archive_directory("file-file");
    std::fs::write(directory.join("a.tar"), b"bytes").expect("write");
    let reader = RegistryReader::open_with_https_archives("file:///registry", missing_curl())
        .expect("opens");
    let url = format!("file://{}", directory.join("a.tar").display());
    assert_eq!(reader.download(&url).expect("read"), b"bytes");
    std::fs::remove_dir_all(directory).expect("cleanup");
}

/// REQ-PKG-0079
#[test]
fn a_file_archive_of_an_https_registry_is_read_from_the_file_system() {
    let directory = archive_directory("https-file");
    std::fs::write(directory.join("a.tar"), b"bytes").expect("write");
    let reader =
        RegistryReader::open_with_https_archives("https://registry.example.com", missing_curl())
            .expect("opens");
    let url = format!("file://{}", directory.join("a.tar").display());
    assert_eq!(reader.download(&url).expect("read"), b"bytes");
    std::fs::remove_dir_all(directory).expect("cleanup");
}

/// REQ-PKG-0079
#[test]
fn an_archive_url_of_another_scheme_is_refused() {
    let reader = RegistryReader::open_with_https_archives("file:///registry", missing_curl())
        .expect("opens");
    let error = reader.download("http://packages.example.com/a.tar").expect_err("refused");
    assert!(error.to_string().contains("starts with `https://` or `file://`"), "{error}");
}

/// REQ-PKG-0080, REQ-PKG-0015
#[test]
fn the_service_of_a_registry_is_an_optional_https_base_url() {
    use super::config::RegistryConfig;
    let parse = |text: &str| RegistryConfig::parse("https://r.test/config.json", text.as_bytes());
    let dl = "\"dl\":\"https://r.test/{owner}/{name}/{version}.tar\"";
    assert_eq!(parse(&format!("{{{dl}}}")).expect("no service").service(), None);
    let with =
        parse(&format!("{{{dl},\"compiler\":\"0.5.1\",\"service\":\"https://service.test/\"}}"));
    assert_eq!(with.expect("service").service(), Some("https://service.test"));
    for bad in ["http://service.test", "file:///x", "https://", "service.test"] {
        let error = parse(&format!("{{{dl},\"service\":\"{bad}\"}}")).expect_err(bad);
        assert!(error.to_string().contains("`service`"), "{error}");
    }
}

/// REQ-PKG-0083, REQ-PKG-0015
#[test]
fn an_index_line_is_valid_with_or_without_a_description() {
    use super::index_entry::IndexEntry;
    let checksum = format!("sha256:{}", "a".repeat(64));
    let line = |description: &str| {
        format!(
            "{{\"compiler\":\"0.6.1\",{description}\"name\":\"work/wire\",\"runtime\":\"core\",\"sha256\":\"{checksum}\",\"version\":\"1.0.0\"}}"
        )
    };
    assert!(IndexEntry::parse(&line("")).is_ok());
    let entry = IndexEntry::parse(&line("\"description\":\"Frames a wire.\",")).expect("accepted");
    assert_eq!(entry.package.to_string(), "work/wire");
}
