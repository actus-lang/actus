use serde::Deserialize;

use super::credentials::StoredSession;
use super::http::{HttpMethod, HttpRequest, HttpResponse, ServiceHttp};
use crate::packages::registry::RegistryReader;

#[derive(Deserialize)]
struct LoginAnswer {
    github_client_id: String,
}

#[derive(Deserialize)]
struct SessionAnswer {
    token: String,
    account: AccountAnswer,
    expires_at: String,
}

#[derive(Deserialize)]
struct AccountAnswer {
    id: u64,
    login: String,
}

#[derive(Deserialize)]
struct ErrorAnswer {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    message: String,
}

/// `GET <service>/v1/login`: the public client id of the registry's GitHub App.
///
/// REQ-CLI-0021
pub fn login_client_id(http: &dyn ServiceHttp, service: &str) -> Result<String, String> {
    let response = send(http, HttpRequest::new(HttpMethod::Get, &format!("{service}/v1/login")))?;
    parse_answer::<LoginAnswer>(&response).map(|answer| answer.github_client_id)
}

/// `POST <service>/v1/sessions` with the GitHub token: the registry token and
/// the account it belongs to.
///
/// REQ-CLI-0021
pub fn create_session(
    http: &dyn ServiceHttp,
    service: &str,
    github_token: &str,
) -> Result<StoredSession, String> {
    let body = serde_json::json!({ "github_token": github_token }).to_string();
    let request = HttpRequest::new(HttpMethod::Post, &format!("{service}/v1/sessions"))
        .header("Content-Type", "application/json")
        .body(body.into_bytes());
    let answer: SessionAnswer = parse_answer(&send(http, request)?)?;
    Ok(StoredSession {
        token: answer.token,
        login: answer.account.login,
        account_id: answer.account.id,
        expires_at: answer.expires_at,
    })
}

/// `DELETE <service>/v1/sessions`: the service forgets the registry token.
///
/// REQ-CLI-0022
pub fn revoke_session(http: &dyn ServiceHttp, service: &str, token: &str) -> Result<(), String> {
    let request = HttpRequest::new(HttpMethod::Delete, &format!("{service}/v1/sessions"))
        .header("Authorization", &format!("Bearer {token}"));
    let response =
        http.send(&request).map_err(|error| format!("cannot reach the service: {error}"))?;
    if (200..300).contains(&response.status) { Ok(()) } else { Err(service_error(&response)) }
}

fn send(http: &dyn ServiceHttp, request: HttpRequest) -> Result<HttpResponse, String> {
    http.send(&request).map_err(|error| format!("cannot reach the service: {error}"))
}

fn parse_answer<T: for<'de> Deserialize<'de>>(response: &HttpResponse) -> Result<T, String> {
    if !(200..300).contains(&response.status) {
        return Err(service_error(response));
    }
    serde_json::from_slice(&response.body).map_err(|_| {
        format!("the service answered with HTTP {} and an unexpected body", response.status)
    })
}

/// What the service said about a failed request: its code and message, or the
/// HTTP status when the body is not the error form of the service.
///
/// REQ-CLI-0018
pub fn service_error(response: &HttpResponse) -> String {
    match serde_json::from_slice::<ErrorAnswer>(&response.body) {
        Ok(answer) => format!("{}: {}", answer.error.code, answer.error.message),
        Err(_) => format!("the service answered with HTTP {}", response.status),
    }
}

/// The base URL of the service of the registry at `registry_url`, read from
/// its `config.json`; `None` when the registry names none.
///
/// REQ-PKG-0080
pub fn registry_service(registry_url: &str) -> Result<Option<String>, String> {
    let config = RegistryReader::open(registry_url)
        .and_then(|reader| reader.config())
        .map_err(|error| error.to_string())?;
    Ok(config.service().map(str::to_owned))
}
