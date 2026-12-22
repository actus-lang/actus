use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::packages::registry::actus_home_from_environment;

/// The name of the file in the Actus home directory.
const CREDENTIALS_FILE: &str = "credentials.toml";

/// The registry token of one sign-in, as `credentials.toml` keeps it. The
/// token is a secret: the type does not print it.
#[derive(Clone, Eq, PartialEq)]
pub struct StoredSession {
    pub token: String,
    pub login: String,
    pub account_id: u64,
    /// The time the token expires, as the service wrote it (`2027-03-07T12:00:00.000Z`).
    pub expires_at: String,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StoredSession")
            .field("token", &"<hidden>")
            .field("login", &self.login)
            .field("account_id", &self.account_id)
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// `credentials.toml` of the Actus home directory: one table per registry,
/// keyed by the registry base URL, readable by the user only. Only registry
/// tokens are kept here; the GitHub token of a sign-in is never written.
///
/// REQ-PKG-0081
#[derive(Clone, Debug)]
pub struct CredentialStore {
    path: PathBuf,
}

impl CredentialStore {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The store of the Actus home directory (`ACTUS_HOME`, otherwise the
    /// default home of the toolchain).
    pub fn from_environment() -> Result<Self, String> {
        let home = actus_home_from_environment().ok_or_else(|| {
            "cannot find the Actus home directory: set ACTUS_HOME or HOME".to_owned()
        })?;
        Ok(Self::at(home.join(CREDENTIALS_FILE)))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The sign-in stored for `registry`, if any.
    pub fn get(&self, registry: &str) -> Result<Option<StoredSession>, String> {
        let mut table = self.read()?;
        let Some(toml::Value::Table(entry)) = table.remove(&key(registry)) else {
            return Ok(None);
        };
        let text = |name: &str| entry.get(name).and_then(toml::Value::as_str).map(str::to_owned);
        let account_id = entry.get("account_id").and_then(toml::Value::as_integer);
        match (text("token"), text("login"), account_id, text("expires_at")) {
            (Some(token), Some(login), Some(id), Some(expires_at)) if id >= 0 => {
                Ok(Some(StoredSession { token, login, account_id: id as u64, expires_at }))
            }
            _ => Err(format!(
                "the entry of `{registry}` in `{}` is incomplete; run `actus logout` and `actus login`",
                self.path.display()
            )),
        }
    }

    /// Stores `session` for `registry`, replacing an earlier one.
    pub fn put(&self, registry: &str, session: &StoredSession) -> Result<(), String> {
        let mut table = self.read()?;
        let mut entry = toml::Table::new();
        entry.insert("token".to_owned(), session.token.clone().into());
        entry.insert("login".to_owned(), session.login.clone().into());
        entry
            .insert("account_id".to_owned(), i64::try_from(session.account_id).unwrap_or(0).into());
        entry.insert("expires_at".to_owned(), session.expires_at.clone().into());
        table.insert(key(registry), toml::Value::Table(entry));
        self.write(&table)
    }

    /// Removes the entry of `registry`; true when there was one.
    pub fn remove(&self, registry: &str) -> Result<bool, String> {
        let mut table = self.read()?;
        let removed = table.remove(&key(registry)).is_some();
        if removed {
            self.write(&table)?;
        }
        Ok(removed)
    }

    fn read(&self) -> Result<toml::Table, String> {
        match fs::read_to_string(&self.path) {
            Ok(text) => text
                .parse::<toml::Table>()
                .map_err(|error| format!("`{}` is not valid TOML: {error}", self.path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(toml::Table::new()),
            Err(error) => Err(format!("cannot read `{}`: {error}", self.path.display())),
        }
    }

    /// Writes the table to a new file next to `credentials.toml`, readable by
    /// the user only, and renames it over the old one.
    fn write(&self, table: &toml::Table) -> Result<(), String> {
        let refuse =
            |error: std::io::Error| format!("cannot write `{}`: {error}", self.path.display());
        let text = toml::to_string(table).map_err(|error| error.to_string())?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(refuse)?;
        }
        let temporary = self.path.with_extension(format!("toml.{}.tmp", std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let result = options
            .open(&temporary)
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .and_then(|()| fs::rename(&temporary, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result.map_err(refuse)
    }
}

fn key(registry: &str) -> String {
    registry.trim_end_matches('/').to_owned()
}

/// True when `expires_at` (`YYYY-MM-DDTHH:MM:SS`, optionally with fractions and
/// `Z`) is not after `now_unix_seconds`. A time that cannot be read counts as
/// expired, so the person is asked to sign in again.
///
/// REQ-CLI-0018
pub fn has_expired(expires_at: &str, now_unix_seconds: u64) -> bool {
    expiry_unix_seconds(expires_at).is_none_or(|expiry| expiry <= now_unix_seconds)
}

fn expiry_unix_seconds(text: &str) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let mut time =
        time.split(['.', 'Z', '+']).next()?.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    // Days since 1970-01-01 of a proleptic Gregorian date.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    u64::try_from(days * 86_400 + hour * 3_600 + minute * 60 + second).ok()
}
