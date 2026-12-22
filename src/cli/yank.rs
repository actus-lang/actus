use std::path::Path;
use std::time::Duration;

use crate::cli::terminal_output::{errln, outln};
use crate::packages::registry::{
    Accepted, CurlHttp, DEFAULT_REGISTRY_URL, Outcome, STATUS_LIMIT, ServiceHttp,
    check_yank_reason, registry_service, submit_yank, wait_for_outcome,
};

use super::publish_service::signed_in_token;

/// What `actus yank` was asked to do.
struct YankRequest {
    package: String,
    version: String,
    undo: bool,
    reason: Option<String>,
    registry: String,
    no_wait: bool,
    offline: bool,
}

impl YankRequest {
    /// `<owner>/<name> <version>`, as the messages name the version.
    fn subject(&self) -> String {
        format!("{} {}", self.package, self.version)
    }
}

/// `actus yank <owner>/<name>@<version> [--undo] [--reason <text>]
/// [--registry <name or URL>] [--no-wait]`: asks the service of the registry
/// to yank a version, or with `--undo` to take the yank back, and waits for
/// the outcome as `actus publish` does (ADR-0145 rule Y1).
///
/// REQ-CLI-0029
pub(super) fn yank_command(arguments: impl Iterator<Item = String>) -> i32 {
    let request = match parse_request(arguments) {
        Ok(request) => request,
        Err(message) => {
            errln!("error: {message}");
            return 2;
        }
    };
    match send(&request, &CurlHttp::new(), &mut std::thread::sleep) {
        Ok(status) => status,
        Err(message) => {
            errln!("error: {message}");
            1
        }
    }
}

/// The package, the version and the options of the command line.
///
/// REQ-CLI-0029
fn parse_request(mut arguments: impl Iterator<Item = String>) -> Result<YankRequest, String> {
    let mut target = None;
    let (mut undo, mut no_wait, mut offline) = (false, false, false);
    let (mut reason, mut registry) = (None, None);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--undo" if undo => return Err("duplicate `--undo` option".to_owned()),
            "--undo" => undo = true,
            "--no-wait" if no_wait => return Err("duplicate `--no-wait` option".to_owned()),
            "--no-wait" => no_wait = true,
            "--reason" if reason.is_some() => return Err("duplicate `--reason` option".to_owned()),
            "--reason" => reason = Some(option_value(&mut arguments, "--reason")?),
            "--registry" if registry.is_some() => {
                return Err("duplicate `--registry` option".to_owned());
            }
            "--registry" => registry = Some(option_value(&mut arguments, "--registry")?),
            _ if super::input::parse_offline_option(&argument, &mut offline)? => {}
            _ if target.is_none() && !super::input::is_option_like(&argument) => {
                target = Some(argument);
            }
            _ => return Err(super::input::argument_error("yank", &argument)),
        }
    }
    let target =
        target.ok_or_else(|| "`actus yank` needs `<owner>/<name>@<version>` to yank".to_owned())?;
    let (package, version) = split_target(&target)?;
    if let Some(reason) = &reason {
        check_yank_reason(reason)?;
    }
    let registry = match registry {
        None => DEFAULT_REGISTRY_URL.to_owned(),
        Some(value) => super::login::registry_base_url(&value, Path::new("Actus.toml"))?,
    };
    Ok(YankRequest { package, version, undo, reason, registry, no_wait, offline })
}

fn option_value(
    arguments: &mut impl Iterator<Item = String>,
    option: &str,
) -> Result<String, String> {
    arguments.next().ok_or_else(|| format!("missing value after `{option}`"))
}

/// Splits `<owner>/<name>@<version>`; the version must be `N.N.N`, with an
/// optional pre-release or build suffix.
fn split_target(target: &str) -> Result<(String, String), String> {
    let shape = || format!("`{target}` is not `<owner>/<name>@<version>`");
    let (package, version) = target.split_once('@').ok_or_else(shape)?;
    let named = package
        .split_once('/')
        .is_some_and(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'));
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let numbers = core
        .split('.')
        .filter(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    if !named || version.contains('@') || numbers.count() != 3 || core.split('.').count() != 3 {
        return Err(shape());
    }
    Ok((package.to_owned(), version.to_owned()))
}

fn send(
    request: &YankRequest,
    http: &dyn ServiceHttp,
    pause: &mut dyn FnMut(Duration),
) -> Result<i32, String> {
    if request.offline {
        return Err("yanking needs the network, so `--offline` cannot send".to_owned());
    }
    let registry = &request.registry;
    let service = registry_service(registry)?.ok_or_else(|| {
        format!("the registry {registry} cannot be yanked through a service: its config.json names no `service`")
    })?;
    let token = signed_in_token(registry)?;
    let accepted = submit_yank(
        http,
        &service,
        &token,
        &request.package,
        &request.version,
        !request.undo,
        request.reason.as_deref(),
    )?;
    let kind = if request.undo { "undo" } else { "yank" };
    let (package, version) = (&request.package, &request.version);
    outln!("accepted {kind} of {package} {version}: publication {}, {}", accepted.id, accepted.url);
    if request.no_wait {
        return Ok(0);
    }
    report_outcome(http, &service, &accepted, request, pause)
}

/// Waits for the pull request of the yank and prints what became of it.
///
/// REQ-CLI-0029
fn report_outcome(
    http: &dyn ServiceHttp,
    service: &str,
    accepted: &Accepted,
    request: &YankRequest,
    pause: &mut dyn FnMut(Duration),
) -> Result<i32, String> {
    let (kind, done) = if request.undo { ("undo", "unyanked") } else { ("yank", "yanked") };
    let subject = request.subject();
    match wait_for_outcome(http, service, accepted, STATUS_LIMIT, pause)? {
        Outcome::Published { .. } => {
            outln!("{done} {subject}");
            Ok(0)
        }
        Outcome::Refused { findings } => {
            errln!("refused {kind} of {subject}");
            for finding in findings {
                errln!("  {}: {}", finding.code, finding.message);
            }
            Ok(1)
        }
        Outcome::Failed { url, findings } => {
            errln!(
                "failed {kind} of {subject}: the service could not finish the {kind}; see {url}"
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
