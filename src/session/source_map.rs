use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::diagnostics::{Diagnostic, DiagnosticFix, DiagnosticRelatedLocation, FixEdit};
use crate::lexer::SourceSpan;

#[derive(Clone, Debug, Default)]
pub(crate) struct SourceMap {
    files: Vec<SourceFile>,
    next_offset: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct SourceFile {
    path: PathBuf,
    identity: PathBuf,
    source: String,
    base: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceLocation {
    pub(crate) path: PathBuf,
    pub(crate) source: String,
    pub(crate) span: SourceSpan,
}

#[derive(Clone, Debug)]
pub(crate) struct SharedSourceMap(Arc<Mutex<SourceMap>>);

impl PartialEq for SharedSourceMap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SharedSourceMap {}

impl SharedSourceMap {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(SourceMap::default())))
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, SourceMap> {
        self.0.lock().expect("source map lock poisoned")
    }
}

impl SourceMap {
    pub(crate) fn register(&mut self, path: impl Into<PathBuf>, source: &str) -> usize {
        let path = path.into();
        let identity = canonical_path(&path);
        // A changed source for the same canonical path is a new revision with
        // its own base, so spans produced from earlier revisions stay valid.
        if let Some(file) =
            self.files.iter().find(|file| file.identity == identity && file.source == source)
        {
            return file.base;
        }
        let base = self.next_offset.max(1);
        self.next_offset = base.saturating_add(source.len()).saturating_add(1);
        self.files.push(SourceFile { path, identity, source: source.to_owned(), base });
        base
    }

    /// The source registered for `path`, when that file was read.
    pub(crate) fn source_of(&self, path: &std::path::Path) -> Option<&str> {
        let identity = canonical_path(path);
        self.files.iter().rev().find(|file| file.identity == identity).map(|file| &*file.source)
    }

    pub(crate) fn localize(
        &self,
        diagnostic: &Diagnostic,
    ) -> Option<(PathBuf, String, Diagnostic)> {
        let primary = self.location(diagnostic.span())?;
        let related = diagnostic
            .related_locations()
            .iter()
            .map(|location| {
                if let Some(mapped) = self.location(location.span()) {
                    DiagnosticRelatedLocation::new(
                        Some(mapped.path.display().to_string()),
                        mapped.span,
                        location.message(),
                    )
                } else {
                    location.clone()
                }
            })
            .collect();
        let path = primary.path.clone();
        let source = primary.source.clone();
        let localized = diagnostic.clone().with_localized_locations(
            Some(path.display().to_string()),
            primary.span,
            related,
            self.localize_fixes(diagnostic),
        );
        Some((path, source, localized))
    }

    /// The fixes of `diagnostic` with their edit spans made file-local, like
    /// the primary span. An edit without a path is in the diagnostic's own
    /// file and keeps no path; an edit that names a file is mapped like a
    /// related location. A fix whose mapped edits break the application
    /// rules is dropped, because a wrong edit is worse than none.
    fn localize_fixes(&self, diagnostic: &Diagnostic) -> Vec<DiagnosticFix> {
        let localize_edit = |edit: &FixEdit| match self.location(edit.span()) {
            Some(mapped) => {
                let path = edit.source_path().map(|_| mapped.path.display().to_string());
                FixEdit::new(path, mapped.span, edit.replacement())
            }
            None => edit.clone(),
        };
        diagnostic
            .fixes()
            .iter()
            .filter_map(|fix| {
                let edits = fix.edits().iter().map(localize_edit).collect();
                DiagnosticFix::new(fix.title(), fix.applicability(), edits).ok()
            })
            .collect()
    }

    pub(crate) fn location(&self, span: SourceSpan) -> Option<SourceLocation> {
        self.files.iter().rev().find_map(|file| {
            let local_start = span.start.checked_sub(file.base)?;
            if local_start > file.source.len() {
                return None;
            }
            let local_end = span.end.saturating_sub(file.base).min(file.source.len());
            Some(SourceLocation {
                path: file.path.clone(),
                source: file.source.clone(),
                span: SourceSpan::new(local_start, local_end.max(local_start)),
            })
        })
    }

    /// The file whose bytes contain `offset` (a global offset): its path, the
    /// global offset at which it starts and its text. A span of that file is
    /// file-local once this start is subtracted.
    pub(crate) fn file_containing(&self, offset: usize) -> Option<(&std::path::Path, usize, &str)> {
        self.files
            .iter()
            .rev()
            .find(|file| {
                offset.checked_sub(file.base).is_some_and(|local| local <= file.source.len())
            })
            .map(|file| (file.path.as_path(), file.base, file.source.as_str()))
    }

    /// The file, 1-based line and 1-based character column where `span`
    /// starts, without copying the file's source.
    pub(crate) fn line_column(&self, span: SourceSpan) -> Option<(PathBuf, usize, usize)> {
        let file = self.files.iter().rev().find(|file| {
            span.start.checked_sub(file.base).is_some_and(|offset| offset <= file.source.len())
        })?;
        let offset = span.start - file.base;
        let before = file.source.get(..offset)?;
        let line_start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let line = before.matches('\n').count() + 1;
        let column = before[line_start..].chars().count() + 1;
        Some((file.path.clone(), line, column))
    }
}

pub(crate) fn canonical_path(path: &std::path::Path) -> PathBuf {
    let path = path.to_owned();
    if let Ok(path) = std::fs::canonicalize(&path) {
        return path;
    }
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir().map_or(path.clone(), |directory| directory.join(path))
    }
}

#[cfg(test)]
mod tests {
    use super::SourceMap;
    use crate::lexer::SourceSpan;

    #[test]
    fn separates_eof_from_the_next_file() {
        let mut map = SourceMap::default();
        let first = map.register("source-map-first.act", "ab");
        let second = map.register("source-map-second.act", "cd");

        assert_eq!(second, first + 3);
        assert_eq!(map.location(SourceSpan::new(first + 2, first + 2)).unwrap().source, "ab");
        assert_eq!(map.location(SourceSpan::new(second, second)).unwrap().source, "cd");
    }

    #[test]
    fn reports_lines_and_character_columns() {
        let mut map = SourceMap::default();
        map.register("source-map-first-lines.act", "one");
        let base = map.register("source-map-lines.act", "ab\nä x\n");

        let (path, line, column) = map.line_column(SourceSpan::new(base + 6, base + 7)).unwrap();
        assert!(path.ends_with("source-map-lines.act"));
        assert_eq!((line, column), (2, 3));
        assert_eq!(map.line_column(SourceSpan::new(base, base)).unwrap().1, 1);
    }

    #[test]
    fn canonical_relative_and_absolute_paths_share_a_base() {
        let mut map = SourceMap::default();
        let relative = std::path::PathBuf::from("source-map-canonical.act");
        let absolute = std::env::current_dir().unwrap().join(&relative);

        let first = map.register(&relative, "source");
        let second = map.register(absolute, "source");

        assert_eq!(first, second);
    }

    #[test]
    fn localizes_primary_and_related_locations() {
        let mut map = SourceMap::default();
        let first = map.register("source-map-related-first.act", "first");
        let second = map.register("source-map-related-second.act", "second");
        let diagnostic = crate::diagnostics::Diagnostic::error(
            crate::diagnostics::DiagnosticCode::MODULE_DUPLICATE_DECLARATION.as_str(),
            SourceSpan::new(second, second + 1),
            "duplicate declaration",
        )
        .with_related_location(crate::diagnostics::DiagnosticRelatedLocation::new(
            None,
            SourceSpan::new(first, first + 1),
            "first declaration",
        ));

        let (path, source, localized) = map.localize(&diagnostic).unwrap();
        assert!(path.ends_with("source-map-related-second.act"));
        assert_eq!(source, "second");
        assert_eq!(localized.span(), SourceSpan::new(0, 1));
        assert!(
            localized.related_locations()[0]
                .source_path()
                .unwrap()
                .ends_with("source-map-related-first.act")
        );
        assert_eq!(localized.related_locations()[0].span(), SourceSpan::new(0, 1));
    }

    #[test]
    fn localizes_the_edits_of_a_fix_like_the_primary_span() {
        use crate::diagnostics::{Diagnostic, DiagnosticFix, FixApplicability, FixEdit};
        let mut map = SourceMap::default();
        let first = map.register("source-map-fix-first.act", "first");
        let second = map.register("source-map-fix-second.act", "second");
        let fix = DiagnosticFix::new(
            "rename",
            FixApplicability::Safe,
            vec![
                FixEdit::new(None, SourceSpan::new(second + 2, second + 4), "xx"),
                FixEdit::new(None, SourceSpan::new(second + 6, second + 6), "!"),
                FixEdit::new(Some("elsewhere".to_owned()), SourceSpan::new(first, first + 1), ""),
            ],
        )
        .unwrap();
        let diagnostic = Diagnostic::error(
            crate::diagnostics::DiagnosticCode::UNKNOWN_PARAMETER.as_str(),
            SourceSpan::new(second, second + 1),
            "m",
        )
        .with_fix(fix);

        let (_, _, localized) = map.localize(&diagnostic).unwrap();
        let edits = localized.fixes()[0].edits();
        assert_eq!(edits[0].source_path(), None);
        assert_eq!(edits[0].span(), SourceSpan::new(2, 4));
        assert_eq!(edits[1].span(), SourceSpan::new(6, 6));
        assert!(edits[2].source_path().unwrap().ends_with("source-map-fix-first.act"));
        assert_eq!(edits[2].span(), SourceSpan::new(0, 1));
    }
}
