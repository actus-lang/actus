use super::http::ServiceHttp;
use super::publication::{Accepted, post_for_acceptance};

/// The most characters of the reason of a yank that the service takes
/// (ADR-0145 rule Y2).
pub const YANK_REASON_LIMIT: usize = 500;

/// `POST <service>/v1/yanks` with the registry token: asks the service to yank
/// `version` of `package` (`<owner>/<name>`), or with `yanked` false to take
/// the yank back. The optional `reason` is for the body of the pull request. A
/// reason that is empty or longer than [`YANK_REASON_LIMIT`] characters is
/// refused before anything is sent.
///
/// REQ-CLI-0029
pub fn submit_yank(
    http: &dyn ServiceHttp,
    service: &str,
    token: &str,
    package: &str,
    version: &str,
    yanked: bool,
    reason: Option<&str>,
) -> Result<Accepted, String> {
    let mut body = serde_json::json!({ "name": package, "version": version, "yanked": yanked });
    if let Some(reason) = reason {
        check_yank_reason(reason)?;
        body["reason"] = serde_json::Value::String(reason.to_owned());
    }
    post_for_acceptance(http, &format!("{service}/v1/yanks"), token, body.to_string(), "yank")
}

/// Refuses a reason that is empty or longer than [`YANK_REASON_LIMIT`]
/// characters.
///
/// REQ-CLI-0029
pub fn check_yank_reason(reason: &str) -> Result<(), String> {
    if reason.trim().is_empty() {
        return Err("`--reason` is empty; give the reason or leave the option out".to_owned());
    }
    let length = reason.chars().count();
    if length > YANK_REASON_LIMIT {
        return Err(format!(
            "`--reason` has {length} characters; the service takes at most {YANK_REASON_LIMIT}"
        ));
    }
    Ok(())
}
