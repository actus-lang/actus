use crate::ast::{Expr, TypeName};

use super::super::analyzer::Analyzer;

impl Analyzer {
    pub(crate) fn resolved_type_name(&self, expression: &Expr) -> Option<TypeName> {
        if let Some(tail) = self.branch_tail(expression) {
            return tail.resolved.clone();
        }
        if let Some(name) = self.literal_type_name(expression) {
            Some(TypeName::builtin(name, Vec::new(), None, literal_span(expression)))
        } else if let Expr::Call { callee, resolved_type: Some(type_name), .. } = expression
            && is_type_constructor_callee(callee)
        {
            Some(type_name.clone())
        } else if let Some(type_name) = self.inferred_call_type(expression) {
            Some(type_name)
        } else {
            self.fallback_expression_type(expression)
        }
    }

    fn fallback_expression_type(&self, expression: &Expr) -> Option<TypeName> {
        match expression {
            Expr::StructLit { resolved_type, .. } => Some(resolved_type.clone().expect(
                "internal compiler error: struct literal reached semantic analysis without a resolved type",
            )),
            Expr::Identifier { name, span } => self.identifier_type_name(name, *span),
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => self.resolved_type_name(expression),
            Expr::Cast { target, .. } => Some(target.clone()),
            Expr::Try { expression, .. } => self.enum_type_application(expression)
                .and_then(|result| result.arguments.first().cloned()),
            Expr::Call { callee, .. } => self.call_signature_name(callee)
                .and_then(|name| self.signatures.get(&name))
                .and_then(|signature| signature.return_type_name.clone()),
            Expr::Case { span, .. } if let Some(named) = self.named_case_type(*span) => Some(named),
            Expr::Case { subject, branches, .. } => branches.iter().find_map(|branch| match &branch.body {
                crate::ast::CaseBody::Expression(expression)
                    if let Expr::Identifier { name, .. } = expression.as_ref()
                        && let Some(type_name) = self.pattern_binding_type(&branch.pattern, name, subject) =>
                {
                    Some(type_name)
                }
                crate::ast::CaseBody::Expression(expression) => self.resolved_type_name(expression),
                // A `return` leaves the verb; only a tail expression is the
                // value of a block branch.
                crate::ast::CaseBody::Block(block) => match block.statements.last() {
                    Some(crate::ast::Stmt::Expression { expression, .. }) => self.resolved_type_name(expression),
                    _ => None,
                },
            }),
            Expr::Constructor { enum_type, .. } => Some(enum_type.clone()),
            Expr::FieldAccess { object, field, .. } => self.resolved_type_name(object)
                .and_then(|type_name| self.specialized_field_type(&type_name, field)),
            Expr::Index { target, index, .. } => self.validate_index_access(target, index).ok(),
            // The value of an `if` is the tail of the first branch that has
            // one; a branch that leaves with `return`, `break` or `continue`
            // gives no value (bug #131: a struct value was typed `unknown`).
            Expr::If { then_branch, else_branch, .. } => self.block_value_type(then_branch)
                .or_else(|| match else_branch.as_ref()? {
                    crate::ast::IfBranch::Block(block) => self.block_value_type(block),
                    crate::ast::IfBranch::ElseIf(nested) => self.resolved_type_name(nested),
                }),
            _ => None,
        }
    }
}

impl Analyzer {
    /// The type that the analysis of the `case` at `span` found its arms to yield, when it
    /// names a declaration.
    fn named_case_type(&self, span: crate::lexer::SourceSpan) -> Option<TypeName> {
        let recorded = self.case_result_types.get(&self.expression_cache_key(span))?;
        recorded.resolved.is_some().then(|| recorded.clone())
    }

    /// The type of the value of `block`: its tail expression when it is
    /// written without `;`. A tail call followed by `;` is a statement, so an
    /// `if` statement whose branches end in calls has no value.
    fn block_value_type(&self, block: &crate::ast::Block) -> Option<TypeName> {
        match block.statements.last() {
            Some(crate::ast::Stmt::Expression { expression, span })
                if span.end == crate::semantic::analyzer::expression_span(expression).end =>
            {
                self.resolved_type_name(expression)
            }
            _ => None,
        }
    }
}

fn is_type_constructor_callee(callee: &str) -> bool {
    let Some((name, _)) = callee.split_once('[') else { return false };
    matches!(name, "Array" | "Arena" | "Buffer" | "Box" | "Map" | "Option" | "Result")
}

fn literal_span(expression: &Expr) -> crate::lexer::SourceSpan {
    match expression {
        Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::Integer { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. } => *span,
        _ => crate::lexer::SourceSpan::new(0, 0),
    }
}
