use std::time::Duration;

use serde::Deserialize;

use super::http::{HttpMethod, HttpRequest, ServiceHttp};

const DEVICE_CODE_URL: &str = "https://github.com/login/device/code";
const ACCESS_TOKEN_URL: &str = "https://github.com/login/oauth/access_token";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// What GitHub asks a client to add to the interval after `slow_down`.
const SLOW_DOWN_SECONDS: u64 = 5;

/// The answer of GitHub to the start of a device flow: what the person types
/// and where, and what `actus` polls with.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    #[serde(default = "default_interval")]
    pub interval: u64,
}

fn default_interval() -> u64 {
    5
}

/// Starts the device flow of the registry's GitHub App (`client_id`).
///
/// REQ-CLI-0021
pub fn request_device_code(http: &dyn ServiceHttp, client_id: &str) -> Result<DeviceCode, String> {
    let body = format!("client_id={}", percent_encode(client_id));
    let response = http
        .send(&github_request(DEVICE_CODE_URL, body))
        .map_err(|error| format!("cannot reach GitHub: {error}"))?;
    serde_json::from_slice(&response.body).map_err(|_| {
        format!(
            "GitHub did not start the sign-in (HTTP {}); check the network and try again",
            response.status
        )
    })
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Polls GitHub until the person confirms the code and returns the GitHub user
/// token. `pause` waits for the given time; the total time is bounded by
/// `expires_in`, counted from the waits. `authorization_pending` asks again,
/// `slow_down` adds five seconds to the interval, `expired_token` and
/// `access_denied` end the sign-in with their reason.
///
/// REQ-CLI-0021
pub fn wait_for_github_token(
    http: &dyn ServiceHttp,
    client_id: &str,
    code: &DeviceCode,
    pause: &mut dyn FnMut(Duration),
) -> Result<String, String> {
    let body = format!(
        "client_id={}&device_code={}&grant_type={}",
        percent_encode(client_id),
        percent_encode(&code.device_code),
        percent_encode(DEVICE_GRANT)
    );
    let mut interval = code.interval;
    let mut waited = 0;
    while waited < code.expires_in {
        pause(Duration::from_secs(interval));
        waited += interval.max(1);
        let response = http
            .send(&github_request(ACCESS_TOKEN_URL, body.clone()))
            .map_err(|error| format!("cannot reach GitHub: {error}"))?;
        let answer: TokenAnswer = serde_json::from_slice(&response.body).map_err(|_| {
            format!("GitHub answered the sign-in with HTTP {} and no JSON", response.status)
        })?;
        if let Some(token) = answer.access_token {
            return Ok(token);
        }
        match answer.error.as_deref() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += SLOW_DOWN_SECONDS,
            Some("expired_token") => {
                return Err("the sign-in code expired; run `actus login` again".to_owned());
            }
            Some("access_denied") => return Err("the sign-in was denied in the browser".to_owned()),
            Some(other) => {
                let detail = answer.error_description.unwrap_or_else(|| other.to_owned());
                return Err(format!("GitHub refused the sign-in: {detail}"));
            }
            None => return Err("GitHub answered the sign-in without a token".to_owned()),
        }
    }
    Err("the sign-in code expired; run `actus login` again".to_owned())
}

fn github_request(url: &str, body: String) -> HttpRequest {
    HttpRequest::new(HttpMethod::Post, url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
}

fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}
