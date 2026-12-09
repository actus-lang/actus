//! Talking to the service of a registry (ADR-0143).
//!
//! The service signs a person in, takes a publication and reports what became
//! of it. Every request goes through [`ServiceHttp`]; [`CurlHttp`] is the one
//! implementation that touches the network, and it runs the system `curl` like
//! the read transport of REQ-PKG-0018 does. A secret never appears on the
//! command line of that process.

mod credentials;
mod github_device;
mod http;
mod publication;
mod session;
mod yank;

pub use credentials::{CredentialStore, StoredSession, has_expired};
pub use github_device::{DeviceCode, request_device_code, wait_for_github_token};
pub use http::{CurlHttp, HttpMethod, HttpRequest, HttpResponse, ServiceHttp};
pub use publication::{
    Accepted, Finding, Outcome, STATUS_INTERVAL, STATUS_LIMIT, submit_publication, wait_for_outcome,
};
pub use session::{
    create_session, login_client_id, registry_service, revoke_session, service_error,
};
pub use yank::{YANK_REASON_LIMIT, check_yank_reason, submit_yank};

#[cfg(test)]
mod tests;
