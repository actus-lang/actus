use std::time::Duration;

use serde::Deserialize;

use super::http::{HttpMethod, HttpRequest, ServiceHttp};
use super::session::service_error;

/// How long `actus publish` waits between two asks for the state.
pub const STATUS_INTERVAL: Duration = Duration::from_secs(5);
/// How long `actus publish` waits in all before it reports `still running`.
pub const STATUS_LIMIT: Duration = Duration::from_secs(20 * 60);
/// Asks that fail in a row before the wait gives up.
const FAILED_ASKS_ALLOWED: u32 = 5;

/// A publication the service accepted.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Accepted {
    pub id: u64,
    /// The pull request of the publication.
    pub url: String,
}

/// One finding of the check, as the service reports it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Finding {
    pub code: String,
    pub message: String,
}

/// What became of a publication when the wait ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// The archive answers at `url`.
    Published { url: String },
    /// The check refused the publication.
    Refused { findings: Vec<Finding> },
    /// The service could not finish the publication.
    Failed { url: String, findings: Vec<Finding> },
    /// The time was up; the publication is still in the state `state`.
    StillRunning { url: String, state: String },
}

#[derive(Deserialize)]
struct StatusAnswer {
    state: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    findings: Vec<Finding>,
}

/// `POST <service>/v1/publications` with the registry token, the index line
/// and the provenance record (with its trailing newline). The archive is not
/// sent: the registry builds its own.
///
/// REQ-CLI-0018, REQ-PKG-0080
pub fn submit_publication(
    http: &dyn ServiceHttp,
    service: &str,
    token: &str,
    index_line: &str,
    provenance: &str,
) -> Result<Accepted, String> {
    let body =
        serde_json::json!({ "index_line": index_line, "provenance": provenance }).to_string();
    post_for_acceptance(http, &format!("{service}/v1/publications"), token, body, "publication")
}

/// Posts `body` as JSON to `url` with the registry token and reads the 202
/// answer `{id, url}` that every request of the service which opens a pull
/// request gives. `what` names the request in the message about a body that
/// cannot be read.
pub(super) fn post_for_acceptance(
    http: &dyn ServiceHttp,
    url: &str,
    token: &str,
    body: String,
    what: &str,
) -> Result<Accepted, String> {
    let request = HttpRequest::new(HttpMethod::Post, url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .body(body.into_bytes());
    let response =
        http.send(&request).map_err(|error| format!("cannot reach the service: {error}"))?;
    if response.status != 202 && response.status != 200 && response.status != 201 {
        return Err(service_error(&response));
    }
    serde_json::from_slice(&response.body).map_err(|_| {
        format!(
            "the service accepted the {what} (HTTP {}) with an unexpected body",
            response.status
        )
    })
}

/// Asks `GET <service>/v1/publications/<id>` until the state is final or
/// `limit` is used up. `pause` waits for one interval; the first ask is made at
/// once. A failed ask is tried again; after five in a row the wait gives up
/// with the address of the pull request.
///
/// REQ-CLI-0020
pub fn wait_for_outcome(
    http: &dyn ServiceHttp,
    service: &str,
    accepted: &Accepted,
    limit: Duration,
    pause: &mut dyn FnMut(Duration),
) -> Result<Outcome, String> {
    let url = format!("{service}/v1/publications/{}", accepted.id);
    let mut waited = Duration::ZERO;
    let mut failed_in_a_row = 0;
    let mut last = ("checking".to_owned(), accepted.url.clone());
    loop {
        match http.send(&HttpRequest::new(HttpMethod::Get, &url)) {
            Ok(response) if response.status == 200 => {
                if let Ok(status) = serde_json::from_slice::<StatusAnswer>(&response.body) {
                    failed_in_a_row = 0;
                    match status.state.as_str() {
                        "published" => return Ok(Outcome::Published { url: status.url }),
                        "refused" => return Ok(Outcome::Refused { findings: status.findings }),
                        "failed" => {
                            return Ok(Outcome::Failed {
                                url: status.url,
                                findings: status.findings,
                            });
                        }
                        _ if status.url.is_empty() => last.0 = status.state,
                        _ => last = (status.state, status.url),
                    }
                } else {
                    failed_in_a_row += 1;
                }
            }
            _ => failed_in_a_row += 1,
        }
        if failed_in_a_row >= FAILED_ASKS_ALLOWED {
            return Err(format!(
                "the service did not answer the question about the publication; it is at {}",
                accepted.url
            ));
        }
        if waited >= limit {
            return Ok(Outcome::StillRunning { url: last.1, state: last.0 });
        }
        pause(STATUS_INTERVAL);
        waited += STATUS_INTERVAL;
    }
}
