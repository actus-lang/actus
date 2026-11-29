//! The bindings in view at a place of a source file.
//!
//! The analyzer records, for each binding, its declaration and the ordered
//! events that change its ownership or access state (ADR-0128). A lookup
//! reports the state each binding has at the place asked about, which is the
//! state after the last event that starts at or before the place, with that
//! event.
#![cfg_attr(not(test), expect(dead_code, reason = "the agent server is the first caller"))]

use std::path::Path;

use crate::ast::Role;
use crate::lexer::SourceSpan;
use crate::semantic::{
    AccessState, BindingFact, OwnershipCause, OwnershipEventKind, OwnershipState, SemanticFacts,
};
use crate::source_map::canonical_path;

use super::project_facts::{FileFacts, ProjectFacts};

/// One binding in view at the place asked about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BindingReport {
    pub(crate) name: String,
    pub(crate) role: Role,
    pub(crate) type_name: String,
    /// The ownership state at the queried place.
    pub(crate) ownership: OwnershipState,
    /// The access state at the queried place.
    pub(crate) access: AccessState,
    /// The event that put the binding in that state; `None` when the binding
    /// still has the state of its declaration.
    pub(crate) changed_by: Option<StateChange>,
    /// The declaration, as a byte range of the file's text.
    pub(crate) span: SourceSpan,
    /// The 1-based line and 1-based character column where the declaration
    /// starts.
    pub(crate) line: usize,
    pub(crate) column: usize,
}

/// The event that last changed a binding before the queried place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StateChange {
    pub(crate) kind: OwnershipEventKind,
    pub(crate) cause: OwnershipCause,
    /// The 1-based line and 1-based character column where the event's
    /// construct starts.
    pub(crate) line: usize,
    pub(crate) column: usize,
}

/// Why a lookup has no answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BindingLookupError {
    /// The analysis produced no facts for the file.
    UnknownFile,
    /// The line, or the column, is zero or past the end of the file or line.
    OutOfRange,
}

impl ProjectFacts {
    /// The facts of `path`, as given: relative or absolute, compared by
    /// canonical path.
    pub(crate) fn file(&self, path: &Path) -> Option<&FileFacts> {
        let wanted = canonical_path(path);
        self.files.iter().find(|file| canonical_path(&file.path) == wanted)
    }

    /// The bindings in view at the 1-based `line` of `path`, or at its 1-based
    /// character `column` when given, in declaration order.
    ///
    /// A binding is in view when its declaration starts at or before the
    /// place and the place lies inside the binding's scope. The scope is the
    /// smallest block scope the analyzer recorded around the declaration, or
    /// the whole verb for a parameter; a loop or pattern binding declared in a
    /// header is attributed to the scope that encloses the header. Without a
    /// column the place is the end of the line.
    ///
    /// The state of each binding is its state at the place, with the event
    /// that caused it; see [`BindingReport`].
    pub(crate) fn bindings_at(
        &self,
        path: &Path,
        line: usize,
        column: Option<usize>,
    ) -> Result<Vec<BindingReport>, BindingLookupError> {
        let file = self.file(path).ok_or(BindingLookupError::UnknownFile)?;
        let place = place_offset(&file.source, line, column)?;
        let mut visible = file
            .facts
            .bindings
            .iter()
            .filter(|binding| {
                binding.span.start <= place && scope_contains(&file.facts, binding, place)
            })
            .collect::<Vec<_>>();
        visible.sort_by_key(|binding| (binding.span.start, binding.index));
        Ok(visible.into_iter().map(|binding| report(&file.source, binding, place)).collect())
    }
}

/// The byte offset of `line` and `column` in `source`. A column past the end
/// of the line is out of range; without a column the offset is the line's end.
fn place_offset(
    source: &str,
    line: usize,
    column: Option<usize>,
) -> Result<usize, BindingLookupError> {
    let start = line
        .checked_sub(1)
        .and_then(|index| line_starts(source).nth(index))
        .ok_or(BindingLookupError::OutOfRange)?;
    let text = source[start..].split('\n').next().unwrap_or_default();
    let Some(column) = column else { return Ok(start + text.len()) };
    let characters = column.checked_sub(1).ok_or(BindingLookupError::OutOfRange)?;
    match text.char_indices().map(|(offset, _)| offset).chain([text.len()]).nth(characters) {
        Some(offset) => Ok(start + offset),
        None => Err(BindingLookupError::OutOfRange),
    }
}

/// The byte offset at which each line of `source` starts. A text that ends in
/// a newline has a last, empty line.
fn line_starts(source: &str) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain(source.match_indices('\n').map(|(offset, _)| offset + 1))
}

/// Whether `place` lies inside the scope of `binding`: the smallest scope
/// record that contains its declaration, or else the verb that contains it.
fn scope_contains(facts: &SemanticFacts, binding: &BindingFact, place: usize) -> bool {
    let declaration = binding.span.start;
    let spans = facts
        .cleanup
        .iter()
        .map(|scope| scope.span)
        .chain(facts.declarations.iter().map(|declaration| declaration.span));
    let innermost = spans
        .filter(|span| span.start <= declaration && declaration <= span.end)
        .min_by_key(|span| span.end - span.start);
    innermost.is_some_and(|span| place <= span.end)
}

fn report(source: &str, binding: &BindingFact, place: usize) -> BindingReport {
    let (line, column) = crate::diagnostics::line_column(source, binding.span.start);
    let at_place = binding.state_at(place);
    let changed_by = at_place.event.map(|event| {
        let (line, column) = crate::diagnostics::line_column(source, event.span.start);
        StateChange { kind: event.kind, cause: event.cause.clone(), line, column }
    });
    BindingReport {
        name: binding.name.clone(),
        role: binding.role.clone(),
        type_name: binding.type_name.clone(),
        ownership: at_place.ownership,
        access: at_place.access,
        changed_by,
        span: binding.span,
        line,
        column,
    }
}
