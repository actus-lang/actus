//! Version requirements of a dependency (ADR-0139 rule R6).
//!
//! A requirement is one or more comparators joined by commas, such as `^1.2`,
//! `~1.2.3`, `=1.2.3` or `>=1.2, <2`. Every comparator is expanded when the
//! requirement is read into plain bounds, so matching a version is a check of
//! each bound.

use std::fmt::{Display, Formatter};

use super::version::{
    PreReleaseIdentifier, Version, VersionError, parse_number, parse_pre_release, split_pre_release,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operator {
    Caret,
    Tilde,
    Exact,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
}

impl Operator {
    fn symbol(self) -> &'static str {
        match self {
            Self::Caret => "^",
            Self::Tilde => "~",
            Self::Exact => "=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
        }
    }
}

/// The operators and their written forms; two-character forms come first so
/// that `>=` is not read as `>`.
const OPERATORS: [(&str, Operator); 7] = [
    (">=", Operator::GreaterOrEqual),
    ("<=", Operator::LessOrEqual),
    (">", Operator::Greater),
    ("<", Operator::Less),
    ("^", Operator::Caret),
    ("~", Operator::Tilde),
    ("=", Operator::Exact),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Comparison {
    Equal,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
}

/// One check of a version against a limit.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Bound {
    comparison: Comparison,
    limit: Version,
}

impl Bound {
    fn new(comparison: Comparison, limit: Version) -> Self {
        Self { comparison, limit }
    }

    fn accepts(&self, version: &Version) -> bool {
        match self.comparison {
            Comparison::Equal => *version == self.limit,
            Comparison::Greater => *version > self.limit,
            Comparison::GreaterOrEqual => *version >= self.limit,
            Comparison::Less => *version < self.limit,
            Comparison::LessOrEqual => *version <= self.limit,
        }
    }
}

/// A version that may leave out the minor and the patch number, as written in
/// a requirement.
struct PartialVersion {
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
    pre_release: Vec<PreReleaseIdentifier>,
}

impl PartialVersion {
    /// The version with the missing numbers set to zero.
    fn lower(&self) -> Version {
        Version {
            major: self.major,
            minor: self.minor.unwrap_or(0),
            patch: self.patch.unwrap_or(0),
            pre_release: self.pre_release.clone(),
        }
    }

    /// The first version after every version that starts with the numbers
    /// written here: `1.2` gives `1.3.0`, `1` gives `2.0.0`.
    fn next(&self) -> Result<Version, VersionError> {
        match self.minor {
            Some(minor) => Ok(Version::new(self.major, increment(minor)?, 0)),
            None => Ok(Version::new(increment(self.major)?, 0, 0)),
        }
    }
}

fn increment(number: u64) -> Result<u64, VersionError> {
    number.checked_add(1).ok_or_else(|| VersionError("a version number is too large".to_owned()))
}

/// A requirement on a version.
///
/// REQ-PKG-0003, REQ-PKG-0004, REQ-PKG-0005
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VersionConstraint {
    /// The requirement in its canonical written form.
    text: String,
    bounds: Vec<Bound>,
    /// The `(major, minor, patch)` of every pre-release the requirement names.
    named_pre_releases: Vec<(u64, u64, u64)>,
}

impl VersionConstraint {
    /// Reads a requirement. A comparator without an operator is a caret
    /// requirement.
    ///
    /// REQ-PKG-0003
    pub fn parse(input: &str) -> Result<Self, VersionError> {
        let mut texts = Vec::new();
        let mut bounds = Vec::new();
        let mut named_pre_releases = Vec::new();
        for part in input.split(',') {
            let (operator, partial, text) = parse_comparator(part)?;
            bounds.extend(expand(operator, &partial)?);
            if !partial.pre_release.is_empty() {
                named_pre_releases.push((
                    partial.major,
                    partial.minor.unwrap_or(0),
                    partial.patch.unwrap_or(0),
                ));
            }
            texts.push(text);
        }
        Ok(Self { text: texts.join(", "), bounds, named_pre_releases })
    }

    /// Whether `version` satisfies every comparator. A pre-release version
    /// satisfies a requirement only when the requirement names a pre-release
    /// of the same `major.minor.patch`.
    ///
    /// REQ-PKG-0004, REQ-PKG-0005
    pub fn matches(&self, version: &Version) -> bool {
        if !self.bounds.iter().all(|bound| bound.accepts(version)) {
            return false;
        }
        !version.is_pre_release()
            || self.named_pre_releases.contains(&(version.major, version.minor, version.patch))
    }
}

impl Display for VersionConstraint {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.text)
    }
}

/// Reads one comparator: an optional operator and a possibly partial version.
/// Returns the operator, the version and the canonical text.
///
/// REQ-PKG-0003
fn parse_comparator(part: &str) -> Result<(Operator, PartialVersion, String), VersionError> {
    let part = part.trim();
    let (operator, rest) = OPERATORS
        .iter()
        .find_map(|(symbol, operator)| Some((*operator, part.strip_prefix(symbol)?)))
        .unwrap_or((Operator::Caret, part));
    let rest = rest.trim();
    if rest.is_empty() {
        let shown = if part.is_empty() { "," } else { operator.symbol() };
        return Err(VersionError(format!("missing version after `{shown}`")));
    }
    let partial = parse_partial(rest)?;
    Ok((operator, partial, format!("{}{rest}", operator.symbol())))
}

fn parse_partial(text: &str) -> Result<PartialVersion, VersionError> {
    let (core, pre_release) = split_pre_release(text)?;
    let parts = core.split('.').collect::<Vec<_>>();
    if parts.len() > 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(VersionError(format!(
            "invalid version requirement `{text}`; expected MAJOR, MAJOR.MINOR or MAJOR.MINOR.PATCH"
        )));
    }
    if pre_release.is_some() && parts.len() != 3 {
        return Err(VersionError(format!(
            "invalid version requirement `{text}`; a pre-release needs a complete MAJOR.MINOR.PATCH"
        )));
    }
    let number = |index: usize| parts.get(index).map(|part| parse_number(part)).transpose();
    Ok(PartialVersion {
        major: parse_number(parts[0])?,
        minor: number(1)?,
        patch: number(2)?,
        pre_release: parse_pre_release(pre_release)?,
    })
}

/// The bounds of one comparator.
///
/// REQ-PKG-0003, REQ-PKG-0004
fn expand(operator: Operator, partial: &PartialVersion) -> Result<Vec<Bound>, VersionError> {
    let lower = partial.lower();
    let complete = partial.patch.is_some();
    Ok(match operator {
        Operator::Exact if complete => vec![Bound::new(Comparison::Equal, lower)],
        Operator::Exact => range(lower, partial.next()?),
        // `~1.2.3` and `~1.2` stay in the minor version, `~1` in the major version.
        Operator::Tilde => range(lower, partial.next()?),
        Operator::Caret => caret(partial, lower)?,
        Operator::Greater if complete => vec![Bound::new(Comparison::Greater, lower)],
        Operator::Greater => vec![Bound::new(Comparison::GreaterOrEqual, partial.next()?)],
        Operator::GreaterOrEqual => vec![Bound::new(Comparison::GreaterOrEqual, lower)],
        Operator::Less => vec![Bound::new(Comparison::Less, lower)],
        Operator::LessOrEqual if complete => vec![Bound::new(Comparison::LessOrEqual, lower)],
        Operator::LessOrEqual => vec![Bound::new(Comparison::Less, partial.next()?)],
    })
}

fn range(lower: Version, upper: Version) -> Vec<Bound> {
    vec![Bound::new(Comparison::GreaterOrEqual, lower), Bound::new(Comparison::Less, upper)]
}

/// The caret range: it stays below the next version that changes the leftmost
/// non-zero number. `^0.0.3` is `=0.0.3`.
///
/// REQ-PKG-0004
fn caret(partial: &PartialVersion, lower: Version) -> Result<Vec<Bound>, VersionError> {
    if partial.major > 0 {
        return Ok(range(lower, Version::new(increment(partial.major)?, 0, 0)));
    }
    match (partial.minor, partial.patch) {
        (None, _) => Ok(range(lower, Version::new(1, 0, 0))),
        (Some(minor), _) if minor > 0 => Ok(range(lower, Version::new(0, increment(minor)?, 0))),
        (Some(_), None) => Ok(range(lower, Version::new(0, 1, 0))),
        (Some(_), Some(_)) => Ok(vec![Bound::new(Comparison::Equal, lower)]),
    }
}

impl Version {
    /// The compatibility series of the version: the leftmost non-zero part of
    /// it that a caret requirement keeps (REQ-PKG-0004), read from the caret
    /// range itself so the series is the resolver's rule and not a second
    /// copy of it. `1.4.2` is in the series `1`, `0.4.1` in `0.4` and `0.0.3`
    /// in `0.0.3`; two versions of one series are compatible.
    ///
    /// REQ-PKG-0086
    pub fn compatibility_series(&self) -> Result<String, VersionError> {
        let partial = PartialVersion {
            major: self.major,
            minor: Some(self.minor),
            patch: Some(self.patch),
            pre_release: Vec::new(),
        };
        let bounds = caret(&partial, partial.lower())?;
        Ok(match bounds.as_slice() {
            [Bound { comparison: Comparison::Equal, limit }] => {
                format!("{}.{}.{}", limit.major, limit.minor, limit.patch)
            }
            [_, Bound { limit: upper, .. }] if upper.major > 0 => (upper.major - 1).to_string(),
            [_, Bound { limit: upper, .. }] => format!("0.{}", upper.minor - 1),
            _ => unreachable!("a caret range is one version or a lower and an upper bound"),
        })
    }
}
