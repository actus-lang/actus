use crate::ast::{Block, Expr, ForBinding, Role};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::Analyzer;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};

impl Analyzer {
    /// REQ-OWN-0065: the range binding must be `erg`. REQ-CLEAN-0071: `break`, `continue` and `return`
    /// use the cleanup plan of the loop.
    pub(in crate::semantic::analyzer) fn visit_for_range(
        &mut self,
        binding: &ForBinding,
        start: &Expr,
        end: &Expr,
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if binding.role != Role::Erg {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: "for".to_owned(),
                    parameter: "range binding must use `erg`".to_owned(),
                },
                span: binding.span,
            });
        }
        let parsed_type = self.for_range_type(binding, start)?;
        let type_name = crate::ast::TypeName::builtin(
            parsed_type.name.clone(),
            parsed_type.arguments.clone(),
            parsed_type.reference_role.clone(),
            parsed_type.span,
        );
        self.visit_expression_with_expected(start, Some(&type_name))?;
        self.visit_expression_with_expected(end, Some(&type_name))?;
        self.enter_scope(body.span);
        self.loop_boundaries.push(self.scopes.len() - 1);
        self.enter_loop_ownership(body);
        let binding_type = self.resolve_binding_type(Some(&type_name), start, span)?;
        self.bind(Role::Erg, binding.name.clone(), binding_type, binding.span)?;
        let index = self.binding(&binding.name, binding.span)?;
        self.binding_type_names.insert(index, type_name.clone());
        let result = self.visit_block(body);
        let result = self.leave_loop_ownership(body, true, result);
        self.loop_boundaries.pop();
        self.leave_scope();
        result
    }

    /// The integer type of a range binding: its annotation, or without one
    /// the type of the range's start, which is `Int` for a plain literal.
    fn for_range_type(
        &mut self,
        binding: &ForBinding,
        start: &Expr,
    ) -> Result<crate::ast::TypeName, SemanticError> {
        let declared = match binding.ty.as_deref() {
            Some(name) => name.to_owned(),
            None => {
                self.visit_expression(start)?;
                self.expression_type_name(start).unwrap_or_else(|| "Int".to_owned())
            }
        };
        let parsed_type = crate::semantic::calls::parse_type_name_key(&declared, binding.span);
        let is_integer = |parsed: &crate::ast::TypeName| {
            parsed.name == "Int"
                || matches!(
                    crate::ast::primitive_type(&parsed.name),
                    Some(crate::ast::PrimitiveType::Integer { .. })
                )
        };
        match parsed_type {
            Some(parsed) if is_integer(&parsed) => Ok(parsed),
            other => Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "for".to_owned(),
                    parameter: "range binding".to_owned(),
                    expected: "integer".to_owned(),
                    found: other.map_or(declared, |parsed| parsed.name),
                },
                span: binding.span,
            }),
        }
    }

    /// A loop over an array counts its elements from zero. REQ-CG-0048: the zero that the loop
    /// counts from is not written in the verb, so it takes an identity that follows those of
    /// the verb.
    pub(in crate::semantic::analyzer) fn visit_for_array(
        &mut self,
        binding: &ForBinding,
        collection: &Expr,
        body: &Block,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.visit_expression(collection)?;
        let looped = self.place_type(collection);
        if !looped.is_some_and(|type_name| type_name.is_language_type("Array")) {
            return Err(SemanticError {
                kind: SemanticErrorKind::TypeMismatch {
                    callee: "for".to_owned(),
                    parameter: "array source".to_owned(),
                    expected: "fixed Array".to_owned(),
                    found: "non-array".to_owned(),
                },
                span,
            });
        }
        let zero = Expr::Integer {
            value: "0".to_owned(),
            suffix: binding.ty.clone(),
            span: binding.span,
            id: self.operand_node_ids.fresh(),
        };
        self.visit_for_range(binding, &zero, &zero, body, span)
    }
}
