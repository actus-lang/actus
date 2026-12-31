use std::ffi::OsString;

use crate::packages::registry::curl::{CURL_PROGRAM, CurlInput, RunFault, run_curl};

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
    pub body: Option<String>,
}

impl HttpRequest {
    pub fn new(method: HttpMethod, url: &str) -> Self {
        Self { method, url: url.to_owned(), headers: Vec::new(), body: None }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    pub fn body(mut self, body: String) -> Self {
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
    /// REQ-PKG-0080
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        if !request.url.starts_with("https://") {
            return Err(format!("`{}` is not an `https://` URL", request.url));
        }
        let answer = run_curl(&self.program, &[], &curl_input(request)?, MAXIMUM_ANSWER_BYTES)
            .map_err(|fault| match fault {
                RunFault::NotStarted(reason) => {
                    format!("curl is needed to reach the registry service, and {reason}")
                }
                RunFault::TooLarge(reason) => format!("the answer is {reason}"),
            })?;
        if answer.exit_status != Some(0) {
            return Err(if answer.standard_error.is_empty() {
                "curl did not finish the request".to_owned()
            } else {
                answer.standard_error
            });
        }
        let status = answer.http_status.parse::<u16>().map_err(|_| {
            format!("curl printed `{}` instead of an HTTP status", answer.http_status)
        })?;
        Ok(HttpResponse { status, body: answer.body })
    }
}

/// The request as `curl` reads it from its standard input: the method, the headers and the body.
/// No redirect is followed, because it would carry the request to another host.
///
/// REQ-PKG-0080
pub(super) fn curl_input(request: &HttpRequest) -> Result<CurlInput, String> {
    let mut input = CurlInput::new(&request.url)?.option("request", request.method.name())?;
    for (name, value) in &request.headers {
        input = input.header(name, value)?;
    }
    match &request.body {
        Some(body) => input.option("data-raw", body),
        None => Ok(input),
    }
}
