use super::*;
use crate::ast::{BinaryOp, TypeName};

pub(in crate::codegen::shared_lowering) fn lower_unit_call(
    provider: &mut SharedExpressionProvider<'_>,
    expression: &Expr,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<(), BackendContractError> {
    calls::lower_unit_call(provider, expression, instructions)
}

impl SharedExpressionProvider<'_> {
    pub(in crate::codegen::shared_lowering) fn return_type_for(
        &self,
        callee: &str,
    ) -> Option<Option<BackendValueType>> {
        self.return_types.get(callee).copied().or_else(|| {
            callee.rsplit_once("::").and_then(|(_, member)| self.return_types.get(member).copied())
        })
    }

    pub(in crate::codegen::shared_lowering) fn call_returns_unit(&self, callee: &str) -> bool {
        self.return_type_for(callee).is_some_and(|return_type| return_type.is_none())
    }

    pub(in crate::codegen::shared_lowering::expression) fn lower_method_call(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        if arena::is_place_call(self, expression) {
            return arena::lower_place(self, expression, instructions);
        }
        if let Some(result) = calls::lower_dynamic_method(self, expression, instructions)? {
            return Ok(result);
        }
        let Expr::MethodCall { receiver, method, arguments, span, .. } = expression else {
            return Err(unsupported(expression_span(expression), "method call expected"));
        };
        let receiver_is_binding = self.is_binding_receiver(receiver);
        if !receiver_is_binding {
            return super::super::super::constructors::lower_method_call(
                self,
                expression,
                instructions,
            );
        }
        let receiver_value = if let Some(address) = self.scalar_loan_parameter_address(receiver) {
            address
        } else {
            dispatch::lower_expression(self, receiver, instructions)?
        };
        let receiver_type = self
            .nominal_type(receiver_value)
            .ok_or_else(|| unsupported(*span, "performance receiver has no nominal type"))?
            .clone();
        let key = (self.performance_lookup_key(&receiver_type), method.clone());
        let callee = self.method_callee(&key, &receiver_type, method, *span)?;
        let mut lowered_arguments = vec![receiver_value];
        for argument in arguments {
            lowered_arguments.push(dispatch::lower_expression(
                self,
                &argument.expression,
                instructions,
            )?);
        }
        let result_type = self.method_result_type(&key, &receiver_type, method);
        let result = result_type.map(|_| self.allocate());
        if let (Some(result), Some(result_type)) = (result, result_type) {
            self.remember_call_result(result, result_type, &key, method);
        }
        instructions.push(BackendInstruction::Call {
            callee,
            arguments: lowered_arguments,
            result,
            span: *span,
        });
        result.ok_or_else(|| unsupported(*span, "unit performance method cannot produce a value"))
    }

    /// A concrete receiver type that has no performance of this name calls an
    /// ordinary verb of that name when one exists (`Cursor.seek` next to
    /// `File`'s performance of `Seeker.seek`). Only a receiver with no layout of
    /// its own, such as a role behind `dynamic`, falls back to the one
    /// performance that carries the name.
    fn prefers_ordinary_verb(&self, receiver_type: &TypeName, method: &str) -> bool {
        self.parameter_modes.contains_key(method)
            && self.layouts.layout_for(receiver_type).is_some()
    }

    fn method_callee(
        &self,
        key: &(String, String),
        receiver_type: &TypeName,
        method: &str,
        span: SourceSpan,
    ) -> Result<SymbolIdentity, BackendContractError> {
        let ordinary = || {
            self.return_types
                .contains_key(method)
                .then(|| calls::callee_for(self, method, span).ok())
                .flatten()
        };
        let by_name = || {
            let candidates = self
                .performance_symbols
                .iter()
                .filter(|((_, candidate), _)| candidate == method)
                .map(|(_, symbol)| symbol)
                .collect::<Vec<_>>();
            (candidates.len() == 1).then(|| candidates[0].clone())
        };
        let prefer_ordinary = self.prefers_ordinary_verb(receiver_type, method);
        self.performance_symbols
            .get(key)
            .cloned()
            .or_else(|| if prefer_ordinary { ordinary() } else { None })
            .or_else(by_name)
            .or_else(ordinary)
            .ok_or_else(|| unsupported(span, "method has no static symbol"))
    }

    fn performance_lookup_key(&self, type_name: &TypeName) -> String {
        type_name.canonical_lookup_key()
    }

    /// REQ-CG-0012: the `abs dynamic` object a method call is made on, and
    /// its role, when the receiver is a binding that holds one.
    pub(in crate::codegen::shared_lowering) fn dynamic_receiver(
        &self,
        receiver: &Expr,
    ) -> Option<(BackendValueId, String)> {
        let Expr::Identifier { name, .. } = receiver else { return None };
        let value = self.binding_value(name)?;
        Some((value, self.dynamic_object_role(value)?.to_owned()))
    }

    fn is_binding_receiver(&self, expression: &Expr) -> bool {
        match expression {
            Expr::Identifier { name, .. } => self.binding_value(name).is_some(),
            Expr::FieldAccess { object, .. } | Expr::Index { target: object, .. } => {
                self.is_binding_receiver(object)
            }
            _ => false,
        }
    }

    fn scalar_loan_parameter_address(&self, expression: &Expr) -> Option<BackendValueId> {
        let Expr::Identifier { name, .. } = expression else { return None };
        self.scalar_loan_parameters
            .iter()
            .find(|(parameter, _, _, _)| parameter == name)
            .map(|(_, address, _, _)| *address)
    }

    fn method_result_type(
        &self,
        key: &(String, String),
        receiver_type: &TypeName,
        method: &str,
    ) -> Option<BackendValueType> {
        let ordinary = || self.return_types.get(method).copied().flatten();
        let by_name = || {
            let candidates = self
                .performance_return_types
                .iter()
                .filter(|((_, candidate), _)| candidate == method)
                .filter_map(|(_, ty)| *ty)
                .collect::<Vec<_>>();
            (candidates.len() == 1).then(|| candidates[0])
        };
        let prefer_ordinary = self.prefers_ordinary_verb(receiver_type, method);
        self.performance_return_types
            .get(key)
            .copied()
            .flatten()
            .or_else(|| if prefer_ordinary { ordinary() } else { None })
            .or_else(by_name)
            .or_else(ordinary)
    }

    fn remember_call_result(
        &mut self,
        result: BackendValueId,
        result_type: BackendValueType,
        key: &(String, String),
        method: &str,
    ) {
        self.remember_value(result, result_type);
        let nominal_type = self
            .performance_return_nominal_types
            .get(key)
            .and_then(Option::as_ref)
            .or_else(|| self.return_nominal_types.get(method).and_then(Option::as_ref));
        if let Some(nominal_type) = nominal_type {
            self.remember_nominal_type(result, nominal_type.clone());
        }
        if let Some(payload_types) = self.return_payload_types.get(method) {
            for (discriminant, payload_type) in payload_types.iter().enumerate() {
                if let Some(payload_type) = payload_type {
                    self.remember_enum_payload(result, discriminant as u32, *payload_type);
                }
            }
        }
    }

    pub(in crate::codegen::shared_lowering::expression) fn lower_unary(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let Expr::Unary { operator, expression, span } = expression else {
            return Err(unsupported(expression_span(expression), "unary expression expected"));
        };
        if let (UnaryOp::Negate, Expr::Integer { value, suffix, span: literal_span }) =
            (operator, expression.as_ref())
        {
            // `-N` is one constant, so the type minimum needs no runtime negation.
            let negated = Expr::Integer {
                value: format!("-{value}"),
                suffix: suffix.clone(),
                span: *literal_span,
            };
            return self.lower_expression(&negated, instructions);
        }
        let operand = self.lower_expression(expression, instructions)?;
        if let Some(float_type @ BackendValueType::Float { .. }) = self.value_type(operand) {
            return self.lower_float_negation(*operator, operand, float_type, *span, instructions);
        }
        let operation = match operator {
            UnaryOp::Negate => BackendIntegerUnaryOp::TrappingNegate,
            UnaryOp::WrappingNegate => BackendIntegerUnaryOp::Negate,
            UnaryOp::LogicalNot => BackendIntegerUnaryOp::LogicalNot,
            UnaryOp::BitwiseNot => BackendIntegerUnaryOp::BitwiseNot,
        };
        let result = self.allocate();
        let result_type = if matches!(operator, UnaryOp::LogicalNot) {
            BackendValueType::Bool
        } else {
            self.value_type(operand)
                .ok_or_else(|| unsupported(*span, "integer unary operand type is unavailable"))?
        };
        self.remember_value(result, result_type);
        instructions.push(BackendInstruction::IntegerUnary {
            result,
            operation,
            operand,
            ty: result_type,
            span: *span,
        });
        Ok(result)
    }

    /// Unary `-` on a float is IEEE negation; no other unary operator takes a float.
    fn lower_float_negation(
        &mut self,
        operator: UnaryOp,
        operand: BackendValueId,
        ty: BackendValueType,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        if !matches!(operator, UnaryOp::Negate) {
            return Err(unsupported(span, "only `-` applies to a float operand"));
        }
        let result = self.allocate();
        self.remember_value(result, ty);
        instructions.push(BackendInstruction::FloatNegate { result, operand, ty, span });
        Ok(result)
    }

    pub(in crate::codegen::shared_lowering::expression) fn lower_binary(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let Expr::Binary { left, operator, right, span } = expression else {
            return Err(unsupported(expression_span(expression), "binary expression expected"));
        };
        let (left_literal, right_literal) =
            (left.is_plain_integer_literal(), right.is_plain_integer_literal());
        let left = self.lower_expression(left, instructions)?;
        let right = self.lower_expression(right, instructions)?;
        // A literal on the left takes the type of the other operand. Without
        // this, a binding that holds a constant would look like the literal and
        // be retyped to `Int` instead (ADR-0119).
        let left = match self.value_type(right) {
            Some(right_type)
                if left_literal
                    && !right_literal
                    && !matches!(operator, BinaryOp::ShiftLeft | BinaryOp::ShiftRight) =>
            {
                super::super::state::retype_integer_literal(self, left, right_type, instructions)
            }
            _ => left,
        };
        let Some(operation) = BackendIntegerBinaryOp::from_source(*operator) else {
            return self.lower_compare(left, right, *operator, *span, instructions);
        };
        self.lower_integer_binary(operation, left, right, *span, instructions)
    }
}
