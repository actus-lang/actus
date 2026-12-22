use crate::ast::{
    BuiltinType, CaseBody, Expr, IntrinsicKind, lookup_builtin_type, lookup_call_intrinsic,
    primitive_type,
};

use super::super::analyzer::Analyzer;
use super::super::analyzer::expression_span;

impl Analyzer {
    /// The builtin type of `expression`, as a type at `span`, when [`Analyzer::expression_type`]
    /// finds one. A place that keeps the type of a value asks here for a value that
    /// [`Analyzer::resolved_type_name`] has no type for: the number that a call of an intrinsic
    /// like `buffer_length` gives.
    /// REQ-CG-0049: the type has the identity of the builtin that the analysis found, and is not
    /// read back from the spelling of its name.
    pub(crate) fn builtin_type_name(
        &self,
        expression: &Expr,
        span: crate::lexer::SourceSpan,
    ) -> Option<crate::ast::TypeName> {
        let builtin = self.expression_type(expression)?;
        Some(crate::ast::TypeName::builtin(builtin.spec().name, Vec::new(), None, span))
    }

    pub(crate) fn expression_type(&self, expression: &Expr) -> Option<BuiltinType> {
        if let Some(tail) = self.branch_tail(expression) {
            return tail.builtin;
        }
        match expression {
            Expr::BoolLiteral { .. } => Some(BuiltinType::Bool),
            Expr::Integer { .. } => Some(BuiltinType::Int),
            Expr::BufferLiteral { .. } => Some(BuiltinType::Buffer),
            Expr::FloatLiteral { .. } => None,
            Expr::StringLiteral { .. } => Some(BuiltinType::String),
            Expr::Grouping { expression, .. } | Expr::Borrow { expression, .. } => {
                self.expression_type(expression)
            }
            Expr::Unary { operator, expression, .. } => {
                if matches!(operator, crate::ast::UnaryOp::LogicalNot) {
                    Some(BuiltinType::Bool)
                } else {
                    self.expression_type(expression)
                }
            }
            Expr::Cast { target, .. } => lookup_builtin_type(&target.name),
            Expr::Try { expression, .. } => self
                .enum_type_application(expression)
                .and_then(|type_name| type_name.arguments.first().cloned())
                .and_then(|type_name| lookup_builtin_type(&type_name.name)),
            Expr::Binary {
                operator:
                    crate::ast::BinaryOp::Equals
                    | crate::ast::BinaryOp::NotEquals
                    | crate::ast::BinaryOp::LogicalAnd
                    | crate::ast::BinaryOp::LogicalOr
                    | crate::ast::BinaryOp::LessThan
                    | crate::ast::BinaryOp::LessEquals
                    | crate::ast::BinaryOp::GreaterThan
                    | crate::ast::BinaryOp::GreaterEquals,
                ..
            } => Some(BuiltinType::Bool),
            Expr::Binary { .. } => Some(BuiltinType::Int),
            Expr::Identifier { name, span, .. } => {
                self.binding(name, *span).ok().and_then(|index| self.model.bindings[index].ty)
            }
            Expr::Call { callee, span, .. } => self.call_expression_type(callee, *span),
            Expr::StructLit { .. } | Expr::Constructor { .. } => None,
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::FieldAccess { .. } => self
                .resolved_type_name(expression)
                .and_then(|type_name| lookup_builtin_type(&type_name.name)),
            Expr::Index { target, index, .. } => self
                .validate_index_access(target, index)
                .ok()
                .and_then(|type_name| lookup_builtin_type(&type_name.name)),
            Expr::Case { branches, .. } => self.case_expression_type(branches),
            Expr::If { then_branch, else_branch, .. } => {
                self.if_expression_type(then_branch, else_branch.as_ref())
            }
        }
    }

    fn call_expression_type(
        &self,
        callee: &str,
        span: crate::lexer::SourceSpan,
    ) -> Option<BuiltinType> {
        match lookup_call_intrinsic(callee) {
            Some(
                IntrinsicKind::Append
                | IntrinsicKind::BufferLength
                | IntrinsicKind::Crc32
                | IntrinsicKind::Crc32Matches
                | IntrinsicKind::ValidateFixedFrame,
            ) => Some(BuiltinType::Int),
            // `print` and `eprint` return nothing, like a verb without a
            // result type, so their call has no value type (bug #138).
            // The standard library names `println` and `eprintln` too, so a verb of
            // that name in scope keeps its own result type.
            Some(IntrinsicKind::Println | IntrinsicKind::Eprintln)
                if self.signatures.contains_key(callee) =>
            {
                self.verb_call_expression_type(callee, span)
            }
            Some(
                IntrinsicKind::Print
                | IntrinsicKind::Eprint
                | IntrinsicKind::Println
                | IntrinsicKind::Eprintln,
            ) => None,
            Some(IntrinsicKind::SizeOf | IntrinsicKind::AlignOf) => Some(BuiltinType::Int),
            Some(IntrinsicKind::Copy) => self
                .inferred_expression_types
                .get(&self.expression_cache_key(span))
                .and_then(|type_name| lookup_builtin_type(&type_name.name)),
            Some(IntrinsicKind::Drop | IntrinsicKind::Flush) => None,
            None => self.verb_call_expression_type(callee, span),
        }
    }

    fn verb_call_expression_type(
        &self,
        callee: &str,
        span: crate::lexer::SourceSpan,
    ) -> Option<BuiltinType> {
        self.inferred_expression_types
            .get(&self.expression_cache_key(span))
            .and_then(|type_name| lookup_builtin_type(&type_name.name))
            .or_else(|| {
                self.call_signature_name(callee)
                    .and_then(|name| self.signatures.get(&name))
                    .and_then(|signature| signature.return_type)
            })
    }

    fn case_expression_type(&self, branches: &[crate::ast::CaseBranch]) -> Option<BuiltinType> {
        branches.iter().find_map(|branch| match &branch.body {
            CaseBody::Expression(expression) => self.expression_type(expression),
            CaseBody::Block(_) => None,
        })
    }

    fn if_expression_type(
        &self,
        then_branch: &crate::ast::Block,
        else_branch: Option<&crate::ast::IfBranch>,
    ) -> Option<BuiltinType> {
        let then_type = block_tail_builtin_type(self, then_branch);
        let else_type = else_branch.as_ref().and_then(|branch| match branch {
            crate::ast::IfBranch::Block(block) => block_tail_builtin_type(self, block),
            crate::ast::IfBranch::ElseIf(expression) => self.expression_type(expression),
        });
        if then_branch.always_leaves() {
            return else_type;
        }
        if else_branch.as_ref().is_some_and(|branch| branch.always_leaves()) {
            return then_type;
        }
        then_type.filter(|found| else_type.as_ref() == Some(found))
    }

    pub(crate) fn expression_type_name(&self, expression: &Expr) -> Option<String> {
        if let Some(tail) = self.branch_tail(expression) {
            return tail.name.clone();
        }
        if let Expr::Borrow { expression, .. } = expression {
            return self.expression_type_name(expression);
        }
        if let Some(type_name) = self.literal_type_name(expression) {
            return Some(type_name);
        }
        if let Expr::Identifier { name, .. } = expression
            && self.is_const_generic_parameter(name)
        {
            return Some("Usize".to_owned());
        }
        if let Some(type_name) = self.unary_type_name(expression) {
            return Some(type_name);
        }
        if let Some(type_name) = self.binary_type_name(expression) {
            return Some(type_name);
        }
        if let Some(type_name) = self.call_type_name(expression) {
            return Some(type_name);
        }
        if let Expr::Cast { target, .. } = expression {
            return Some(super::super::analyzer::canonical_type_name(target));
        }
        if let Expr::Try { .. } = expression {
            return self
                .resolved_type_name(expression)
                .map(|payload| super::super::analyzer::canonical_type_name(&payload));
        }
        self.binding_type_name(expression)
            .or_else(|| self.constant_type_name(expression))
            .or_else(|| self.index_type_name(expression))
            .or_else(|| self.field_type_name(expression))
            .or_else(|| self.expression_case_type_name(expression))
            .or_else(|| self.expression_if_type_name(expression))
            .or_else(|| self.expression_type(expression).map(|ty| ty.spec().name.to_owned()))
            .or_else(|| self.expression_struct_type(expression))
            .or_else(|| self.expression_pack_type(expression))
            .or_else(|| {
                self.resolved_type_name(expression)
                    .map(|name| super::super::analyzer::canonical_type_name(&name))
            })
            .or_else(|| self.expression_enum_type_application(expression))
            .or_else(|| self.expression_enum_type(expression))
    }

    fn call_type_name(&self, expression: &Expr) -> Option<String> {
        let span = match expression {
            Expr::Call { callee, resolved_type: Some(type_name), .. }
                if crate::ast::is_type_constructor_callee(callee) =>
            {
                let mut type_name = type_name.clone();
                self.normalize_array_capacities(&mut type_name).ok();
                return Some(super::super::analyzer::canonical_type_name(&type_name));
            }
            Expr::Call { span, .. } => span,
            _ => return None,
        };
        let analysed = self.inferred_expression_types.get(&self.expression_cache_key(*span));
        analysed
            .cloned()
            .or_else(|| self.called_type(expression))
            .map(|type_name| super::super::analyzer::canonical_type_name(&type_name))
    }

    pub(crate) fn literal_type_name(&self, expression: &Expr) -> Option<String> {
        match expression {
            Expr::BoolLiteral { .. } => Some("Bool".to_owned()),
            Expr::BufferLiteral { .. } => Some("Buffer".to_owned()),
            Expr::Integer { suffix: Some(suffix), .. }
                if matches!(
                    primitive_type(suffix),
                    Some(crate::ast::PrimitiveType::Integer { .. })
                ) =>
            {
                Some(suffix.clone())
            }
            Expr::Integer { suffix: None, .. } => Some("Int".to_owned()),
            Expr::FloatLiteral { suffix, .. } => {
                Some(suffix.as_deref().unwrap_or("f64").to_owned())
            }
            Expr::StringLiteral { .. } => Some("String".to_owned()),
            Expr::Grouping { expression, .. } => self.expression_type_name(expression),
            _ => None,
        }
    }

    /// The name of the type that the operator `expression` computes, from its operands alone.
    /// [`Analyzer::resolved_type_name`] asks here for an operator, and `expression_type_name`
    /// asks it in turn, so this does not ask either of them about `expression` itself.
    pub(in crate::semantic) fn operator_type_name(&self, expression: &Expr) -> Option<String> {
        self.unary_type_name(expression)
            .or_else(|| self.binary_type_name(expression))
            .or_else(|| self.expression_type(expression).map(|ty| ty.spec().name.to_owned()))
    }

    fn unary_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Unary { operator, expression, .. } = expression else { return None };
        if matches!(operator, crate::ast::UnaryOp::LogicalNot) {
            Some("Bool".to_owned())
        } else {
            self.expression_type_name(expression)
                .or_else(|| self.expression_type(expression).map(|ty| ty.spec().name.to_owned()))
        }
    }

    fn binary_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Binary { operator, left, right, .. } = expression else { return None };
        let left_type = self.expression_type_name(left);
        // An unsuffixed literal on the left takes the integer type on the right
        // (ADR-0119); shifts keep the type of the shifted value.
        if operator.requires_same_operand_type()
            && left.is_plain_integer_literal()
            && let Some(right_type) = self.expression_type_name(right)
            && super::super::analyzer::is_integer_type_name(&right_type)
        {
            return Some(right_type);
        }
        (!matches!(
            operator,
            crate::ast::BinaryOp::Equals
                | crate::ast::BinaryOp::NotEquals
                | crate::ast::BinaryOp::LogicalAnd
                | crate::ast::BinaryOp::LogicalOr
                | crate::ast::BinaryOp::LessThan
                | crate::ast::BinaryOp::LessEquals
                | crate::ast::BinaryOp::GreaterThan
                | crate::ast::BinaryOp::GreaterEquals
        ))
        .then_some(left_type)
        .flatten()
    }

    fn index_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Index { target, index, .. } = expression else { return None };
        self.validate_index_access(target, index)
            .ok()
            .map(|type_name| super::super::analyzer::canonical_type_name(&type_name))
    }

    fn field_type_name(&self, expression: &Expr) -> Option<String> {
        if !matches!(expression, Expr::FieldAccess { .. }) {
            return None;
        }
        self.resolved_type_name(expression)
            .map(|type_name| super::super::analyzer::canonical_type_name(&type_name))
    }

    fn binding_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Identifier { name, span, .. } = expression else { return None };
        let index = self.binding(name, *span).ok()?;
        self.binding_type_names.get(&index).map(|type_name| {
            let normalized = type_name.clone();
            super::super::analyzer::canonical_type_name(&normalized)
        })
    }

    fn constant_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Identifier { name, .. } = expression else { return None };
        self.constant_type(name).map(super::super::analyzer::canonical_type_name)
    }

    fn expression_case_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::Case { branches, span, .. } = expression else { return None };
        if let Some(type_name) = self.case_result_types.get(&self.expression_cache_key(*span)) {
            return Some(super::super::analyzer::canonical_type_name(type_name));
        }
        if let Some(expected) = self.expected_expression_type.as_ref() {
            return Some(super::super::analyzer::canonical_type_name(expected));
        }
        // A `return` inside a block branch leaves the verb; it is not the
        // value of the `case`. Diverging branches contribute no type.
        branches
            .iter()
            .find_map(|branch| super::super::analyzer::case_branch_type(self, &branch.body))
    }

    fn expression_if_type_name(&self, expression: &Expr) -> Option<String> {
        let Expr::If { then_branch, else_branch, span, .. } = expression else { return None };
        if let Some(type_name) = self.if_result_types.get(&self.expression_cache_key(*span)) {
            return Some(super::super::analyzer::canonical_type_name(type_name));
        }
        let then_type = block_tail_type_name(self, then_branch);
        let else_type = else_branch.as_ref().and_then(|branch| match branch {
            crate::ast::IfBranch::Block(block) => block_tail_type_name(self, block),
            crate::ast::IfBranch::ElseIf(expression) => self.expression_type_name(expression),
        });
        if then_branch.always_leaves() {
            return else_type;
        }
        if else_branch.as_ref().is_some_and(|branch| branch.always_leaves()) {
            return then_type;
        }
        then_type.filter(|found| else_type.as_ref() == Some(found))
    }
}

fn block_tail_builtin_type(analyzer: &Analyzer, block: &crate::ast::Block) -> Option<BuiltinType> {
    let crate::ast::Stmt::Expression { expression, span, .. } = block.statements.last()? else {
        return None;
    };
    (span.end == expression_span(expression).end)
        .then(|| analyzer.expression_type(expression))
        .flatten()
}

fn block_tail_type_name(analyzer: &Analyzer, block: &crate::ast::Block) -> Option<String> {
    let crate::ast::Stmt::Expression { expression, span, .. } = block.statements.last()? else {
        return None;
    };
    (span.end == expression_span(expression).end)
        .then(|| analyzer.expression_type_name(expression))
        .flatten()
}
