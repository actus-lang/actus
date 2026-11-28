use crate::lexer::SourceSpan;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// Whether a tool may apply a fix without a person or an agent looking at it.
pub enum FixApplicability {
    /// Applying the fix cannot change what the program means, so a tool may
    /// apply it automatically.
    Safe,
    /// The fix changes behavior or removes code, so a person or an agent must
    /// look at it before it is applied.
    Review,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// One text replacement of a fix: the bytes of `span` become `replacement`.
///
/// An empty span is an insertion and an empty replacement is a deletion.
pub struct FixEdit {
    source_path: Option<String>,
    span: SourceSpan,
    replacement: String,
}

impl FixEdit {
    /// Creates an edit. `source_path` is `None` for the diagnostic's own file.
    pub fn new(
        source_path: Option<String>,
        span: SourceSpan,
        replacement: impl Into<String>,
    ) -> Self {
        Self { source_path, span, replacement: replacement.into() }
    }

    /// Returns the edited file, or `None` for the diagnostic's own file.
    pub fn source_path(&self) -> Option<&str> {
        self.source_path.as_deref()
    }

    /// Returns the replaced byte range of the source as the diagnostic saw it.
    pub const fn span(&self) -> SourceSpan {
        self.span
    }

    /// Returns the text that replaces the span.
    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    const fn is_insertion(&self) -> bool {
        self.span.start == self.span.end
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// A violation of the rules that make the edits of one fix applicable
/// without recomputing offsets (ADR-0127).
pub enum FixError {
    /// A fix needs at least one edit.
    NoEdits,
    /// A span ends before it starts.
    InvertedSpan,
    /// Two edits of the same file replace overlapping bytes.
    OverlappingEdits,
    /// Two insertions of the same file share one position.
    SharedInsertionPoint,
}

impl std::fmt::Display for FixError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::NoEdits => "a fix needs at least one edit",
            Self::InvertedSpan => "an edit span ends before it starts",
            Self::OverlappingEdits => "two edits of one fix overlap in the same file",
            Self::SharedInsertionPoint => "two insertions of one fix share a position",
        })
    }
}

impl std::error::Error for FixError {}

#[derive(Clone, Debug, Eq, PartialEq)]
/// One way to correct a program: a title and edits that apply together.
///
/// Every span refers to the source as the diagnostic saw it. The edits of
/// one file never overlap, two insertions never share a position, and the
/// edits are sorted by file and then by span start, so a tool applies them
/// from the last to the first. Two fixes of one diagnostic are alternatives.
pub struct DiagnosticFix {
    title: String,
    applicability: FixApplicability,
    edits: Vec<FixEdit>,
}

impl DiagnosticFix {
    /// Builds a fix, sorting `edits` and rejecting a set that cannot be
    /// applied from the last to the first.
    ///
    /// A violation is an error value, not a panic: a producer that builds a
    /// fix from compiler data must be able to drop a doubtful fix and still
    /// report the diagnostic itself.
    pub fn new(
        title: impl Into<String>,
        applicability: FixApplicability,
        mut edits: Vec<FixEdit>,
    ) -> Result<Self, FixError> {
        if edits.is_empty() {
            return Err(FixError::NoEdits);
        }
        if edits.iter().any(|edit| edit.span.end < edit.span.start) {
            return Err(FixError::InvertedSpan);
        }
        edits.sort_by(|left, right| {
            left.source_path
                .cmp(&right.source_path)
                .then(left.span.start.cmp(&right.span.start))
                .then(left.span.end.cmp(&right.span.end))
        });
        check_applicable(&edits)?;
        Ok(Self { title: title.into(), applicability, edits })
    }

    /// Returns the short imperative title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns whether a tool may apply the fix on its own.
    pub const fn applicability(&self) -> FixApplicability {
        self.applicability
    }

    /// Returns the edits, sorted by file and span start.
    pub fn edits(&self) -> &[FixEdit] {
        &self.edits
    }
}

/// Checks neighbouring edits of the same file: after sorting, overlap or a
/// shared insertion point can only happen between neighbours.
fn check_applicable(edits: &[FixEdit]) -> Result<(), FixError> {
    for pair in edits.windows(2) {
        let (left, right) = (&pair[0], &pair[1]);
        if left.source_path != right.source_path {
            continue;
        }
        if left.is_insertion() && right.is_insertion() && left.span.start == right.span.start {
            return Err(FixError::SharedInsertionPoint);
        }
        if right.span.start < left.span.end {
            return Err(FixError::OverlappingEdits);
        }
    }
    Ok(())
}
