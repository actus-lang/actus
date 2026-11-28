use std::collections::BTreeMap;

use crate::lexer::SourceSpan;

use super::fix::DiagnosticFix;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// The compiler phase that produced a validation diagnostic.
pub enum DiagnosticPhase {
    /// A configuration or workspace-policy validation failure.
    Configuration,
    /// A repository or language-conformance validation failure.
    Conformance,
    /// A lexical scanning failure.
    Lexical,
    /// A syntax parsing failure.
    Parser,
    /// A module discovery or import-resolution failure.
    Module,
    /// A target-selection or target-capability validation failure.
    Target,
    /// A semantic validation failure.
    Semantic,
    /// A backend or generated-code validation failure.
    Codegen,
    /// A diagnostic whose producer has not assigned a phase yet.
    Unclassified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// A secondary source location that explains a compiler diagnostic.
pub struct DiagnosticRelatedLocation {
    source_path: Option<String>,
    span: SourceSpan,
    message: String,
}

impl DiagnosticRelatedLocation {
    /// Creates a related location with an optional source path and explanation.
    pub fn new(source_path: Option<String>, span: SourceSpan, message: impl Into<String>) -> Self {
        Self { source_path, span, message: message.into() }
    }

    /// Returns the related source path, when the location belongs to a file.
    pub fn source_path(&self) -> Option<&str> {
        self.source_path.as_deref()
    }

    /// Returns the related half-open byte span.
    pub const fn span(&self) -> SourceSpan {
        self.span
    }

    /// Returns the related-location explanation.
    pub fn message(&self) -> &str {
        &self.message
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// The severity used by a validation diagnostic.
pub enum DiagnosticSeverity {
    /// A violation that makes the current validation result unsuccessful.
    Error,
    /// A condition that may be promoted to an error by strict policy.
    Warning,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// A violation found while validating a diagnostic batch.
pub enum DiagnosticCatalogError {
    /// The same code was registered more than once with one severity.
    DuplicateCode { code: String },
    /// One code was registered with incompatible severities.
    ContradictorySeverity { code: String, first: DiagnosticSeverity, second: DiagnosticSeverity },
}

impl std::fmt::Display for DiagnosticCatalogError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateCode { code } => write!(formatter, "duplicate diagnostic code `{code}`"),
            Self::ContradictorySeverity { code, first, second } => write!(
                formatter,
                "diagnostic code `{code}` has contradictory severities: {first:?} and {second:?}"
            ),
        }
    }
}

impl std::error::Error for DiagnosticCatalogError {}

#[derive(Clone, Debug, Eq, PartialEq)]
/// A stable diagnostic code definition registered by a compiler subsystem.
pub struct DiagnosticDefinition {
    code: String,
    severity: DiagnosticSeverity,
}

impl DiagnosticDefinition {
    /// Creates a code definition with its single authoritative severity.
    pub fn new(code: impl Into<String>, severity: DiagnosticSeverity) -> Self {
        Self { code: code.into(), severity }
    }

    /// Returns the stable code represented by this definition.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Returns the authoritative severity represented by this definition.
    pub const fn severity(&self) -> DiagnosticSeverity {
        self.severity
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// A renderer-independent compiler diagnostic.
///
/// The model preserves the stable code, severity, source span, optional source
/// path, human-readable message, explanation, and suggested correction. CLI,
/// colored terminal, JSON, and LSP renderers may format this value differently
/// without changing validation semantics.
pub struct Diagnostic {
    code: String,
    severity: DiagnosticSeverity,
    phase: DiagnosticPhase,
    span: SourceSpan,
    source_path: Option<String>,
    message: String,
    explanation: Option<String>,
    suggestion: Option<String>,
    related: Vec<DiagnosticRelatedLocation>,
    fixes: Vec<DiagnosticFix>,
}

impl Diagnostic {
    /// Creates an error diagnostic with no optional explanation or correction.
    pub fn error(code: impl Into<String>, span: SourceSpan, message: impl Into<String>) -> Self {
        Self::new(code, DiagnosticSeverity::Error, span, message)
    }

    /// Creates a warning diagnostic that strict policy may promote to failure.
    pub fn warning(code: impl Into<String>, span: SourceSpan, message: impl Into<String>) -> Self {
        Self::new(code, DiagnosticSeverity::Warning, span, message)
    }

    /// Makes a warning an error, as strict mode requires (ADR-0041: every
    /// warning is an error). An error stays as it is.
    pub const fn promoted_to_error(mut self) -> Self {
        self.severity = DiagnosticSeverity::Error;
        self
    }

    /// Attaches the canonical source path associated with this diagnostic.
    pub fn with_source_path(mut self, path: impl Into<String>) -> Self {
        self.source_path = Some(path.into());
        self
    }

    /// Attaches the compiler phase that produced this diagnostic.
    pub fn with_phase(mut self, phase: DiagnosticPhase) -> Self {
        self.phase = phase;
        self
    }

    /// Attaches a stable explanation of the violated language or architecture
    /// rule.
    pub fn with_explanation(mut self, explanation: impl Into<String>) -> Self {
        self.explanation = Some(explanation.into());
        self
    }

    /// Attaches an actionable correction without changing the diagnostic code.
    pub fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }

    /// Replaces the primary span after a recovery pass has bounded it.
    pub const fn with_span(mut self, span: SourceSpan) -> Self {
        self.span = span;
        self
    }

    /// Attaches a deterministic secondary source location.
    pub fn with_related_location(mut self, location: DiagnosticRelatedLocation) -> Self {
        self.related.push(location);
        self
    }

    /// Attaches one way to correct the program. Two fixes of one diagnostic
    /// are alternatives.
    pub fn with_fix(mut self, fix: DiagnosticFix) -> Self {
        self.fixes.push(fix);
        self
    }

    /// Returns the fixes in the order they were attached.
    pub fn fixes(&self) -> &[DiagnosticFix] {
        &self.fixes
    }

    /// Returns the stable diagnostic code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Returns the validation severity.
    pub const fn severity(&self) -> DiagnosticSeverity {
        self.severity
    }

    /// Returns the compiler phase that produced this diagnostic.
    pub const fn phase(&self) -> DiagnosticPhase {
        self.phase
    }

    /// Returns the half-open byte span in the original source.
    pub const fn span(&self) -> SourceSpan {
        self.span
    }

    /// Returns the optional canonical source path.
    pub fn source_path(&self) -> Option<&str> {
        self.source_path.as_deref()
    }

    /// Returns the primary human-readable message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Returns the optional explanation of the violated rule.
    pub fn explanation(&self) -> Option<&str> {
        self.explanation.as_deref()
    }

    /// Returns the optional actionable correction.
    pub fn suggestion(&self) -> Option<&str> {
        self.suggestion.as_deref()
    }

    /// Returns secondary source locations in stable insertion order.
    pub fn related_locations(&self) -> &[DiagnosticRelatedLocation] {
        &self.related
    }

    pub(crate) fn with_localized_locations(
        mut self,
        source_path: Option<String>,
        span: SourceSpan,
        related: Vec<DiagnosticRelatedLocation>,
        fixes: Vec<DiagnosticFix>,
    ) -> Self {
        self.source_path = source_path;
        self.span = span;
        self.related = related;
        self.fixes = fixes;
        self
    }

    fn new(
        code: impl Into<String>,
        severity: DiagnosticSeverity,
        span: SourceSpan,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity,
            phase: DiagnosticPhase::Unclassified,
            span,
            source_path: None,
            message: message.into(),
            explanation: None,
            suggestion: None,
            related: Vec::new(),
            fixes: Vec::new(),
        }
    }
}

/// Sorts diagnostics by stable source identity, location, phase, and code.
///
/// The message is used only as a final tie-breaker so repeated diagnostics
/// with identical primary metadata still have a deterministic order.
pub fn sort_diagnostics(diagnostics: &mut [Diagnostic]) {
    diagnostics.sort_by(|left, right| {
        left.source_path()
            .cmp(&right.source_path())
            .then(left.span().start.cmp(&right.span().start))
            .then(left.span().end.cmp(&right.span().end))
            .then(left.phase().cmp(&right.phase()))
            .then(left.code().cmp(right.code()))
            .then(left.message().cmp(right.message()))
    });
}

/// Rejects duplicate diagnostic codes and contradictory severity metadata.
///
/// A batch is valid only when every stable code has exactly one severity. The
/// function does not sort or mutate the caller's diagnostics.
pub fn validate_diagnostic_catalog(
    definitions: &[DiagnosticDefinition],
) -> Result<(), DiagnosticCatalogError> {
    let mut severities = BTreeMap::new();
    for definition in definitions {
        let code = definition.code().to_owned();
        let Some(previous) = severities.insert(code.clone(), definition.severity()) else {
            continue;
        };
        if previous == definition.severity() {
            return Err(DiagnosticCatalogError::DuplicateCode { code });
        }
        return Err(DiagnosticCatalogError::ContradictorySeverity {
            code,
            first: previous,
            second: definition.severity(),
        });
    }
    Ok(())
}
