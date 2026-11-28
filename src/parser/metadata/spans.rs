use crate::ast::MetaAttribute;
use crate::lexer::SourceSpan;
use crate::parser::{ParseError, Parser};

impl Parser {
    /// Span of the `meta` line of the first attribute matching `is_offending`,
    /// or the next token when the group has no recorded span for it.
    pub(in crate::parser) fn metadata_attribute_span(
        &self,
        metadata: &[MetaAttribute],
        is_offending: impl Fn(&MetaAttribute) -> bool,
    ) -> SourceSpan {
        metadata
            .iter()
            .position(is_offending)
            .and_then(|index| self.metadata_line_span(metadata, index))
            .unwrap_or_else(|| self.metadata_span())
    }

    /// Rejects a duplicated attribute and points at the `meta` line that
    /// repeats it.
    pub(in crate::parser) fn reject_duplicate_metadata(
        &self,
        metadata: &[MetaAttribute],
    ) -> Result<(), ParseError> {
        self.check_duplicate_metadata(metadata).map_err(|error| {
            let repeated = (1..=metadata.len())
                .find(|length| self.check_duplicate_metadata(&metadata[..*length]).is_err())
                .and_then(|length| self.metadata_line_span(metadata, length - 1));
            ParseError { span: repeated.unwrap_or(error.span), ..error }
        })
    }

    fn metadata_line_span(&self, metadata: &[MetaAttribute], index: usize) -> Option<SourceSpan> {
        if self.metadata_spans.len() != metadata.len() {
            return None;
        }
        self.metadata_spans.get(index).copied()
    }
}
