//! One run of the system `curl`: the request goes to its standard input and the answer comes on
//! its standard output, so nothing of either is on the command line or in a file.

use std::ffi::{OsStr, OsString};
use std::process::Command;

/// The program that sends the requests, found on `PATH` on every platform (`curl.exe` on
/// Windows).
pub(super) const CURL_PROGRAM: &str = "curl";
const CONNECT_TIMEOUT_SECONDS: u32 = 10;
const TOTAL_TIMEOUT_SECONDS: u32 = 60;
/// A line feed and the three digits of the HTTP status, which `curl` writes after the answer.
const STATUS_BYTES: u64 = 4;

/// The request of one run as `curl` reads it with `--config`: one option on a line.
///
/// REQ-PKG-0080
pub(super) struct CurlInput {
    lines: String,
}

impl CurlInput {
    pub(super) fn new(url: &str) -> Result<Self, String> {
        Self { lines: String::new() }.option("url", url)
    }

    /// Adds `name = "value"`. A value without an end of its own (a zero byte) is refused.
    pub(super) fn option(mut self, name: &str, value: &str) -> Result<Self, String> {
        if value.contains('\0') {
            return Err(format!("the `{name}` of a request holds a zero byte"));
        }
        self.lines.push_str(name);
        self.lines.push_str(" = \"");
        for character in value.chars() {
            match character {
                '\\' => self.lines.push_str("\\\\"),
                '"' => self.lines.push_str("\\\""),
                '\n' => self.lines.push_str("\\n"),
                '\r' => self.lines.push_str("\\r"),
                '\t' => self.lines.push_str("\\t"),
                other => self.lines.push(other),
            }
        }
        self.lines.push_str("\"\n");
        Ok(self)
    }

    /// Adds a header. A header that holds a control character would write a second one.
    pub(super) fn header(self, name: &str, value: &str) -> Result<Self, String> {
        let line = format!("{name}: {value}");
        if line.chars().any(char::is_control) {
            return Err(format!("the value of the header `{name}` holds a control character"));
        }
        self.option("header", &line)
    }

    pub(super) fn text(&self) -> &str {
        &self.lines
    }
}

/// How a run ended and what it wrote.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct CurlAnswer {
    pub(super) exit_status: Option<i32>,
    /// The HTTP status as `curl` wrote it; empty when there was no answer.
    pub(super) http_status: String,
    pub(super) body: Vec<u8>,
    pub(super) standard_error: String,
}

/// The arguments of one run, one element per argument (no shell reads them): https only, TLS 1.2
/// or later, the limits of time, the arguments of the caller, the HTTP status on a line of its
/// own after the answer, and the request from standard input.
///
/// REQ-PKG-0018, REQ-PKG-0080
pub(super) fn curl_arguments(more: &[&str]) -> Vec<OsString> {
    let connect = CONNECT_TIMEOUT_SECONDS.to_string();
    let total = TOTAL_TIMEOUT_SECONDS.to_string();
    let first = ["--proto", "=https", "--tlsv1.2", "--silent", "--show-error"];
    let limits = ["--connect-timeout", &connect, "--max-time", &total];
    let last = ["--write-out", "\\n%{http_code}", "--config", "-"];
    first.iter().chain(&limits).chain(more).chain(&last).map(OsString::from).collect()
}

/// Runs `program` with the arguments of [`curl_arguments`] and the request on its standard
/// input. An answer of more than `limit` bytes is an error, and nobody waits for its end.
///
/// REQ-PKG-0080
pub(super) fn run_curl(
    program: &OsStr,
    more: &[&str],
    request: &CurlInput,
    limit: u64,
) -> Result<CurlAnswer, RunFault> {
    let mut command = Command::new(program);
    command.args(curl_arguments(more));
    let most = limit + STATUS_BYTES;
    let output = crate::scratch::output_up_to(&mut command, request.text().as_bytes(), most + 1)
        .map_err(|error| {
            RunFault::NotStarted(format!(
                "`{}` could not be started: {error}",
                program.to_string_lossy()
            ))
        })?;
    if output.stdout.len() as u64 > most {
        return Err(RunFault::TooLarge(format!("larger than {limit} bytes")));
    }
    let (body, http_status) = split_status(output.stdout);
    Ok(CurlAnswer {
        exit_status: output.status.code(),
        http_status,
        body,
        standard_error: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

/// Why there is no answer to judge.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum RunFault {
    NotStarted(String),
    TooLarge(String),
}

/// The answer and the status behind its last line feed, which `curl` wrote.
fn split_status(mut written: Vec<u8>) -> (Vec<u8>, String) {
    let Some(end) = written.iter().rposition(|byte| *byte == b'\n') else {
        return (written, String::new());
    };
    let status = String::from_utf8_lossy(&written[end + 1..]).trim().to_owned();
    written.truncate(end);
    (written, status)
}
