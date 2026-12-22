use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::cli::terminal_output::{errln, outln};
use crate::configuration::publishable_manifest;
use crate::packages::registry::{
    Accepted, CredentialStore, CurlHttp, Outcome, STATUS_LIMIT, ServiceHttp, has_expired,
    registry_service, submit_publication, wait_for_outcome,
};

use super::publish::RemoteOptions;
use super::publish_remote::{prepare, registry_url};

/// `actus publish --package <owner>/<name>` without `--out`: runs the gates,
/// sends the publication to the service of the registry and waits for the
/// outcome (ADR-0143 rules P1, P4 and P16).
///
/// REQ-CLI-0018, REQ-CLI-0020, REQ-CLI-0023
pub(super) fn publish_to_service(manifest: &Path, options: &RemoteOptions) -> i32 {
    match send(manifest, options, &CurlHttp::new(), &mut std::thread::sleep) {
        Ok(status) => status,
        Err(message) => {
            errln!("error: {message}");
            1
        }
    }
}

/// What the gates produced, ready to send.
struct Publication {
    package: String,
    version: String,
    index_line: String,
    provenance: String,
}

fn send(
    manifest: &Path,
    options: &RemoteOptions,
    http: &dyn ServiceHttp,
    pause: &mut dyn FnMut(Duration),
) -> Result<i32, String> {
    if options.offline {
        return Err("publishing to a registry service needs the network, so `--offline` cannot send; use `--out <dir>` to prepare the publication without sending".to_owned());
    }
    let parsed = publishable_manifest(manifest).map_err(|error| error.to_string())?;
    let registry = registry_url(options.to.as_deref(), &parsed.registries)?;
    let service = registry_service(&registry)?.ok_or_else(|| {
        format!(
            "the registry {registry} cannot be published to directly: its config.json names no `service`; use `--out <dir>` and open the pull request by hand"
        )
    })?;
    let token = signed_in_token(&registry)?;
    let publication = run_gates(manifest, options)?;
    let accepted = submit_publication(
        http,
        &service,
        &token,
        &publication.index_line,
        &publication.provenance,
    )?;
    let (package, version) = (&publication.package, &publication.version);
    outln!("accepted {package} {version}: publication {}, {}", accepted.id, accepted.url);
    if options.no_wait {
        return Ok(0);
    }
    report_outcome(http, &service, &accepted, &publication, pause)
}

/// The registry token of the stored sign-in, if it is still valid.
pub(super) fn signed_in_token(registry: &str) -> Result<String, String> {
    let sign_in_hint = format!("run `actus login --registry {registry}`");
    let session = CredentialStore::from_environment()?
        .get(registry)?
        .ok_or_else(|| format!("not signed in to {registry}; {sign_in_hint}"))?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    if has_expired(&session.expires_at, now) {
        return Err(format!("the sign-in to {registry} expired; {sign_in_hint}"));
    }
    Ok(session.token)
}

/// Runs the gates and the publication into a temporary directory outside the
/// package, reads the index line and the provenance record that `--out` would
/// have written, and removes the directory.
fn run_gates(manifest: &Path, options: &RemoteOptions) -> Result<Publication, String> {
    let scratch = scratch_directory();
    let result = prepare(manifest, options, scratch.clone()).and_then(|report| {
        let provenance = fs::read_to_string(scratch.join(&report.provenance))
            .map_err(|error| format!("cannot read the provenance record: {error}"))?;
        Ok(Publication {
            package: report.package,
            version: report.version,
            index_line: report.index_line,
            provenance,
        })
    });
    let _ = fs::remove_dir_all(&scratch);
    result
}

fn scratch_directory() -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.subsec_nanos());
    std::env::temp_dir().join(format!("actus-publish-send-{}-{nanos}", std::process::id()))
}

fn report_outcome(
    http: &dyn ServiceHttp,
    service: &str,
    accepted: &Accepted,
    publication: &Publication,
    pause: &mut dyn FnMut(Duration),
) -> Result<i32, String> {
    let (package, version) = (&publication.package, &publication.version);
    match wait_for_outcome(http, service, accepted, STATUS_LIMIT, pause)? {
        Outcome::Published { url } => {
            outln!("published {package} {version}: {url}");
            Ok(0)
        }
        Outcome::Refused { findings } => {
            errln!("refused {package} {version}");
            for finding in findings {
                errln!("  {}: {}", finding.code, finding.message);
            }
            Ok(1)
        }
        Outcome::Failed { url, findings } => {
            errln!(
                "failed {package} {version}: the service could not finish the publication; see {url}"
            );
            for finding in findings {
                errln!("  {}: {}", finding.code, finding.message);
            }
            Ok(1)
        }
        Outcome::StillRunning { url, state } => {
            errln!("still running ({state}): {url}");
            Ok(1)
        }
    }
}
