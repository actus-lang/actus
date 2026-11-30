use crate::ast::Expr;
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::SemanticError;

impl Analyzer {
    /// REQ-OWN-0079, REQ-DIAG-0013: every dotted call that reaches the analysis is the
    /// method spelling `receiver.verb(...)`, which does not call a verb: a dotted
    /// call whose target names an enum type is a constructor and was resolved before
    /// analysis (REQ-TYPE-0015). It is rejected with `E1152` (ADR-0134), which
    /// carries the one form that the fix writes.
    pub(crate) fn visit_method_call(
        &mut self,
        receiver: &Expr,
        method: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        Err(self.method_spelling_error(receiver, method, span))
    }
}

pub(super) fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::MethodCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::Cast { span, .. }
        | Expr::If { span, .. } => *span,
    }
}
