use super::contract::unsupported;
use super::{
    BackendContractError, BackendFailure, BackendInstruction, BackendIntegerBinaryOp,
    BackendValueId, SymbolIdentity,
};
use crate::ast::{CompoundAssignmentOp, Expr};
use crate::codegen::BackendValueType;
use crate::lexer::SourceSpan;
use crate::semantic::LoopExitKind;

pub trait BackendBodyProvider {
    fn value_for(&self, expression: &Expr) -> Result<BackendValueId, BackendContractError>;
    fn failure_for(
        &self,
        _expression: &Expr,
    ) -> Result<Option<BackendFailure>, BackendContractError> {
        Ok(None)
    }

    fn callee_for(
        &self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<SymbolIdentity, BackendContractError>;
}

pub trait BackendExpressionProvider {
    /// Why no action of `verb` can happen: a participant that it takes exists in no program.
    /// Its body stands for nothing then.
    fn never_acts(&self, _verb: &crate::ast::VerbDecl) -> Option<String> {
        None
    }

    fn enter_loop(&mut self) {}

    fn exit_loop(&mut self) {}

    /// Records that the lowering itself declares the binding `name`, for a part of a statement.
    fn declare_step(&mut self, _name: &str) {}

    fn supports_range_loops(&self) -> bool {
        false
    }

    fn supports_array_loops(&self) -> bool {
        false
    }

    /// Lowers the collection of a loop over an array as the place that it names, and gives the
    /// number of its elements.
    fn lower_array_collection(
        &mut self,
        _collection: &Expr,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<u32, BackendContractError> {
        Err(unsupported(span, "fixed-array iteration"))
    }

    fn value_type(&self, _value: BackendValueId) -> Option<BackendValueType> {
        None
    }

    fn nominal_type(&self, _value: BackendValueId) -> Option<crate::ast::TypeName> {
        None
    }

    fn remember_nominal_type(&mut self, _value: BackendValueId, _type_name: crate::ast::TypeName) {}

    fn copy_value_metadata(&mut self, _source: BackendValueId, _target: BackendValueId) {}

    /// Whether `value` is a large aggregate that owns its heap block (REQ-CG-0026).
    fn owns_heap_block(&self, _value: BackendValueId) -> bool {
        false
    }

    /// Records that `value`, which carries a block owned by the binding it is
    /// the value of, owns that block, as at a loop's block parameter (REQ-CG-0026).
    fn remember_owned_heap_block(&mut self, _value: BackendValueId) {}

    /// Whether the binding declared at `span` observes a place, which another owner keeps.
    fn observes(&self, _span: SourceSpan) -> bool {
        false
    }

    /// Empties the arena that `place` has, when the assignment of `value` to it at `span` does
    /// that and nothing else (REQ-CLEAN-0068).
    fn refill_arena(
        &mut self,
        _place: &crate::ast::Place,
        _value: &Expr,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<bool, BackendContractError> {
        Ok(false)
    }

    /// `value` in a heap block of its own: a large aggregate that owns no
    /// block is copied into a new one, with the copy appended to
    /// `instructions`; any other value is returned as it is (REQ-CG-0028).
    fn own_heap_block(
        &mut self,
        value: BackendValueId,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> BackendValueId {
        value
    }

    /// The value that `expression` moved, in storage of its own: a struct, an array or an enum read
    /// out of a field or an element is still in the storage of its old owner.
    fn take_moved_value(
        &mut self,
        _expression: &Expr,
        value: BackendValueId,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Ok(value)
    }

    /// Records that only unsuffixed literals gave `value` its integer type.
    fn mark_literal_typed(&mut self, _value: BackendValueId) {}

    /// Whether only unsuffixed literals gave `value` its integer type, as for
    /// the merge of a conditional value of literals.
    fn is_literal_typed(&self, _value: BackendValueId) -> bool {
        false
    }

    fn allocate_value(&mut self, _ty: BackendValueType) -> BackendValueId {
        BackendValueId(u32::MAX)
    }

    fn set_binding_value(&mut self, _name: &str, _value: BackendValueId) {}

    /// Whether `name` is an `ins` parameter that holds an aggregate on loan:
    /// its value is the address of the caller's storage, which an assignment
    /// writes through and a loop must not copy.
    fn is_aggregate_loan(&self, _name: &str) -> bool {
        false
    }

    fn binding_value(&self, _name: &str) -> Option<BackendValueId> {
        None
    }

    fn snapshot_bindings(&self) -> std::collections::BTreeMap<String, BackendValueId> {
        std::collections::BTreeMap::new()
    }

    /// The instructions a verb starts with, before its body: the reads of the
    /// parameters that are lent by the address of one word.
    fn entry_prologue(&mut self) -> Vec<BackendInstruction> {
        Vec::new()
    }

    fn append_parameter_writebacks(&self, _instructions: &mut Vec<BackendInstruction>) {}

    fn scalar_loan_binding_names(&self) -> Vec<String> {
        Vec::new()
    }

    fn lower_array_element(
        &mut self,
        _collection: &Expr,
        _index: &Expr,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Err(unsupported(span, "fixed-array element access"))
    }

    fn enter_scope(&mut self, _span: SourceSpan) {}

    fn exit_scope(
        &mut self,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Ok(())
    }

    fn exit_scope_without_cleanup(&mut self) -> Result<(), BackendContractError> {
        Ok(())
    }

    /// Emits the cleanup of the scope at `span` where its fallthrough path
    /// ends: the analyzer's list for that scope end, with the values the
    /// lowering holds at this point (ADR-0125).
    fn emit_scope_end(&mut self, _span: SourceSpan, _instructions: &mut Vec<BackendInstruction>) {}

    /// Emits the cleanup of the `break` or `continue` at `span`: the
    /// analyzer's list for that exit (ADR-0125).
    fn emit_loop_cleanup(
        &mut self,
        _span: SourceSpan,
        _kind: LoopExitKind,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Ok(())
    }

    /// Whether the analyzer planned an exit list for a `return` at `span`. The
    /// arms of a returned `case` or `if` have lists of their own, while an
    /// `if` that the lowering synthesised itself (from `return a && b`) has
    /// none and leaves through the list of the `return` statement it came from.
    fn has_return_exit(&self, _span: SourceSpan) -> bool {
        false
    }

    /// Emits the cleanup of the `return` statement, or `?` failure exit, at
    /// `span` before it leaves the verb: the analyzer's list for that exit,
    /// every open scope innermost first (ADR-0125).
    fn emit_return_cleanup(
        &mut self,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Ok(())
    }

    /// Whether the analyzer recorded the value of the expression at `span` as
    /// a temporary that no binding receives (ADR-0125).
    fn is_temporary(&self, _span: SourceSpan) -> bool {
        false
    }

    /// Releases `value`, the temporary that the expression at `span` produced
    /// and that this expression is also the last reader of, as the
    /// analyzer's release of that temporary says (ADR-0125).
    fn release_temporary(
        &mut self,
        _span: SourceSpan,
        _value: BackendValueId,
        _instructions: &mut Vec<BackendInstruction>,
    ) {
    }

    fn drop_binding(
        &mut self,
        _name: &str,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "explicit drop"))
    }

    fn bind_owner(
        &mut self,
        _name: &str,
        _value: BackendValueId,
        _declared_type: Option<&str>,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "owner declaration"))
    }

    fn assign_owner(
        &mut self,
        _name: &str,
        _value: BackendValueId,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "assignment"))
    }

    fn assign_aggregate_owner(
        &mut self,
        _name: &str,
        _value: &Expr,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "aggregate assignment"))
    }

    fn assign_field(
        &mut self,
        _object: &Expr,
        _field: &str,
        _value: BackendValueId,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "aggregate field assignment"))
    }

    fn assign_index(
        &mut self,
        _target: &Expr,
        _index: &Expr,
        _value: BackendValueId,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "fixed-array element assignment"))
    }

    fn compound_assign_field(
        &mut self,
        _object: &Expr,
        _field: &str,
        _operator: CompoundAssignmentOp,
        _value: &Expr,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "aggregate field compound assignment"))
    }

    fn compound_assign_index(
        &mut self,
        _target: &Expr,
        _index: &Expr,
        _operator: CompoundAssignmentOp,
        _value: &Expr,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "fixed-array element compound assignment"))
    }

    fn lower_integer_binary(
        &mut self,
        _operation: BackendIntegerBinaryOp,
        _left: BackendValueId,
        _right: BackendValueId,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Err(unsupported(span, "integer binary operation"))
    }

    fn lower_expression(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError>;

    fn lower_discarded_expression(
        &mut self,
        expression: &Expr,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        self.lower_expression(expression, instructions).map(|_| ())
    }

    fn coerce_return_value(
        &mut self,
        value: BackendValueId,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Ok(value)
    }

    /// The `Err` value that a `?` whose operand is `source` returns from the
    /// verb, in the layout of the verb's own `Result` (BUG-0220). A provider
    /// without that layout returns `source` as it is.
    fn lower_try_error_value(
        &mut self,
        source: BackendValueId,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Ok(source)
    }

    fn coerce_value_to_type(
        &mut self,
        value: BackendValueId,
        _target: Option<BackendValueType>,
        _span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Ok(value)
    }

    fn lower_enum_variant_condition_value(
        &mut self,
        _subject: BackendValueId,
        _variant: &str,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, BackendContractError> {
        Err(unsupported(span, "enum case matching"))
    }

    /// The place of the payload slot that each argument of the constructor, or each sub-pattern
    /// of the pattern, `_node` stands for, as the analysis recorded it.
    fn recorded_slots(&self, _node: crate::ast::NodeId) -> Option<&[usize]> {
        None
    }

    /// Binds each of the names `_bindings` to what the payload slot at its place holds.
    fn bind_enum_variant_payload(
        &mut self,
        _subject: BackendValueId,
        _variant: &str,
        _bindings: &[(&str, usize)],
        _mode: crate::ast::CaseMode,
        span: SourceSpan,
        _instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        Err(unsupported(span, "enum case payload binding"))
    }

    fn failure_for(
        &mut self,
        _expression: &Expr,
    ) -> Result<Option<BackendFailure>, BackendContractError> {
        Ok(None)
    }

    fn callee_for(
        &mut self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<SymbolIdentity, BackendContractError>;

    /// Whether the parameter of `callee` that `argument`, the argument written
    /// at `written`, is given to takes a scalar: a value, not a participant.
    fn parameter_is_scalar(
        &self,
        _callee: &str,
        _written: usize,
        _argument: &crate::ast::Argument,
    ) -> bool {
        false
    }

    /// Whether each part of `value`, a struct literal or a constructor, fills a slot that only
    /// observes it: a part that names a participant, and not a value or an owner that the slot
    /// takes over.
    fn observed_parts(&self, value: &Expr) -> Vec<bool> {
        vec![false; value.evaluated_parts().len()]
    }

    /// Whether a call of `callee` is lowered as an expression, also where nothing takes its value.
    fn call_produces_value(&self, _callee: &str) -> bool {
        false
    }

    /// Lowers the call of `callee` with `arguments`, written at `span`, whose value nothing
    /// takes. REQ-CG-0048: `id` is the identity of the call, which a provider that reads the
    /// call as an expression gives to that expression.
    fn lower_unit_call(
        &mut self,
        callee: &str,
        arguments: &[crate::ast::Argument],
        (span, _id): (SourceSpan, crate::ast::NodeId),
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<(), BackendContractError> {
        let values = arguments
            .iter()
            .map(|argument| self.lower_expression(&argument.expression, instructions))
            .collect::<Result<Vec<_>, _>>()?;
        instructions.push(BackendInstruction::Call {
            callee: self.callee_for(callee, span)?,
            arguments: values,
            result: None,
            span,
        });
        Ok(())
    }
}
