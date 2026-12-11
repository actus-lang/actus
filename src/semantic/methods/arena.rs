use std::collections::HashSet;

use crate::ast::{Argument, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::calls::VerbSignature;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::dispatch::expression_span;

impl Analyzer {
    /// REQ-OWN-0081: `place(arena: ins a, value: dat v)` places `v` in the arena `a`. The arena is
    /// lent with `ins` because placing changes it, and the role is written like that of every
    /// argument (`E1016` for another role or none).
    /// REQ-OWN-0092, BUG-0280: the value is handed over to the arena.
    pub(in crate::semantic) fn visit_explicit_arena_place(
        &mut self,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let bound = self.bind_explicit_arguments("place", &["arena", "value"], arguments, span)?;
        let (arena, value) = (bound[0], bound[1]);
        self.require_written_role("place", "arena", arena, Role::Ins)?;
        self.reject_place_through_view(&arena.expression, span)?;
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
        self.hand_over_argument("place", &[arena.clone(), value.clone()], 1, &signature)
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
        self.validate_default_integer_literal(argument)?;
        let source_arenas = self.arena_provenances(argument);
        if source_arenas.iter().any(|source_arena| *source_arena != arena_id) {
            return Err(SemanticError {
                kind: SemanticErrorKind::CrossArenaReference { name: placed_value_label(argument) },
                span: expression_span(argument),
            });
        }
        let Some(type_name) = self.resolved_type_name(argument) else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidReceiver { method: "place".to_owned() },
                span: expression_span(argument),
            });
        };
        let type_name = self.normalize_imported_type_name(&type_name);
        self.inferred_expression_types.insert(self.expression_cache_key(span), type_name.clone());
        self.expression_arena_provenance.insert(self.expression_cache_key(span), arena_id);
        Ok(type_name)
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
        self.binding_arena_provenance.remove(&binding_index);
        let arenas = self.arena_provenances(expression);
        if arenas.len() == 1 {
            self.binding_arena_provenance.insert(binding_index, *arenas.iter().next().unwrap());
        }
    }

    pub(crate) fn arena_provenances(&self, expression: &Expr) -> HashSet<usize> {
        match expression {
            Expr::Identifier { name, span } => self
                .binding(name, *span)
                .ok()
                .into_iter()
                .flat_map(|index| self.binding_arena_provenance.get(&index).copied())
                .collect(),
            Expr::Call { span, .. } | Expr::Constructor { span, .. } => self
                .expression_arena_provenance
                .get(&self.expression_cache_key(*span))
                .map(|arena| HashSet::from([*arena]))
                .unwrap_or_else(|| self.payload_arena_provenances(expression)),
            Expr::Grouping { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Try { expression, .. } => self.arena_provenances(expression),
            Expr::Binary { left, right, .. } => self.binary_arena_provenances(left, right),
            Expr::StructLit { fields, .. } => {
                fields.iter().flat_map(|field| self.arena_provenances(&field.value)).collect()
            }
            Expr::FieldAccess { object, field, .. } => self
                .root_binding_index(object)
                .and_then(|index| self.field_arena_provenance.get(&(index, field.clone())).copied())
                .or_else(|| self.holder_field_provenance(object, field))
                .into_iter()
                .collect(),
            Expr::Index { target, .. }
                if self.expression_struct_type(expression).is_some()
                    || self
                        .resolved_type_name(expression)
                        .is_some_and(|type_name| type_name.name == "Array") =>
            {
                self.arena_provenances(target)
            }
            Expr::Index { .. } => HashSet::new(),
            Expr::Case { subject, branches, .. } => self.case_arena_provenances(subject, branches),
            _ => HashSet::new(),
        }
    }

    fn binary_arena_provenances(&self, left: &Expr, right: &Expr) -> HashSet<usize> {
        let mut arenas = self.arena_provenances(left);
        arenas.extend(self.arena_provenances(right));
        arenas
    }

    fn case_arena_provenances(
        &self,
        subject: &Expr,
        branches: &[crate::ast::CaseBranch],
    ) -> HashSet<usize> {
        let mut arenas = self.arena_provenances(subject);
        for branch in branches {
            self.extend_case_branch_arenas(&mut arenas, branch);
        }
        arenas
    }

    fn extend_case_branch_arenas(
        &self,
        arenas: &mut HashSet<usize>,
        branch: &crate::ast::CaseBranch,
    ) {
        match &branch.body {
            crate::ast::CaseBody::Expression(expression) => {
                arenas.extend(self.arena_provenances(expression));
            }
            crate::ast::CaseBody::Block(block) => {
                for statement in &block.statements {
                    if let crate::ast::Stmt::Return { value: Some(expression), .. } = statement {
                        arenas.extend(self.arena_provenances(expression));
                    }
                }
            }
        }
    }
}

/// Names the value handed to `place` in a diagnostic: a binding or a field
/// path as written, a call as `receiver.method(..)` or `name(..)`.
fn placed_value_label(expression: &Expr) -> String {
    match expression {
        Expr::Identifier { name, .. } => name.clone(),
        Expr::FieldAccess { object, field, .. } => {
            format!("{}.{field}", placed_value_label(object))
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
            placed_value_label(expression)
        }
        _ => "the placed expression".to_owned(),
    }
}
