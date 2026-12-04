//! Package versions of semantic versioning 2.0.

use std::cmp::Ordering;
use std::fmt::{Display, Formatter};

/// One dot-separated identifier of a pre-release part. A numeric identifier
/// is lower than an alphanumeric one, so the variant order is the order of
/// semantic versioning 2.0.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PreReleaseIdentifier {
    Numeric(u64),
    Alphanumeric(String),
}

/// A version `MAJOR.MINOR.PATCH` with an optional pre-release part.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The identifiers after the `-`; empty for a release.
    pub pre_release: Vec<PreReleaseIdentifier>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VersionError(pub String);

impl Display for VersionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for VersionError {}

impl Version {
    /// A release version, without a pre-release part.
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch, pre_release: Vec::new() }
    }

    /// Whether this version has a pre-release part.
    pub fn is_pre_release(&self) -> bool {
        !self.pre_release.is_empty()
    }

    /// Reads `MAJOR.MINOR.PATCH` with an optional `-pre.release` part. Build
    /// metadata (`+...`) is rejected.
    ///
    /// REQ-PKG-0005
    pub fn parse(input: &str) -> Result<Self, VersionError> {
        let input = input.trim();
        let (core, pre_release) = split_pre_release(input)?;
        let parts = core.split('.').collect::<Vec<_>>();
        if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
            return Err(VersionError(format!(
                "invalid semantic version `{input}`; expected MAJOR.MINOR.PATCH"
            )));
        }
        let numbers = parts.iter().map(|part| parse_number(part)).collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            major: numbers[0],
            minor: numbers[1],
            patch: numbers[2],
            pre_release: parse_pre_release(pre_release)?,
        })
    }
}

/// Splits `1.2.3-alpha.1` into the core and the pre-release text, and rejects
/// build metadata.
pub(super) fn split_pre_release(input: &str) -> Result<(&str, Option<&str>), VersionError> {
    if input.contains('+') {
        return Err(VersionError(format!(
            "build metadata (`+...`) is not supported in `{input}`; remove the part after `+`"
        )));
    }
    Ok(match input.split_once('-') {
        Some((core, pre_release)) => (core, Some(pre_release)),
        None => (input, None),
    })
}

/// Reads one number of the core of a version.
pub(super) fn parse_number(part: &str) -> Result<u64, VersionError> {
    part.parse::<u64>()
        .map_err(|_| VersionError(format!("invalid semantic version component `{part}`")))
}

/// Reads the dot-separated identifiers of a pre-release part. An identifier
/// is not empty and holds only ASCII letters, digits and `-`; a numeric one
/// has no leading zero.
///
/// REQ-PKG-0005
pub(super) fn parse_pre_release(
    text: Option<&str>,
) -> Result<Vec<PreReleaseIdentifier>, VersionError> {
    let Some(text) = text else {
        return Ok(Vec::new());
    };
    text.split('.').map(|identifier| parse_identifier(identifier, text)).collect()
}

fn parse_identifier(identifier: &str, text: &str) -> Result<PreReleaseIdentifier, VersionError> {
    let valid = !identifier.is_empty()
        && identifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    if !valid {
        return Err(VersionError(format!(
            "invalid pre-release `{text}`; identifiers are not empty and hold only letters, digits and `-`"
        )));
    }
    if !identifier.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(PreReleaseIdentifier::Alphanumeric(identifier.to_owned()));
    }
    if identifier.len() > 1 && identifier.starts_with('0') {
        return Err(VersionError(format!(
            "invalid pre-release `{text}`; the number `{identifier}` has a leading zero"
        )));
    }
    identifier
        .parse::<u64>()
        .map(PreReleaseIdentifier::Numeric)
        .map_err(|_| VersionError(format!("invalid pre-release number `{identifier}`")))
}

/// The order of semantic versioning 2.0: the numbers first, then a version
/// with a pre-release part is lower than the release, and two pre-release
/// parts are compared identifier by identifier (a shorter one is lower when
/// all its identifiers are equal).
///
/// REQ-PKG-0005
impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let numbers =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        numbers.then_with(|| match (self.is_pre_release(), other.is_pre_release()) {
            (false, false) => Ordering::Equal,
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (true, true) => self.pre_release.cmp(&other.pre_release),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Display for PreReleaseIdentifier {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Numeric(number) => write!(formatter, "{number}"),
            Self::Alphanumeric(text) => formatter.write_str(text),
        }
    }
}

impl Display for Version {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (index, identifier) in self.pre_release.iter().enumerate() {
            formatter.write_str(if index == 0 { "-" } else { "." })?;
            write!(formatter, "{identifier}")?;
        }
        Ok(())
    }
}
