use crate::ast::{Block, CaseBranch, Expr, IfBranch, TypeName};
use crate::semantic::expression_types::{Arms, body_ends};
use crate::semantic::types::BlockValue;

use super::super::analyzer::Analyzer;

impl Analyzer {
    /// The type of `expression`, with the identity of what its name names.
    /// REQ-CG-0049: a literal has the builtin type that its form names. Parentheses are not a
    /// literal: they have the type of what they hold, with the identity it has there. An
    /// operator has the type that it computes, with the identity of its operand (REQ-TYPE-0047).
    pub(crate) fn resolved_type_name(&self, expression: &Expr) -> Option<TypeName> {
        let answer = self.resolved_type_of_form(expression);
        if cfg!(debug_assertions) {
            answer.iter().for_each(|answer| self.assert_type_parity(expression, answer));
        }
        answer
    }

    fn resolved_type_of_form(&self, expression: &Expr) -> Option<TypeName> {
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
            Expr::Unary { .. } | Expr::Binary { .. } => self.computed_type(expression),
            Expr::Cast { target, .. } => Some(target.clone()),
            Expr::Try { expression, .. } => self.enum_type_application(expression)
                .and_then(|result| result.arguments.first().cloned()),
            Expr::Call { .. } => self.called_type(expression),
            Expr::Case { span, .. } if let Some(named) = self.named_case_type(*span) => Some(named),
            Expr::Case { subject, branches, .. } => self.case_value_type(subject, branches),
            Expr::Constructor { enum_type, .. } => Some(enum_type.clone()),
            Expr::FieldAccess { object, field, .. } => self.resolved_type_name(object)
                .and_then(|type_name| self.specialized_field_type(&type_name, field)),
            Expr::Index { target, index, .. } => self.validate_index_access(target, index).ok(),
            Expr::If { then_branch, else_branch, .. } => self.if_value_type(then_branch, else_branch.as_ref()),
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

    /// The type of the value of a `case`: that of the first arm that hands one over, which is an
    /// arm of the `if` statement that ends the arm where the arm ends with one. Where every arm
    /// leaves, the value that is written after them types the uses that nothing reaches.
    /// REQ-TYPE-0061, REQ-OWN-0111, REQ-OWN-0097
    fn case_value_type(&self, subject: &Expr, branches: &[CaseBranch]) -> Option<TypeName> {
        let leaves = |branch: &CaseBranch| branch.body.always_leaves();
        let arms = if branches.iter().all(leaves) { Arms::Written } else { Arms::Staying };
        branches.iter().find_map(|branch| {
            body_ends(&branch.body, arms).into_iter().find_map(|end| match end {
                Expr::Identifier { name, .. } => self
                    .pattern_binding_type(
                        &branch.pattern,
                        name,
                        self.offered_type(subject).as_ref(),
                    )
                    .or_else(|| self.resolved_type_name(end)),
                _ => self.resolved_type_name(end),
            })
        })
    }

    /// The type of the value of an `if`: that of the first arm that hands one over
    /// ([`Analyzer::if_ends`]; bug #131: a struct value was typed `unknown`).
    fn if_value_type(&self, then_branch: &Block, otherwise: Option<&IfBranch>) -> Option<TypeName> {
        self.if_ends(then_branch, otherwise).flatten().find_map(|end| match end {
            BlockValue::Expression(expression) => self.resolved_type_name(expression),
            BlockValue::If { then_branch, else_branch, .. } => {
                self.if_value_type(then_branch, else_branch)
            }
        })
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
