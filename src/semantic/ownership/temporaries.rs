//! Values that an expression produces and no binding receives (ADR-0125, bug
//! #128). A call result that a statement discards (`make();`), the `Ok`
//! payload of a `?` that a statement discards (`load()?;`, bug #221) and a
//! call or a struct literal that a field or an element is read from
//! (`pair().a.id`, `make()[0u32]`, `W { b: buf, n: 3, }.n`) are temporaries: nothing owns them, so the analyzer records their release right
//! after the expression that last reads them, and code generation runs it.

use crate::ast::Expr;
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::expression_span;
use crate::semantic::cleanup::TemporaryRelease;

impl Analyzer {
    /// Records the release of the value of the expression statement
    /// `expression` at `statement_span` when the statement discards it: a
    /// call, or the `Ok` payload of a `?`, written with its `;`. The tail of a
    /// block without `;` is the block's value, which its receiver owns.
    /// REQ-CLEAN-0040, REQ-CLEAN-0041: a discarded call result is a temporary released at the end
    /// of its statement.
    /// REQ-CLEAN-0083: so is the `Ok` payload of a `?` statement (`load()?;`).
    pub(in crate::semantic) fn release_discarded_value(
        &mut self,
        expression: &Expr,
        statement_span: SourceSpan,
    ) {
        let (Expr::Call { span, .. } | Expr::Try { span, .. }) = expression else { return };
        if statement_span.end == span.end {
            return;
        }
        self.record_temporary(expression, *span, *span);
    }

    /// REQ-TYPE-0020: records the release of the value of the operand of `drop(operand);`, a
    /// temporary like the one of a call that is a statement of its own.
    pub(in crate::semantic) fn release_dropped_value(&mut self, operand: &Expr) {
        let span = expression_span(operand);
        self.record_temporary(operand, span, span);
    }

    /// Takes back the release that `release_discarded_value` recorded for
    /// `expression` when it turns out to be the value of its block: the tail
    /// of an `if` branch or a `case` arm, which its receiver owns.
    pub(in crate::semantic) fn keep_tail_value(&mut self, expression: &Expr) {
        let (Expr::Call { span, .. } | Expr::Try { span, .. }) = expression else { return };
        self.model
            .temporary_releases
            .retain(|temporary| temporary.span != *span || temporary.release_after != *span);
    }

    /// Analyses the value a field path starts from when no binding holds it:
    /// a call result, a struct literal or any other expression (bug #252). It
    /// takes part in the action like any value, so a call or a literal moves
    /// what it receives, and its names and roles are checked. A path that
    /// starts at a binding is checked by its field path instead, and one that
    /// starts at an element by `ensure_indexed_path_readable`.
    /// REQ-OWN-0006, REQ-COPY-0002, REQ-OWN-0039: the object of a field read moves its sources.
    pub(in crate::semantic) fn visit_field_read_object(
        &mut self,
        object: &Expr,
    ) -> Result<(), crate::semantic::errors::SemanticError> {
        let mut base = object;
        while let Expr::FieldAccess { object, .. } = base {
            base = object;
        }
        if matches!(base, Expr::Identifier { .. } | Expr::Index { .. }) {
            return Ok(());
        }
        self.visit_consumed_expression(base)
    }

    /// Records the release of the call that the field or element read
    /// `expression` starts from, once the read is evaluated. Only the
    /// outermost read of a path releases it: the read of a value that would
    /// move (a struct, an enum, a resource) is an inner step of a longer
    /// path, or a move out of a temporary, which is rejected elsewhere.
    /// REQ-CLEAN-0040, REQ-CLEAN-0041: a call read through a field or an element is released after
    /// the outermost read.
    pub(in crate::semantic) fn release_read_temporary(&mut self, expression: &Expr) {
        let Some(call) = temporary_root(expression) else { return };
        if self.is_move_only_aggregate(expression) || self.resolved_type_name(expression).is_none()
        {
            return;
        }
        let (Expr::Call { span, .. } | Expr::StructLit { span, .. }) = call else { return };
        self.record_temporary(call, *span, expression_span(expression));
    }

    /// Records that the temporary `call` at `span`, when its type holds a
    /// resource, is released after the expression at `release_after`. An
    /// expression the analyzer visits twice is recorded once.
    /// REQ-VIEW-0091, REQ-VIEW-0059, REQ-CLEAN-0063: an `abs` view (a `raw_slice` result, a verb's
    /// `abs` result) owns nothing and is never released.
    fn record_temporary(&mut self, call: &Expr, span: SourceSpan, release_after: SourceSpan) {
        let Some(type_name) = self.resolved_type_name(call) else { return };
        if !self.type_holds_resource(&type_name)
            || self.abs_view_result(call).is_some()
            || self.model.temporary_releases.iter().any(|temporary| temporary.span == span)
        {
            return;
        }
        self.model.temporary_releases.push(TemporaryRelease { span, release_after, type_name });
    }
}

/// The call or struct literal a field or element path starts from (`pair()`
/// in `pair().a.id`), or `None` when the path starts at a binding or anything
/// else.
fn temporary_root(expression: &Expr) -> Option<&Expr> {
    let base = match expression {
        Expr::FieldAccess { object, .. } => object.as_ref(),
        Expr::Index { target, .. } => target.as_ref(),
        _ => return None,
    };
    match base {
        Expr::Call { .. } | Expr::StructLit { .. } => Some(base),
        Expr::FieldAccess { .. } | Expr::Index { .. } => temporary_root(base),
        _ => None,
    }
}
