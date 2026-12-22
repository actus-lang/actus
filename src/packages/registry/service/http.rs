use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The program that sends the requests, found on `PATH` on every platform
/// (`curl.exe` on Windows).
const CURL_PROGRAM: &str = "curl";
const CONNECT_TIMEOUT_SECONDS: u32 = 10;
const TOTAL_TIMEOUT_SECONDS: u32 = 60;
/// The most bytes of an answer that is read; the answers of the service and of
/// GitHub are a few hundred bytes of JSON.
const MAXIMUM_ANSWER_BYTES: u64 = 1024 * 1024;

/// The methods the service and GitHub are asked with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HttpMethod {
    Get,
    Post,
    Delete,
}

impl HttpMethod {
    fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Delete => "DELETE",
        }
    }
}

/// One request. The headers and the body may hold a token, so the type has no
/// `Debug` and the values are only passed to [`ServiceHttp::send`].
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    /// Header lines as `(name, value)`.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl HttpRequest {
    pub fn new(method: HttpMethod, url: &str) -> Self {
        Self { method, url: url.to_owned(), headers: Vec::new(), body: None }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = Some(body);
        self
    }
}

/// An answer: the HTTP status and the body, whatever the status is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Sends one request and returns the answer. An `Err` is a request that did
/// not get an answer (no `curl`, no network, a timeout); an answer with an
/// error status is an `Ok`.
///
/// REQ-PKG-0080
pub trait ServiceHttp {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

/// Sends requests by running the system `curl`.
///
/// REQ-PKG-0080
#[derive(Clone, Debug)]
pub struct CurlHttp {
    program: OsString,
}

impl CurlHttp {
    pub fn new() -> Self {
        Self { program: OsString::from(CURL_PROGRAM) }
    }
}

impl Default for CurlHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceHttp for CurlHttp {
    /// The headers go to `curl` in a file and the body in another, both
    /// readable by the user only and removed afterwards, so no token is on the
    /// command line or in the process list.
    ///
    /// REQ-PKG-0080
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        if !request.url.starts_with("https://") {
            return Err(format!("`{}` is not an `https://` URL", request.url));
        }
        let files = RequestFiles::create(request)?;
        let output = Command::new(&self.program)
            .args(curl_arguments(request, &files))
            .stdin(Stdio::null())
            .output()
            .map_err(|error| {
                format!(
                    "curl is needed to reach the registry service, and `{}` could not be started: {error}",
                    self.program.to_string_lossy()
                )
            })?;
        if output.status.code() != Some(0) {
            let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if reason.is_empty() {
                "curl did not finish the request".to_owned()
            } else {
                reason
            });
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let status = text
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("curl printed `{}` instead of an HTTP status", text.trim()))?;
        Ok(HttpResponse { status, body: files.read_answer()? })
    }
}

/// The arguments of one `curl` run, one element per argument (no shell reads
/// them): https only and no redirect (a redirect would carry the request to
/// another host), TLS 1.2 or later, the headers from `@<file>`, the body from
/// `@<file>`, the answer written to a file and the status printed.
///
/// REQ-PKG-0080
pub(super) fn curl_arguments(request: &HttpRequest, files: &RequestFiles) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = [
        "--proto",
        "=https",
        "--tlsv1.2",
        "--silent",
        "--show-error",
        "--connect-timeout",
        &CONNECT_TIMEOUT_SECONDS.to_string(),
        "--max-time",
        &TOTAL_TIMEOUT_SECONDS.to_string(),
        "--request",
        request.method.name(),
        "--write-out",
        "%{http_code}",
        "--header",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    arguments.push(at_file(&files.headers));
    if let Some(body) = &files.body {
        arguments.push(OsString::from("--data-binary"));
        arguments.push(at_file(body));
    }
    arguments.push(OsString::from("--output"));
    arguments.push(files.answer.as_os_str().to_owned());
    arguments.push(OsString::from(&request.url));
    arguments
}

fn at_file(path: &Path) -> OsString {
    let mut argument = OsString::from("@");
    argument.push(path.as_os_str());
    argument
}

/// The temporary files of one request, removed when dropped.
pub(super) struct RequestFiles {
    headers: PathBuf,
    body: Option<PathBuf>,
    answer: PathBuf,
}

impl RequestFiles {
    pub(super) fn create(request: &HttpRequest) -> Result<Self, String> {
        let files = Self {
            headers: unique_path("headers"),
            body: request.body.as_ref().map(|_| unique_path("body")),
            answer: unique_path("answer"),
        };
        let header_lines: String =
            request.headers.iter().map(|(name, value)| format!("{name}: {value}\n")).collect();
        write_private(&files.headers, header_lines.as_bytes())?;
        if let (Some(path), Some(bytes)) = (&files.body, &request.body) {
            write_private(path, bytes)?;
        }
        Ok(files)
    }

    fn read_answer(&self) -> Result<Vec<u8>, String> {
        let file = match fs::File::open(&self.answer) {
            Ok(file) => file,
            // `curl` writes nothing, and creates no file, for an answer without a body.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut bytes = Vec::new();
        file.take(MAXIMUM_ANSWER_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        Ok(bytes)
    }
}

impl Drop for RequestFiles {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.headers);
        if let Some(body) = &self.body {
            let _ = fs::remove_file(body);
        }
        let _ = fs::remove_file(&self.answer);
    }
}

fn unique_path(kind: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.subsec_nanos());
    std::env::temp_dir().join(format!(
        "actus-service-{kind}-{}-{}-{nanos}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Creates a new file readable by the user only and writes `bytes` to it. It
/// never opens a file that already exists.
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file =
        options.open(path).map_err(|error| format!("cannot write a request file: {error}"))?;
    file.write_all(bytes).map_err(|error| format!("cannot write a request file: {error}"))
}
