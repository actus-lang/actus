use crate::ast::{Argument, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::{Analyzer, JudgedNode};
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::super::expression_types::{Handed, handed_value};
use super::dispatch::expression_span;
use crate::semantic::resolutions::LanguageAction;

impl Analyzer {
    /// REQ-OWN-0081: `raw_slice(buffer: abs b, start: s, length: n)` is the view of `b` that
    /// `b.raw_slice(start: s, length: n)` is. The buffer is only read, so its role is `abs`,
    /// written at the call (`E1016` for another role or none).
    pub(in crate::semantic) fn visit_explicit_raw_slice(
        &mut self,
        arguments: &[Argument],
        call: JudgedNode,
    ) -> Result<Handed, SemanticError> {
        let (span, labels) = (call.span, ["buffer", "start", "length"]);
        let bound = self.bind_explicit_arguments("raw_slice", &labels, arguments, span)?;
        self.record_action(call.id, LanguageAction::RawSlice, &labels, arguments);
        self.require_written_role("raw_slice", "buffer", bound[0], Role::Abs)?;
        let bounds = [&bound[1].expression, &bound[2].expression];
        self.visit_raw_slice_operands(&bound[0].expression, &bounds, span)?;
        let buffer = TypeName::builtin("Buffer", Vec::new(), None, span);
        Ok(handed_value(&buffer.observed()))
    }

    /// REQ-VIEW-0119, REQ-OWN-0131: the buffer is observed after the bounds were evaluated.
    /// REQ-OWN-0138: a buffer that nothing holds ends with the statement, before the view of it.
    /// REQ-TYPE-0086, REQ-TYPE-0091: a bound is a position in it, an `Int`, and so is a literal.
    fn visit_raw_slice_operands(
        &mut self,
        buffer: &Expr,
        bounds: &[&Expr],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_expression(buffer)?;
        if !self.is_buffer(buffer) || bounds.len() != 2 {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: "raw_slice".to_owned(),
                    parameter: "receiver and bounds".to_owned(),
                },
                span,
            });
        }
        for bound in bounds {
            self.visit_expression(bound)?;
            if !self.type_of(bound).is_some_and(|held| held.is_language_type("Int")) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::InvalidIntrinsicArgument {
                        callee: "raw_slice".to_owned(),
                        parameter: "start and length".to_owned(),
                    },
                    span: expression_span(bound),
                });
            }
            self.validate_default_integer_literal(bound)?;
        }
        self.ensure_outlived("raw_slice", "buffer", buffer)?;
        self.ensure_buffer_held("raw_slice", buffer)?;
        self.ensure_participants_alive(buffer)
    }
}
