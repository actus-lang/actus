use crate::ast::{Argument, BuiltinType, Expr, Role, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use super::dispatch::expression_span;

impl Analyzer {
    pub(super) fn visit_raw_slice_call(
        &mut self,
        receiver: &Expr,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let bounds = arguments.iter().map(|argument| &argument.expression).collect::<Vec<_>>();
        self.visit_raw_slice_operands(receiver, &bounds, span)
    }

    /// REQ-OWN-0081: `raw_slice(buffer: abs b, start: s, length: n)` is the view of `b` that
    /// `b.raw_slice(start: s, length: n)` is. The buffer is only read, so its role is `abs`,
    /// written at the call (`E1016` for another role or none).
    pub(in crate::semantic) fn visit_explicit_raw_slice(
        &mut self,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let bound = self.bind_explicit_arguments(
            "raw_slice",
            &["buffer", "start", "length"],
            arguments,
            span,
        )?;
        self.require_written_role("raw_slice", "buffer", bound[0], Role::Abs)?;
        let bounds = [&bound[1].expression, &bound[2].expression];
        self.visit_raw_slice_operands(&bound[0].expression, &bounds, span)?;
        self.inferred_expression_types.insert(
            self.expression_cache_key(span),
            TypeName::builtin("Buffer", Vec::new(), None, span),
        );
        Ok(())
    }

    fn visit_raw_slice_operands(
        &mut self,
        buffer: &Expr,
        bounds: &[&Expr],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_expression(buffer)?;
        if self.expression_type(buffer) != Some(BuiltinType::Buffer) || bounds.len() != 2 {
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
            if self.expression_type(bound) != Some(BuiltinType::Int) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::InvalidIntrinsicArgument {
                        callee: "raw_slice".to_owned(),
                        parameter: "start and length".to_owned(),
                    },
                    span: expression_span(bound),
                });
            }
        }
        Ok(())
    }
}
