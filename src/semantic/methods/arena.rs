use std::collections::BTreeSet;

use crate::ast::{Argument, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::calls::VerbSignature;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::expression_types::{Handed, handed_value};
use super::dispatch::expression_span;

impl Analyzer {
    /// REQ-OWN-0081: `place(arena: ins a, value: dat v)` places `v` in the arena `a`. The arena is
    /// lent with `ins` because placing changes it, and the role is written like that of every
    /// argument (`E1016` for another role or none).
    /// REQ-VIEW-0044: an `abs` holder is no owner, so its arena cannot be lent (`E1016`).
    /// REQ-OWN-0092, BUG-0280: the value is handed over to the arena.
    pub(in crate::semantic) fn visit_explicit_arena_place(
        &mut self,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<Handed, SemanticError> {
        let bound = self.bind_explicit_arguments("place", &["arena", "value"], arguments, span)?;
        let (arena, value) = (bound[0], bound[1]);
        self.require_written_role("place", "arena", arena, Role::Ins)?;
        let Some(arena_id) = self.arena_provenance(&arena.expression) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: "place".to_owned(),
                    parameter: "arena".to_owned(),
                },
                span: expression_span(&arena.expression),
            });
        };
        let placed = self.visit_arena_place(&arena.expression, arena_id, value, span)?;
        let parameter = |name: &str, role| (name.to_owned(), role, placed.clone());
        let signature = VerbSignature::of_action(vec![
            parameter("arena", Role::Ins),
            parameter("value", Role::Dat),
        ]);
        self.hand_over_argument("place", &[arena.clone(), value.clone()], 1, &signature)?;
        Ok(handed_value(&placed))
    }

    /// Analyses the arena and the value of a placement and returns the type of the value.
    /// REQ-VIEW-0074: a value placed in an arena carries its provenance; mixing arenas is rejected.
    fn visit_arena_place(
        &mut self,
        receiver: &Expr,
        arena_id: usize,
        value: &Argument,
        span: SourceSpan,
    ) -> Result<TypeName, SemanticError> {
        self.visit_consumed_expression(receiver)?;
        let argument = &value.expression;
        self.visit_consumed_expression(argument)?;
        self.ensure_place_arena_kept(receiver, arena_id)?;
        self.validate_default_integer_literal(argument)?;
        let source_arenas = self.arena_provenances(argument);
        let placed = self.type_of(argument).map(|held| self.spelled(held, argument.span()));
        let holds_arena = placed.as_ref().is_some_and(|ty| self.type_holds_arena(ty));
        if holds_arena || source_arenas.iter().any(|source_arena| *source_arena != arena_id) {
            return Err(SemanticError {
                kind: SemanticErrorKind::CrossArenaReference { name: written_label(argument) },
                span: expression_span(argument),
            });
        }
        let Some(type_name) = placed else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidReceiver { method: "place".to_owned() },
                span: expression_span(argument),
            });
        };
        self.expression_arena_provenance.insert(self.expression_cache_key(span), arena_id);
        Ok(type_name)
    }

    /// Rejects a placement whose value took the arena away before the placement acts: the arena
    /// was handed over or dropped (`E1016`), or `arena`, which `receiver` had when it was named,
    /// was replaced by another one (`E1065`).
    /// REQ-OWN-0125
    fn ensure_place_arena_kept(&self, receiver: &Expr, arena: usize) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(receiver) else { return Ok(()) };
        let kind = if !self.holds_place(receiver, index) {
            SemanticErrorKind::InvalidArgumentRole {
                callee: "place".to_owned(),
                parameter: "arena".to_owned(),
            }
        } else if self.arena_provenance(receiver) != Some(arena)
            || self.ended_arenas.contains_key(&arena)
        {
            SemanticErrorKind::ExclusiveLoanAlias { name: self.model.bindings[index].name.clone() }
        } else {
            return Ok(());
        };
        Err(SemanticError { kind, span: expression_span(receiver) })
    }

    pub(super) fn arena_provenance(&self, expression: &Expr) -> Option<usize> {
        self.arena_provenances(expression).into_iter().next()
    }

    /// REQ-VIEW-0076: an arena parameter or binding carries the provenance of its arena.
    pub(in crate::semantic) fn record_binding_arena_provenance(
        &mut self,
        binding_index: usize,
        expression: &Expr,
    ) {
        let arenas = self.arena_provenances(expression);
        self.record_arenas_of_binding(binding_index, &arenas);
    }

    /// Records that the value of the binding, unless it is a scalar, lies in or holds one of
    /// `arenas`.
    fn record_arenas_of_binding(&mut self, binding_index: usize, arenas: &BTreeSet<usize>) {
        self.binding_arena_provenance.remove(&binding_index);
        self.turn_places.retain(|value, _| !value.is_kept_by(binding_index));
        if let Some(arena) = arenas.first().filter(|_| arenas.len() == 1)
            && !self.binding_is_scalar(binding_index)
        {
            self.binding_arena_provenance.insert(binding_index, *arena);
        }
    }

    /// Records the arena of the variable `index` that a pattern of `subject` declares: a part of
    /// a value lies where the value does.
    /// REQ-OWN-0098
    pub(in crate::semantic) fn record_pattern_arena(&mut self, index: usize, subject: &Expr) {
        let arenas = self.arena_provenances(subject);
        self.record_arenas_of_binding(index, &arenas);
    }

    /// The arenas that a value brings into another one that it is copied into: a field of a
    /// literal, a payload or a place. Only an arena, or a value that holds one, brings its arena
    /// along; a placed value is copied out of its arena.
    /// REQ-OWN-0103
    pub(crate) fn held_arena_provenances(&self, value: &Expr) -> BTreeSet<usize> {
        let held = self.type_of(value).map(|held| self.spelled(held, value.span()));
        match held.is_some_and(|ty| self.type_holds_arena(&ty)) {
            true => self.arena_provenances(value),
            false => BTreeSet::new(),
        }
    }

    /// The arenas that the value of `expression` lies in or holds.
    /// REQ-OWN-0043, REQ-OWN-0098: a placed value has its arena where its place goes: to another
    /// name, and out of the arms of a conditional. A value that it is copied into, and what a verb
    /// gives back, is a value of its own (REQ-OWN-0103).
    pub(crate) fn arena_provenances(&self, expression: &Expr) -> BTreeSet<usize> {
        match expression {
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::Binary { .. }
            | Expr::Unary { .. }
            | Expr::Cast { .. } => BTreeSet::new(),
            Expr::Identifier { name, span, .. } => self
                .named_binding(name, *span)
                .and_then(|index| self.binding_arena_provenance.get(&index).copied())
                .into_iter()
                .collect(),
            Expr::Call { callee, arguments, span, .. } => {
                match self.expression_arena_provenance.get(&self.expression_cache_key(*span)) {
                    Some(arena) => BTreeSet::from([*arena]),
                    None if matches!(callee.as_str(), "Ok" | "Err") => {
                        let result = self.type_of(expression);
                        let result = result.map(|held| self.spelled(held, *span));
                        result.map_or_else(BTreeSet::new, |result| {
                            self.payload_arena_provenances(&result, callee, arguments)
                        })
                    }
                    None => BTreeSet::new(),
                }
            }
            Expr::Constructor { enum_type, variant, arguments, .. } => {
                self.payload_arena_provenances(enum_type, variant, arguments)
            }
            Expr::Grouping { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. } => self.arena_provenances(expression),
            Expr::StructLit { fields, .. } => {
                fields.iter().flat_map(|field| self.held_arena_provenances(&field.value)).collect()
            }
            Expr::FieldAccess { object, field, .. } => self
                .root_binding_index(object)
                .and_then(|index| self.field_arena_provenance.get(&(index, field.clone())).copied())
                .or_else(|| self.holder_field_provenance(object, field))
                .into_iter()
                .collect(),
            Expr::Index { .. } if self.is_scalar_value(expression) => BTreeSet::new(),
            Expr::Index { target, .. } => self.arena_provenances(target),
            Expr::If { span, .. } | Expr::Case { span, .. } => {
                self.conditional_origin(*span).arenas
            }
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
        }
    }
}

/// Names a value in a diagnostic as the program writes it: a binding or a field path, a call as
/// `name(..)`, a literal as `Name { .. }`, a conditional as `if ..` or `case ..`.
/// REQ-DIAG-0030
pub(in crate::semantic) fn written_label(expression: &Expr) -> String {
    match expression {
        Expr::Identifier { name, .. } => name.clone(),
        Expr::FieldAccess { object, field, .. } => {
            format!("{}.{field}", written_label(object))
        }
        Expr::Constructor { enum_type, variant, arguments, .. } => {
            let enum_type = crate::semantic::analyzer::canonical_type_name(enum_type);
            if arguments.is_empty() {
                format!("{enum_type}.{variant}")
            } else {
                format!("{enum_type}.{variant}(..)")
            }
        }
        Expr::Call { callee, .. } => format!("{callee}(..)"),
        Expr::StructLit { name, .. } => format!("{name} {{ .. }}"),
        Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
            written_label(expression)
        }
        Expr::Try { expression, .. } => format!("{}?", written_label(expression)),
        Expr::If { .. } => "if ..".to_owned(),
        Expr::Case { .. } => "case ..".to_owned(),
        _ => "the placed expression".to_owned(),
    }
}
