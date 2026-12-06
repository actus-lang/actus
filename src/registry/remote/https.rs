use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::transport::{FetchError, MAXIMUM_FILE_BYTES, RegistryTransport};

/// The program that reads `https://` URLs, found on `PATH` on every platform
/// (`curl.exe` on Windows).
const CURL_PROGRAM: &str = "curl";
const CONNECT_TIMEOUT_SECONDS: u32 = 10;
const TOTAL_TIMEOUT_SECONDS: u32 = 60;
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
        let output_file = TemporaryFile::new();
        let output = Command::new(&self.program)
            .args(curl_arguments(url, &output_file.path))
            .stdin(Stdio::null())
            .output()
            .map_err(|error| {
                FetchError::Failed(format!(
                    "curl is needed to read the registry over https, and `{}` could not be started: {error}",
                    self.program.to_string_lossy()
                ))
            })?;
        interpret_outcome(
            output.status.code(),
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
        )?;
        read_downloaded(&output_file.path)
    }
}

/// The arguments of one `curl` run, one element per argument (no shell reads
/// them): https only, also after a redirect, TLS 1.2 or later, an HTTP error is
/// a failure, the answer is written to `output_file`, and the HTTP status is
/// printed on standard output.
///
/// REQ-PKG-0018
pub(super) fn curl_arguments(url: &str, output_file: &Path) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = [
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--tlsv1.2",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-filesize",
        &MAXIMUM_FILE_BYTES.to_string(),
        "--connect-timeout",
        &CONNECT_TIMEOUT_SECONDS.to_string(),
        "--max-time",
        &TOTAL_TIMEOUT_SECONDS.to_string(),
        "--write-out",
        "%{http_code}",
        "--output",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    arguments.push(output_file.as_os_str().to_owned());
    arguments.push(OsString::from(url));
    arguments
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

fn read_downloaded(path: &Path) -> Result<Vec<u8>, FetchError> {
    let file = fs::File::open(path).map_err(|error| FetchError::Failed(error.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAXIMUM_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| FetchError::Failed(error.to_string()))?;
    if bytes.len() as u64 > MAXIMUM_FILE_BYTES {
        return Err(FetchError::Failed(format!("larger than {MAXIMUM_FILE_BYTES} bytes")));
    }
    Ok(bytes)
}

/// A file name in the temporary directory, removed when dropped. `curl`
/// creates the file; it is never opened by a name another process chose.
struct TemporaryFile {
    path: PathBuf,
}

impl TemporaryFile {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "actus-registry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Self { path: std::env::temp_dir().join(name) }
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
