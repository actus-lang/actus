use std::path::Path;
use std::time::Duration;

use crate::cli::terminal_output::{errln, outln};
use crate::packages::registry::{
    CredentialStore, CurlHttp, DEFAULT_REGISTRY_URL, ServiceHttp, create_session, has_expired,
    login_client_id, registry_service, request_device_code, revoke_session, wait_for_github_token,
};

/// `actus login [--registry <name or URL>]`: signs in to a registry with the
/// GitHub device flow and stores the registry token (ADR-0143 rule P5).
///
/// REQ-CLI-0021
pub(super) fn login_command(arguments: impl Iterator<Item = String>) -> i32 {
    let result = parse_registry("login", arguments)
        .and_then(|registry| sign_in(&registry, &CurlHttp::new(), &mut std::thread::sleep));
    finish(result)
}

/// `actus logout [--registry <name or URL>]`: revokes the registry token at
/// the service and removes it from `credentials.toml`.
///
/// REQ-CLI-0022
pub(super) fn logout_command(arguments: impl Iterator<Item = String>) -> i32 {
    let result = parse_registry("logout", arguments)
        .and_then(|registry| sign_out(&registry, &CurlHttp::new()));
    finish(result)
}

/// `actus whoami [--registry <name or URL>]`: prints whom the stored sign-in of
/// the registry belongs to and until when it is valid, from `credentials.toml`
/// alone and without the network. Without a sign-in it exits with status 1.
/// The token is never printed (ADR-0143 rule P5).
///
/// REQ-CLI-0028
pub(super) fn whoami_command(arguments: impl Iterator<Item = String>) -> i32 {
    let result = parse_registry("whoami", arguments).and_then(|registry| whoami(&registry));
    match result {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(message) => {
            errln!("error: {message}");
            1
        }
    }
}

/// Prints the sign-in line; false when there is no stored sign-in.
fn whoami(registry: &str) -> Result<bool, String> {
    let Some(session) = CredentialStore::from_environment()?.get(registry)? else {
        outln!("not signed in to {registry}");
        return Ok(false);
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let date = session.expires_at.split('T').next().unwrap_or(&session.expires_at);
    let validity = if has_expired(&session.expires_at, now) {
        format!("expired on {date}")
    } else {
        format!("valid until {date}")
    };
    outln!("{} (github:{}) on {registry}, {validity}", session.login, session.account_id);
    Ok(true)
}

fn finish(result: Result<(), String>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(message) => {
            errln!("error: {message}");
            1
        }
    }
}

/// The registry of `--registry` as a base URL: the default registry without
/// the option.
fn parse_registry(
    command: &str,
    mut arguments: impl Iterator<Item = String>,
) -> Result<String, String> {
    let mut registry = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--registry" if registry.is_some() => {
                return Err("duplicate `--registry` option".to_owned());
            }
            "--registry" => {
                registry =
                    Some(arguments.next().ok_or("missing value after `--registry`".to_owned())?);
            }
            _ => return Err(super::input::argument_error(command, &argument)),
        }
    }
    match registry {
        None => Ok(DEFAULT_REGISTRY_URL.to_owned()),
        Some(value) => registry_base_url(&value, Path::new("Actus.toml")),
    }
}

/// A base URL stays as it is; a name is looked up in `[registries]` of the
/// manifest at `manifest`.
pub(super) fn registry_base_url(value: &str, manifest: &Path) -> Result<String, String> {
    if value.starts_with("https://") || value.starts_with("file://") {
        return Ok(value.to_owned());
    }
    let declared = std::fs::read_to_string(manifest)
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| table.get("registries").and_then(toml::Value::as_table).cloned());
    declared
        .and_then(|registries| registries.get(value).and_then(toml::Value::as_str).map(str::to_owned))
        .ok_or_else(|| {
            format!(
                "`--registry {value}` is neither a base URL nor a name of `[registries]` in the Actus.toml of this directory"
            )
        })
}

fn sign_in(
    registry: &str,
    http: &dyn ServiceHttp,
    pause: &mut dyn FnMut(Duration),
) -> Result<(), String> {
    let service = registry_service(registry)?.ok_or_else(|| {
        format!(
            "the registry {registry} cannot be signed in to: its config.json names no `service`; publish to it with `actus publish --package <owner>/<name> --out <dir>`"
        )
    })?;
    let store = CredentialStore::from_environment()?;
    let client_id = login_client_id(http, &service)?;
    let code = request_device_code(http, &client_id)?;
    outln!("{}", code.user_code);
    outln!("{}", code.verification_uri);
    let github_token = wait_for_github_token(http, &client_id, &code, pause)?;
    let session = create_session(http, &service, &github_token)?;
    store.put(registry, &session)?;
    outln!("signed in to {registry} as {}", session.login);
    Ok(())
}

fn sign_out(registry: &str, http: &dyn ServiceHttp) -> Result<(), String> {
    let store = CredentialStore::from_environment()?;
    let Some(session) = store.get(registry)? else {
        outln!("not signed in to {registry}");
        return Ok(());
    };
    let revoked = registry_service(registry).and_then(|service| match service {
        Some(service) => revoke_session(http, &service, &session.token),
        None => Err("its config.json names no `service`".to_owned()),
    });
    if let Err(problem) = revoked {
        errln!(
            "warning: the token could not be revoked at the service ({problem}); it is removed from this machine"
        );
    }
    store.remove(registry)?;
    outln!("signed out of {registry}");
    Ok(())
}
