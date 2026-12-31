use std::ffi::OsString;

use super::transport::{FetchError, MAXIMUM_FILE_BYTES, RegistryTransport};
use crate::packages::registry::curl::{CURL_PROGRAM, CurlInput, RunFault, run_curl};

/// The exit status of `curl --fail` when the server answers with an error.
const CURL_HTTP_ERROR_STATUS: i32 = 22;

/// Reads `https://` URLs by running the system `curl`. The compiler holds no
/// TLS library: `curl` is already needed to install the toolchain, and the
/// integrity of what is read comes from the `sha256` of the index and the
/// lockfile, not from the transport. This is the only code of the compiler
/// that reads a registry over the network, and it never fetches a URL that
/// does not start with `https://`.
///
/// REQ-PKG-0018
#[derive(Clone, Debug)]
pub struct HttpsTransport {
    program: OsString,
}

impl HttpsTransport {
    pub fn new() -> Self {
        Self { program: OsString::from(CURL_PROGRAM) }
    }

    #[cfg(test)]
    pub(super) fn with_program(program: &str) -> Self {
        Self { program: OsString::from(program) }
    }
}

impl Default for HttpsTransport {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryTransport for HttpsTransport {
    /// REQ-PKG-0018
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        if !url.starts_with("https://") {
            return Err(FetchError::Failed(format!("`{url}` is not an `https://` URL")));
        }
        let request = CurlInput::new(url).map_err(FetchError::Failed)?;
        let limit = MAXIMUM_FILE_BYTES.to_string();
        let answer =
            run_curl(&self.program, &fetch_arguments(&limit), &request, MAXIMUM_FILE_BYTES)
                .map_err(|fault| {
                    FetchError::Failed(match fault {
                        RunFault::NotStarted(reason) => {
                            format!("curl is needed to read the registry over https, and {reason}")
                        }
                        RunFault::TooLarge(reason) => reason,
                    })
                })?;
        interpret_outcome(answer.exit_status, &answer.http_status, &answer.standard_error)?;
        Ok(answer.body)
    }
}

/// What a fetch adds to the arguments of every run: https also after a redirect, which it
/// follows, an HTTP error is a failure, and no more than `limit` bytes are asked for.
///
/// REQ-PKG-0018
pub(super) fn fetch_arguments(limit: &str) -> [&str; 6] {
    ["--proto-redir", "=https", "--fail", "--location", "--max-filesize", limit]
}

/// Maps the end of a `curl` run to a result: a run that exits 0 succeeded; one
/// that exits 22 with HTTP status 404 or 410 means the registry does not serve
/// the file; every other end is a failure with what `curl` said.
///
/// REQ-PKG-0018
pub(super) fn interpret_outcome(
    exit_status: Option<i32>,
    http_status: &str,
    standard_error: &str,
) -> Result<(), FetchError> {
    match exit_status {
        Some(0) => Ok(()),
        Some(CURL_HTTP_ERROR_STATUS) if matches!(http_status.trim(), "404" | "410") => {
            Err(FetchError::NotFound)
        }
        Some(status) => Err(FetchError::Failed(failure_text(
            standard_error,
            &format!("curl exited with status {status}"),
        ))),
        None => Err(FetchError::Failed(failure_text(standard_error, "curl was stopped"))),
    }
}

fn failure_text(standard_error: &str, fallback: &str) -> String {
    let text = standard_error.trim();
    if text.is_empty() { fallback.to_owned() } else { text.to_owned() }
}
