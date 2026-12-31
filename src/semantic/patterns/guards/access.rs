use crate::ast::{Argument, Expr, HeldType, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::{NamedByForm, VerbSignature, written_receiver};
use crate::semantic::errors::{SemanticError, SemanticErrorKind, SilentGuard};
use crate::semantic::history::{OwnershipCause, OwnershipEventKind, Transition, end_of};

/// REQ-OWN-0126: a guard answers with a `Bool`. One with a part that leaves the verb or the loop
/// on every path gives no answer.
fn reject_silent_guard(guard: &Expr) -> Result<(), SemanticError> {
    let Some(part) = guard.leaving_part() else { return Ok(()) };
    let construct = if matches!(part, Expr::If { .. }) { "if" } else { "case" };
    Err(SemanticError {
        kind: SemanticErrorKind::GuardNeverAnswers(SilentGuard { construct }),
        span: crate::semantic::analyzer::expression_span(part),
    })
}

impl Analyzer {
    /// REQ-TYPE-0001: the guard must have type `Bool`. REQ-OWN-0012: the binding states are
    /// restored after the guard, whatever its result.
    /// REQ-OWN-0011, BUG-0287: the guard is analysed under a watch, and a guard that handed over,
    /// released or changed a participant held outside it is rejected before anything that
    /// follows from the change is reported. What the restore undoes is therefore only what the
    /// guard observed.
    pub(in crate::semantic::patterns) fn validate_case_guard(
        &mut self,
        guard: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let state = self.snapshot_binding_states();
        let guard_end = Transition::new(
            OwnershipEventKind::Restored,
            OwnershipCause::Guard,
            end_of(crate::semantic::analyzer::expression_span(guard)),
        );
        self.validate_guard_access(guard)?;
        let outer = self.begin_guard_watch();
        let judged = self.visit_consumed_expression(guard);
        self.end_guard_watch(outer)?;
        judged?;
        reject_silent_guard(guard)?;
        self.restore_binding_states(&state, &guard_end);
        if !self.type_of(guard).is_some_and(HeldType::is_bool) {
            let found = self.found_name(guard);
            return Err(SemanticError {
                kind: SemanticErrorKind::GuardTypeMismatch { found },
                span,
            });
        }
        Ok(())
    }

    /// REQ-OWN-0011, REQ-VIEW-0008: a guard reads bindings only and cannot move or change one.
    /// This is the judgement of the forms that are written as the guard and as the operands of
    /// its operators; what the guard does at any depth is judged by the watch of
    /// `validate_case_guard`. A constructor without a payload, such as `Mode.Idle`, names a value and is accepted; one
    /// with a payload is rejected (BUG-0166). A dotted call in a guard was reported with `E1152`
    /// before the analysis (REQ-TYPE-0016).
    fn validate_guard_access(&self, expression: &Expr) -> Result<(), SemanticError> {
        match expression {
            Expr::Identifier { name, span, .. } => {
                let Some(index) = self.participant(name, *span)? else { return Ok(()) };
                if self.model.bindings[index].ownership.is_live() {
                    Ok(())
                } else {
                    Err(SemanticError {
                        kind: SemanticErrorKind::InvalidGuardAccess { name: name.clone() },
                        span: *span,
                    })
                }
            }
            // What a guard makes and reads a field of has its type once the call is judged: the visit
            // of the guard judges the field, and the watch what the call does.
            Expr::FieldAccess { .. } if Self::reads_temporary(expression) => Ok(()),
            Expr::FieldAccess { object, field, span, .. } => {
                self.validate_field_access(object, field, *span)?;
                self.ensure_field_access_readable(object, field, *span)
            }
            Expr::Grouping { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Cast { expression, .. } => self.validate_guard_access(expression),
            Expr::Binary { left, right, .. } => self.validate_binary_guard_access(left, right),
            Expr::Call { callee, arguments, .. } => {
                self.validate_guard_call(expression, callee, arguments)
            }
            // A constructor with a payload takes its payload over, which a
            // guard rejects; one without a payload names a value and reads no
            // binding, like a literal.
            Expr::Constructor { variant, arguments, span, .. } if !arguments.is_empty() => {
                Err(self.invalid_guard_access(variant, *span))
            }
            Expr::Constructor { .. } => Ok(()),
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => Ok(()),
            Expr::StructLit { name, span, .. } => Err(self.invalid_guard_access(name, *span)),
            Expr::Index { span, .. } => Err(self.invalid_guard_access("index", *span)),
            Expr::Case { span, .. } => Err(self.invalid_guard_access("case", *span)),
            Expr::If { span, .. } => Err(self.invalid_guard_access("if", *span)),
        }
    }

    /// Accepts a guard call when the callee takes every participant that is held outside the guard
    /// with `abs`, so the call reads and cannot move or change one. A number or a `Bool` that is
    /// handed over by value is no participant, and an owner that the guard makes itself is lost by
    /// nobody outside it.
    /// A call `name(self: ROLE x, ...)` that resolves to a role method is
    /// checked against that method's parameters, as the plain verb is.
    /// REQ-OWN-0011, REQ-VIEW-0008.
    fn validate_guard_call(
        &self,
        call: &Expr,
        callee: &str,
        arguments: &[Argument],
    ) -> Result<(), SemanticError> {
        let judged = self.signatures_named_by(call);
        let Some(signature) = judged.first() else { return Ok(()) };
        let gives = |signature: &VerbSignature| {
            let mut parameters = signature.params.iter();
            parameters.all(|taken| self.guard_may_give(signature, taken, arguments))
        };
        if !judged.iter().all(gives) {
            return Err(self.invalid_guard_access(callee, call.span()));
        }
        for (place, argument) in arguments.iter().enumerate() {
            let taken = signature.parameter_of(place, argument);
            let handed = taken.is_some_and(|(_, role, _)| matches!(role, Role::Erg | Role::Dat));
            match self.fresh_owner_in(&argument.expression).filter(|_| handed) {
                // What a value that the guard builds takes is judged by the watch, as everywhere
                // below the forms that are written as the guard.
                Some(Expr::StructLit { .. } | Expr::Constructor { .. }) => {}
                Some(made) => self.validate_guard_access(made)?,
                None => self.validate_guard_access(&argument.expression)?,
            }
        }
        Ok(())
    }

    /// The signatures that `call` can take, before the visit chooses one: the role method that the
    /// type of the receiver names, or the verb, and every role method of the name when the
    /// receiver offers no type. The error of an ambiguous call belongs to its visit.
    fn signatures_named_by(&self, call: &Expr) -> Vec<VerbSignature> {
        match self.resolve_callee(call, written_receiver(call)) {
            Ok(NamedByForm::Method(method)) => vec![method.into_signature()],
            Ok(NamedByForm::MethodOfJudged(methods)) => methods,
            Ok(NamedByForm::Verb { name, .. }) => vec![self.signatures[&name].clone()],
            Ok(NamedByForm::Action(_) | NamedByForm::Unknown(_)) | Err(_) => Vec::new(),
        }
    }

    /// Whether a guard may give what the parameter `taken` of `signature` takes: a participant
    /// that is observed, a number or a `Bool` by value, or an owner that one of `arguments` makes.
    /// A type parameter is the type of its argument.
    /// REQ-OWN-0011
    fn guard_may_give(
        &self,
        signature: &VerbSignature,
        taken: &(String, Role, TypeName),
        arguments: &[Argument],
    ) -> bool {
        let (name, role, declared) = taken;
        match role {
            Role::Abs => return true,
            Role::Ins => return false,
            Role::Erg | Role::Dat => {}
        }
        let is_type_parameter =
            signature.generic_parameters.iter().any(|known| known.name == declared.name);
        if !is_type_parameter && self.type_is_scalar(declared) {
            return true;
        }
        let given = arguments.iter().enumerate().find(|(place, argument)| {
            signature.parameter_of(*place, argument).is_some_and(|taken| taken.0 == *name)
        });
        given.is_some_and(|(_, Argument { expression, .. })| {
            let number = is_type_parameter
                && self.offered_type(expression).is_some_and(|given| self.type_is_scalar(&given));
            number || self.fresh_owner_in(expression).is_some()
        })
    }

    /// The value that nothing holds when `expression` gives it or a part of it.
    fn fresh_owner_in<'e>(&self, expression: &'e Expr) -> Option<&'e Expr> {
        let mut made = expression.ungrouped();
        while let Expr::FieldAccess { object, .. } = made {
            made = object.ungrouped();
        }
        let is_owned_result = || {
            if !matches!(made, Expr::Call { .. }) {
                return self.is_fresh_owned_value(made);
            }
            let called = self.signatures_named_by(made);
            !called.is_empty() && called.iter().all(VerbSignature::returns_owned)
                || self.offers_new_value(made)
        };
        is_owned_result().then_some(made)
    }

    fn validate_binary_guard_access(&self, left: &Expr, right: &Expr) -> Result<(), SemanticError> {
        self.validate_guard_access(left)?;
        self.validate_guard_access(right)
    }

    fn invalid_guard_access(&self, name: &str, span: SourceSpan) -> SemanticError {
        SemanticError {
            kind: SemanticErrorKind::InvalidGuardAccess { name: name.to_owned() },
            span,
        }
    }
}
