//! What a `case` guard does to the participants held outside it (ADR-0016).
//!
//! A guard only observes (REQ-OWN-0011). The rule is judged where the
//! analyzer changes a state, not by the kind of expression that is written:
//! while a guard is analysed, every change of the ownership of a binding and
//! of its access and every assignment is reported here, so it holds for the
//! whole expression of the guard, at any depth and in every position, the
//! blocks of a conditional value included.

use crate::ast::{Expr, Place};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{GuardAction, GuardFault, SemanticError, SemanticErrorKind};
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition};

/// The guard that is being analysed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GuardWatch {
    /// The number of bindings declared before the guard. They are held
    /// outside it; a binding declared later is the guard's own.
    held_outside: usize,
    /// The first binding held outside the guard that the guard handed over,
    /// released, assigned to or lent, what it did to it and where.
    fault: Option<(usize, GuardAction, SourceSpan)>,
    /// The number of releases that the short forms of the conditionals before
    /// the guard mean (ADR-0153).
    releases_before: usize,
}

impl Analyzer {
    /// Begins the watch of a guard and returns the watch of the guard around
    /// it, which `end_guard_watch` takes back.
    pub(in crate::semantic::patterns) fn begin_guard_watch(&mut self) -> Option<GuardWatch> {
        let held_outside = self.model.bindings.len();
        let releases_before = self.arm_releases.len();
        self.guard_watch.replace(GuardWatch { held_outside, fault: None, releases_before })
    }

    /// Ends the watch of a guard, with the watch `outer` of the guard around
    /// it in force again.
    /// REQ-OWN-0011, BUG-0287: a guard that handed over, released, assigned to
    /// or lent a participant held outside it is rejected (`E1062`), at the
    /// place where it did so; the error names the participant and what the
    /// guard did to it. A release that the short form of a conditional inside
    /// such a guard means follows from that hand-over and is not written: the
    /// fault is the hand-over the program wrote.
    pub(in crate::semantic::patterns) fn end_guard_watch(
        &mut self,
        outer: Option<GuardWatch>,
    ) -> Result<(), SemanticError> {
        let watch = std::mem::replace(&mut self.guard_watch, outer);
        let Some(GuardWatch { fault: Some((binding, action, span)), releases_before, .. }) = watch
        else {
            return Ok(());
        };
        self.arm_releases.truncate(releases_before);
        let name = self.model.bindings[binding].name.clone();
        Err(SemanticError { kind: SemanticErrorKind::Guard(GuardFault { action, name }), span })
    }

    /// REQ-OWN-0011, BUG-0287: a binding held outside a guard that is moved,
    /// released or given a new value while the guard is analysed is a fault
    /// of the guard. A restore or a join of the paths of a conditional inside
    /// the guard is not: it only follows what the paths did. A move hands the
    /// participant over, a `drop` releases it, and a value that takes the
    /// place of the one it held or left is an assignment.
    pub(in crate::semantic) fn note_guard_ownership(&mut self, index: usize, change: &Transition) {
        let action = match (change.kind, &change.cause) {
            (OwnershipEventKind::Moved, _) => GuardAction::HandsOver,
            (OwnershipEventKind::Dropped, OwnershipCause::ExplicitDrop) => GuardAction::Releases,
            (OwnershipEventKind::Dropped | OwnershipEventKind::Reinitialized, _) => {
                GuardAction::AssignsTo
            }
            _ => return,
        };
        self.note_guard_change(index, action, change.span);
    }

    /// REQ-OWN-0011, BUG-0287: an `ins` loan of a binding held outside a guard,
    /// of a field or of an element of it, that begins while the guard is
    /// analysed is a fault of the guard: the verb that borrows the participant
    /// may change it, and the guard would leave it changed for the arms and
    /// the code behind the `case`. Every loan is recorded as a change of
    /// access, whatever takes it: a verb, a role method or a method of a
    /// `perform`, at any depth of the guard. A view that begins or ends, and a
    /// loan that ends, only observe.
    pub(in crate::semantic) fn note_guard_access(&mut self, index: usize, change: &Transition) {
        if change.kind == OwnershipEventKind::Loaned {
            self.note_guard_change(index, GuardAction::Lends, change.span);
        }
    }

    /// REQ-OWN-0011, BUG-0287: an intrinsic that takes the place `lent` with
    /// `ins` (`append`, `place`) changes it in place and writes no loan
    /// record, so it tells the watch itself: in a guard, the binding that
    /// holds the place is lent as it is to a verb.
    pub(in crate::semantic) fn note_guard_intrinsic_loan(&mut self, lent: &Expr, span: SourceSpan) {
        if let Some(index) = self.root_binding_index(lent) {
            self.note_guard_change(index, GuardAction::Lends, span);
        }
    }

    /// REQ-OWN-0011: an assignment in a guard to a binding held outside it, to
    /// a field or to an element of one, is a fault of the guard, whatever the
    /// type of the value: a scalar that the guard changes is changed for the
    /// arms behind the guard too.
    pub(in crate::semantic) fn note_guard_assignment(&mut self, target: &Place) {
        let mut place = target;
        let name = loop {
            match place {
                Place::Binding { name, .. } => break name,
                Place::Field { object, .. } => place = object,
                Place::Index { target, .. } => place = target,
            }
        };
        // The lookup of `binding` would count as a use of the name.
        let declared = self.scopes.iter().rev().find_map(|scope| scope.bindings.get(name));
        if let Some(index) = declared.copied() {
            self.note_guard_change(index, GuardAction::AssignsTo, target.span());
        }
    }

    /// Keeps the first change of a binding held outside the guard that is
    /// being analysed.
    fn note_guard_change(&mut self, index: usize, action: GuardAction, span: SourceSpan) {
        if let Some(watch) = &mut self.guard_watch
            && index < watch.held_outside
            && watch.fault.is_none()
        {
            watch.fault = Some((index, action, span));
        }
    }
}
