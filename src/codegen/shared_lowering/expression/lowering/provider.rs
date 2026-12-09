use super::*;
use crate::codegen::shared_lowering::aggregate_assignment::assign_aggregate_loan;

impl BackendExpressionProvider for SharedExpressionProvider<'_> {
    fn lower_unit_call(
        &mut self,
        callee: &str,
        arguments: &[crate::ast::Argument],
        span: crate::lexer::SourceSpan,
        instructions: &mut Vec<crate::codegen::BackendInstruction>,
    ) -> Result<(), crate::codegen::BackendContractError> {
        let expression = crate::ast::Expr::Call {
            callee: callee.to_owned(),
            resolved_type: None,
            generic_arguments: Vec::new(),
            arguments: arguments.to_vec(),
            span,
        };
        calls::lower_unit_call(self, &expression, instructions)
    }

    fn supports_range_loops(&self) -> bool {
        true
    }
    fn supports_array_loops(&self) -> bool {
        true
    }
    fn array_capacity(
        &self,
        value: BackendValueId,
        span: SourceSpan,
    ) -> Result<u32, BackendContractError> {
        let Some(type_name) = self.nominal_type(value) else {
            return Err(unsupported(span, "array loop collection has no nominal type"));
        };
        if type_name.name != "Array" || type_name.arguments.len() != 2 {
            return Err(unsupported(span, "array loop requires a fixed array collection"));
        }
        type_name.arguments[1]
            .name
            .parse::<u32>()
            .map_err(|_| unsupported(span, "array capacity is not a concrete integer"))
    }

    fn enter_loop(&mut self) {
        self.loop_depth += 1;
    }

    fn exit_loop(&mut self) {
        self.loop_depth = self.loop_depth.saturating_sub(1);
    }
    fn value_type(&self, value: BackendValueId) -> Option<BackendValueType> {
        self.value_type(value)
    }

    fn nominal_type(&self, value: BackendValueId) -> Option<crate::ast::TypeName> {
        self.nominal_type(value).cloned()
    }

    fn remember_nominal_type(&mut self, value: BackendValueId, type_name: crate::ast::TypeName) {
        self.remember_nominal_type(value, type_name);
    }

    fn copy_value_metadata(&mut self, source: BackendValueId, target: BackendValueId) {
        state::copy_value_metadata(self, source, target);
    }

    fn mark_literal_typed(&mut self, value: BackendValueId) {
        self.literal_typed.insert(value);
    }

    fn is_literal_typed(&self, value: BackendValueId) -> bool {
        self.literal_typed.contains(&value)
    }

    fn allocate_value(&mut self, ty: BackendValueType) -> BackendValueId {
        let value = self.allocate();
        self.remember_value(value, ty);
        value
    }

    fn set_binding_value(&mut self, name: &str, value: BackendValueId) {
        state::set_binding_value(self, name, value);
    }

    fn binding_value(&self, name: &str) -> Option<BackendValueId> {
        self.binding_value(name)
    }

    fn is_aggregate_loan(&self, name: &str) -> bool {
        self.aggregate_loan_parameter(name).is_some()
    }

    fn snapshot_bindings(&self) -> std::collections::BTreeMap<String, BackendValueId> {
        state::snapshot_bindings(self)
    }

    fn append_parameter_writebacks(&self, instructions: &mut Vec<BackendInstruction>) {
        instructions.extend(self.scalar_loan_writebacks());
    }
    fn snapshot_scalar_loan_bindings(&self) -> Vec<(String, BackendValueId)> {
        self.scalar_loan_parameters
            .iter()
            .filter_map(|(name, _, _, _)| {
                self.binding_value(name).map(|value| (name.clone(), value))
            })
            .collect()
    }
    fn restore_scalar_loan_bindings(&mut self, bindings: &[(String, BackendValueId)]) {
        for (name, value) in bindings {
            state::set_binding_value(self, name, *value);
        }
    }
    fn scalar_loan_binding_names(&self) -> Vec<String> {
        self.scalar_loan_parameters.iter().map(|(name, _, _, _)| name.clone()).collect()
    }
    fn enter_scope(&mut self, span: SourceSpan) {
        self.locals.push(BTreeMap::new());
        self.scope_spans.push(span);
    }
    /// Closes the innermost scope. Its cleanup is not emitted here: the
    /// lowering runs it where the scope's fallthrough path ends
    /// (`emit_scope_end`) and every other exit runs its own list.
    fn exit_scope(
        &mut self,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        self.locals.pop();
        self.scope_spans.pop();
        Ok(())
    }

    fn exit_scope_without_cleanup(&mut self) -> Result<(), BackendContractError> {
        self.locals.pop();
        self.scope_spans.pop();
        Ok(())
    }

    fn emit_scope_end(&mut self, span: SourceSpan, instructions: &mut Vec<BackendInstruction>) {
        cleanup::emit_scope_end(self, span, instructions);
    }

    fn has_return_exit(&self, span: SourceSpan) -> bool {
        self.exits.is_some_and(|exits| exits.return_exit(span).is_some())
    }

    fn emit_return_cleanup(
        &mut self,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        cleanup::emit_return_exit(self, span, instructions)
    }

    fn is_temporary(&self, span: SourceSpan) -> bool {
        self.exits.is_some_and(|exits| exits.temporary(span).is_some())
    }

    fn release_temporary(
        &mut self,
        span: SourceSpan,
        value: BackendValueId,
        instructions: &mut Vec<BackendInstruction>,
    ) {
        cleanup::track_temporaries(self, span, value, instructions);
    }

    fn emit_loop_cleanup(
        &mut self,
        span: SourceSpan,
        kind: LoopExitKind,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        cleanup::emit_loop_exit(self, span, kind, instructions)
    }

    fn drop_binding(
        &mut self,
        name: &str,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        if self.binding_value(name).is_none() {
            return Err(unsupported(span, "explicit drop binding is not lowered"));
        }
        cleanup::emit_explicit_drop(self, span, instructions);
        Ok(())
    }
    fn bind_owner(
        &mut self,
        name: &str,
        value: BackendValueId,
        declared_type: Option<&str>,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let value = state::coerce_owner_value(self, value, declared_type, span, instructions)?;
        let value = if self.is_aggregate_place(value) {
            let BackendValueType::Aggregate { layout } = self
                .value_type(value)
                .ok_or_else(|| unsupported(span, "aggregate owner value has no layout"))?
            else {
                return Err(unsupported(span, "aggregate owner value has an invalid type"));
            };
            let copy = self.allocate_value(BackendValueType::Aggregate { layout });
            if let Some(type_name) = self.nominal_type(value).cloned() {
                self.remember_nominal_type(copy, type_name);
            }
            instructions.push(BackendInstruction::AggregateCopy {
                result: copy,
                source: value,
                layout,
                span,
            });
            self.remember_heap_owned_aggregate(copy, layout);
            copy
        } else {
            value
        };
        if let Some(declared_type) = self.nominal_type(value).cloned()
            && self.layouts.layout_for(&declared_type).is_some()
        {
            self.remember_nominal_type(value, declared_type);
        }
        let Some(scope) = self.locals.last_mut() else {
            return Err(unsupported(span, "scalar owner declaration has no active lexical scope"));
        };
        scope.insert(name.to_owned(), value);
        Ok(())
    }

    fn assign_owner(
        &mut self,
        name: &str,
        value: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let value = self.materialize_aggregate_assignment(value, span, instructions)?;
        let value = state::retype_assigned_literal(self, name, value, instructions);
        if let Some((destination, layout)) = self.aggregate_loan_parameter(name) {
            assign_aggregate_loan(self, destination, value, layout, span, instructions)?;
            return Ok(());
        }
        cleanup::emit_replacement(self, span, instructions);
        if self.locals.is_empty() {
            return Err(unsupported(span, "scalar assignment has no active lexical scope"));
        }
        if self.locals.last().is_some_and(|scope| scope.contains_key(name)) {
            let scope_index = self.locals.len() - 1;
            self.locals[scope_index].insert(name.to_owned(), value);
            return Ok(());
        }
        if let Some(scope_index) = self
            .locals
            .iter()
            .enumerate()
            .rev()
            .skip(1)
            .find_map(|(index, scope)| scope.contains_key(name).then_some(index))
        {
            self.locals[scope_index].insert(name.to_owned(), value);
            return Ok(());
        }
        if self.parameters.contains_key(name) {
            self.parameters.insert(name.to_owned(), value);
            return Ok(());
        }
        Err(unsupported(
            span,
            format!(
                "scalar assignment for `{name}` requires a local owner in the current lexical scope"
            ),
        ))
    }

    fn assign_aggregate_owner(
        &mut self,
        name: &str,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let Expr::StructLit { fields, .. } = value else {
            return Err(unsupported(span, "aggregate assignment requires a struct literal"));
        };
        if self.exits.and_then(|exits| exits.replacement(span)).is_some() {
            return aggregate::assign_struct_literal_owner(self, name, fields, span, instructions);
        }
        let object = Expr::Identifier { name: name.to_owned(), span };
        for field in fields {
            aggregate::lower_field_assignment(
                self,
                &object,
                &field.name,
                &field.value,
                field.span,
                instructions,
            )?;
        }
        Ok(())
    }

    fn lower_integer_binary(
        &mut self,
        operation: BackendIntegerBinaryOp,
        left: BackendValueId,
        right: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        self.lower_integer_binary_impl(operation, left, right, span, instructions)
    }

    fn lower_expression(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        dispatch::lower_expression(self, expression, instructions)
    }

    fn lower_discarded_expression(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        if let Expr::Constructor { variant: method, arguments, enum_type: result_type, span } =
            expression
            && result_type.name == "Result"
            && result_type.arguments.len() == 2
            && matches!(method.as_str(), "Ok" | "Err")
            && arguments.len() == 1
        {
            let payload = self.lower_expression(&arguments[0].expression, instructions)?;
            let payload_type = self
                .value_type(payload)
                .ok_or_else(|| unsupported(*span, "Result payload type is unavailable"))?;
            if matches!(payload_type, BackendValueType::Bool | BackendValueType::Integer { .. }) {
                return Ok(());
            }
            let value =
                crate::codegen::shared_lowering::constructors::lower_result_constructor_payload(
                    self,
                    result_type,
                    method,
                    payload,
                    payload_type,
                    *span,
                    instructions,
                )?;
            // The constructed value is a temporary like any other: the exit lists release it
            // after this expression (see `drop(value);`).
            super::super::cleanup::track_temporaries(self, *span, value, instructions);
            return Ok(());
        }
        self.lower_expression(expression, instructions).map(|_| ())
    }

    fn coerce_return_value(
        &mut self,
        value: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let return_type = self.return_types.get(&self.verb_name).copied().flatten();
        state::coerce_value_to_type(self, value, return_type, span, instructions)
    }

    fn lower_try_error_value(
        &mut self,
        source: BackendValueId,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        let return_type = self.return_types.get(&self.verb_name).copied().flatten();
        case::lower_try_error_value(self, source, return_type, span, instructions)
    }

    fn coerce_value_to_type(
        &mut self,
        value: BackendValueId,
        target: Option<BackendValueType>,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        state::coerce_value_to_type(self, value, target, span, instructions)
    }

    fn lower_enum_variant_condition_value(
        &mut self,
        subject: BackendValueId,
        variant: &str,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        case::lower_enum_variant_condition_value(self, subject, variant, span, instructions)
    }

    fn bind_enum_variant_payload(
        &mut self,
        subject: BackendValueId,
        variant: &str,
        payload: Option<&VariantPayload>,
        mode: CaseMode,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        case::bind_enum_variant_payload(self, subject, variant, payload, mode, span, instructions)
    }

    fn callee_for(
        &mut self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<SymbolIdentity, BackendContractError> {
        calls::callee_for(self, callee, span)
    }

    fn call_produces_value(&self, callee: &str) -> bool {
        self.return_types.get(callee).is_some_and(Option::is_some)
    }

    fn lower_array_element(
        &mut self,
        collection: &Expr,
        index: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        aggregate::lower_array_element(self, collection, index, span, instructions)
    }

    fn assign_field(
        &mut self,
        object: &Expr,
        field: &str,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        aggregate::lower_field_assignment(self, object, field, value, span, instructions)
    }

    fn assign_index(
        &mut self,
        target: &Expr,
        index: &Expr,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        aggregate::lower_array_element_assignment(self, target, index, value, span, instructions)
    }

    fn compound_assign_field(
        &mut self,
        object: &Expr,
        field: &str,
        operator: crate::ast::CompoundAssignmentOp,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        aggregate::lower_field_compound_assignment(
            self,
            object,
            field,
            operator,
            value,
            span,
            instructions,
        )
    }

    fn compound_assign_index(
        &mut self,
        target: &Expr,
        index: &Expr,
        operator: crate::ast::CompoundAssignmentOp,
        value: &Expr,
        span: SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        array_ops::lower_array_element_compound_assignment(
            self,
            target,
            index,
            operator,
            value,
            span,
            instructions,
        )
    }
}
