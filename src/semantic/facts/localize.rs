//! Splitting the facts of a multi-file analysis into file-local facts.
//!
//! A compilation session numbers the bytes of all its files in one range, so
//! the spans of an analysis that covers several files are global. Splitting
//! gives each file the facts that lie in it, with spans relative to the start
//! of that file.

use crate::lexer::SourceSpan;
use crate::semantic::{
    ArgumentRoleFact, BorrowRecord, ConditionalFact, ExclusiveLoan, LiteralFact, ScopeCleanup,
};
use crate::target::TargetSpec;

use super::bindings::BindingFact;
use super::collect::SemanticFacts;
use super::declarations::DeclarationFact;
use super::layouts::{PackFact, SerializationFact, SerializationSectionFact};
use super::target_facts::TargetFacts;

/// A fact that lies in one file: `primary_span` says which, and `rebase`
/// makes every span of the fact relative to the file's start.
trait FileLocal: Clone {
    fn primary_span(&self) -> SourceSpan;
    fn rebase(&mut self, base: usize);
}

fn rebased(span: &mut SourceSpan, base: usize) {
    *span = SourceSpan::new(span.start.saturating_sub(base), span.end.saturating_sub(base));
}

impl FileLocal for BindingFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
        for event in &mut self.history {
            rebased(&mut event.span, base);
        }
    }
}

impl FileLocal for ArgumentRoleFact {
    fn primary_span(&self) -> SourceSpan {
        self.call_span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.call_span, base);
        rebased(&mut self.argument_span, base);
    }
}

impl FileLocal for BorrowRecord {
    fn primary_span(&self) -> SourceSpan {
        self.origin_span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.origin_span, base);
    }
}

impl FileLocal for ExclusiveLoan {
    fn primary_span(&self) -> SourceSpan {
        self.origin_span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.origin_span, base);
    }
}

impl FileLocal for ScopeCleanup {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
    }
}

impl FileLocal for LiteralFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
    }
}

impl FileLocal for ConditionalFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
        rebased(&mut self.condition_span, base);
    }
}

impl FileLocal for PackFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
        for field in &mut self.fields {
            rebased(&mut field.span, base);
        }
    }
}

impl FileLocal for SerializationFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
        for section in &mut self.sections {
            match section {
                SerializationSectionFact::Version { span, .. }
                | SerializationSectionFact::Payload { span, .. }
                | SerializationSectionFact::Checksum { span, .. } => rebased(span, base),
            }
        }
    }
}

impl FileLocal for DeclarationFact {
    fn primary_span(&self) -> SourceSpan {
        self.span
    }
    fn rebase(&mut self, base: usize) {
        rebased(&mut self.span, base);
        if let Some(contract) = &mut self.contract {
            rebased(&mut contract.span, base);
            for section in &mut contract.sections {
                rebased(&mut section.span, base);
            }
        }
    }
}

impl SemanticFacts {
    /// Splits the facts by the file each one lies in. `locate` maps the start
    /// of a fact's primary span to the file it lies in and the offset at which
    /// that file starts, or to `None` when no file contains it; such a fact is
    /// left out. Every span of a returned fact is relative to its file's
    /// start. Files come in the order their first fact appears, and each file
    /// repeats the target facts.
    ///
    /// Spans other than the primary one are assumed to lie in the same file:
    /// a binding, literal or call is never split over two files.
    pub fn split_by_file<K: Eq>(
        &self,
        locate: impl Fn(SourceSpan) -> Option<(K, usize)>,
    ) -> Vec<(K, Self)> {
        let mut split = FileSplit { target: &self.target, locate, files: Vec::new() };
        split.route(&self.bindings, |facts| &mut facts.bindings);
        split.route(&self.argument_roles, |facts| &mut facts.argument_roles);
        split.route(&self.borrows, |facts| &mut facts.borrows);
        split.route(&self.loans, |facts| &mut facts.loans);
        split.route(&self.cleanup, |facts| &mut facts.cleanup);
        split.route(&self.literals, |facts| &mut facts.literals);
        split.route(&self.conditionals, |facts| &mut facts.conditionals);
        split.route(&self.packs, |facts| &mut facts.packs);
        split.route(&self.serializations, |facts| &mut facts.serializations);
        split.route(&self.declarations, |facts| &mut facts.declarations);
        split.files
    }
}

/// The files found so far while the facts of one analysis are split.
struct FileSplit<'a, K, L> {
    target: &'a TargetFacts,
    locate: L,
    files: Vec<(K, SemanticFacts)>,
}

impl<K: Eq, L: Fn(SourceSpan) -> Option<(K, usize)>> FileSplit<'_, K, L> {
    /// Adds each fact of `facts` to the list `field` names of the file it lies
    /// in, rebased to that file.
    fn route<T: FileLocal>(&mut self, facts: &[T], field: fn(&mut SemanticFacts) -> &mut Vec<T>) {
        for fact in facts {
            let Some((key, base)) = (self.locate)(fact.primary_span()) else { continue };
            let mut local = fact.clone();
            local.rebase(base);
            let index = self.file_index(key);
            field(&mut self.files[index].1).push(local);
        }
    }

    fn file_index(&mut self, key: K) -> usize {
        if let Some(index) = self.files.iter().position(|(known, _)| *known == key) {
            return index;
        }
        self.files.push((key, SemanticFacts::without_facts(self.target.clone())));
        self.files.len() - 1
    }
}

impl SemanticFacts {
    /// The facts of a file that has none: only the target.
    pub fn empty(target: &TargetSpec) -> Self {
        Self::without_facts(TargetFacts::from_target(target))
    }

    fn without_facts(target: TargetFacts) -> Self {
        Self {
            target,
            bindings: Vec::new(),
            argument_roles: Vec::new(),
            borrows: Vec::new(),
            loans: Vec::new(),
            cleanup: Vec::new(),
            literals: Vec::new(),
            conditionals: Vec::new(),
            packs: Vec::new(),
            serializations: Vec::new(),
            declarations: Vec::new(),
        }
    }
}
