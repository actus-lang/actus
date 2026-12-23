use crate::ast::{Expr, TypeName};

use super::super::analyzer::Analyzer;

impl Analyzer {
    /// The type of `expression`, with the identity of what its name names.
    /// REQ-CG-0049: a literal has the builtin type that its form names. Parentheses are not a
    /// literal: they have the type of what they hold, with the identity it has there. An
    /// operator has the type that it computes, with the identity of its operand (REQ-TYPE-0047).
    pub(crate) fn resolved_type_name(&self, expression: &Expr) -> Option<TypeName> {
        if let Some(tail) = self.branch_tail(expression) {
            return tail.resolved.clone();
        }
        let literal = match expression {
            Expr::Grouping { .. } => None,
            literal => self.literal_type_name(literal),
        };
        if let Some(name) = literal {
            Some(TypeName::builtin(name, Vec::new(), None, literal_span(expression)))
        } else if let Expr::Call { callee, resolved_type: Some(type_name), .. } = expression
            && crate::ast::is_type_constructor_callee(callee)
        {
            Some(type_name.clone())
        } else if let Some(type_name) = self.inferred_call_type(expression) {
            Some(type_name)
        } else {
            self.fallback_expression_type(expression)
        }
    }

    /// REQ-CG-0049: the read of a constant has the type that the constant declares, with the
    /// identity of what it names, also when no earlier pass put the value of the constant in
    /// the place of the read (the program of a test file when it is first judged).
    fn fallback_expression_type(&self, expression: &Expr) -> Option<TypeName> {
        match expression {
            Expr::StructLit { resolved_type, .. } => Some(resolved_type.clone().expect(
                "internal compiler error: struct literal reached semantic analysis without a resolved type",
            )),
            Expr::Identifier { name, span, .. } => self.identifier_type_name(name, *span)
                .or_else(|| self.constant_type(name).cloned()),
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => self.resolved_type_name(expression),
            Expr::Unary { expression: operand, .. } | Expr::Binary { left: operand, .. } => self.computed_type(expression, operand),
            Expr::Cast { target, .. } => Some(target.clone()),
            Expr::Try { expression, .. } => self.enum_type_application(expression)
                .and_then(|result| result.arguments.first().cloned()),
            Expr::Call { .. } => self.called_type(expression),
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
            Some(crate::ast::Stmt::Expression { expression, span, .. })
                if span.end == crate::semantic::analyzer::expression_span(expression).end =>
            {
                self.resolved_type_name(expression)
            }
            _ => None,
        }
    }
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
