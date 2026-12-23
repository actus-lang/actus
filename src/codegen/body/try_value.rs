use super::contract::unsupported;
use super::statement_blocks::OpenBlock;
use super::try_exits::{exit_return, exit_return_error, try_operand};
use super::{
    BackendBlock, BackendBlockId, BackendBlockParameter, BackendContractError, BackendEdgeArgument,
    BackendExpressionProvider, BackendInstruction, BodyLowering,
};
use crate::ast::{CaseMode, Expr, NamedPattern, PatternBinding, VariantPayload};
use crate::codegen::BackendValueType;
use crate::lexer::SourceSpan;

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    /// Lowers a `?` statement: the block ends with the test of the `Result`
    /// that `expression` produces. The `Err` path returns it from the verb
    /// after the cleanup planned for the `?` at `span` (ADR-0125), and the
    /// statements go on where the `Ok` path leads, in a new block that takes
    /// the payload and binds it to `owner` when there is one, or that the
    /// payload was released before when there is none.
    /// REQ-CLEAN-0050, BUG-0218: the payload the new block receives keeps the nominal type of the
    /// payload, so the owner it is bound to is released by that type.
    /// REQ-CLEAN-0083, BUG-0221: the payload of a `?` statement without an owner is released.
    pub(super) fn lower_try(
        &mut self,
        open: &mut OpenBlock,
        expression: &Expr,
        span: SourceSpan,
        owner: Option<(&str, Option<&str>)>,
    ) -> Result<(), BackendContractError> {
        let source = try_operand(self.provider, expression, open.instructions())?;
        let condition = self.provider.lower_enum_variant_condition_value(
            source,
            "Ok",
            span,
            open.instructions(),
        )?;
        let ok_block = self.allocate_block();
        let error_block = self.allocate_block();
        let next = self.allocate_block();
        let mut ok_instructions;
        let (mut parameters, mut arguments, mut instructions) = Default::default();
        if let Some((name, declared_type)) = owner {
            let payload;
            let payload_type;
            (ok_instructions, payload, payload_type) = self.lower_try_payload(source, span)?;
            let received = self.provider.allocate_value(payload_type);
            self.provider.copy_value_metadata(payload, received);
            parameters = vec![BackendBlockParameter { value: received, ty: payload_type, span }];
            arguments = vec![BackendEdgeArgument { value: payload, ty: payload_type, span }];
            self.provider.bind_owner(name, received, declared_type, span, &mut instructions)?;
        } else {
            ok_instructions = self.release_discarded_try_payload(source, span)?;
        }
        ok_instructions.push(BackendInstruction::Jump { target: next, arguments, span });
        let error_instructions = exit_return_error(self.provider, source, span, span)?;
        for (id, instructions) in [(ok_block, ok_instructions), (error_block, error_instructions)] {
            self.blocks.push(BackendBlock { parameters: Vec::new(), id, instructions });
        }
        append_try_condition_branch(open.instructions(), condition, ok_block, error_block, span);
        self.go_on_in(open, next, parameters, instructions);
        Ok(())
    }

    /// The instructions of the `Ok` path of the `?` statement at `span`
    /// whose operand is `source`: the payload that no binding receives is
    /// released when the analyzer recorded it as a temporary, and nothing
    /// is done for a payload that holds no resource.
    /// REQ-CLEAN-0083, BUG-0221: the `Ok` payload of a `?` statement is released at the end of the
    /// statement.
    fn release_discarded_try_payload(
        &mut self,
        source: super::BackendValueId,
        span: SourceSpan,
    ) -> Result<Vec<BackendInstruction>, BackendContractError> {
        if !self.provider.is_temporary(span) {
            return Ok(Vec::new());
        }
        let (mut instructions, payload, _) = self.lower_try_payload(source, span)?;
        self.provider.release_temporary(span, payload, &mut instructions);
        Ok(instructions)
    }

    /// Lowers `return e?;`: the `Err` path and the `Ok` path leave the verb
    /// through the exit planned for the `return` at `exit`.
    pub(super) fn lower_try_return(
        &mut self,
        open: &mut OpenBlock,
        exit: SourceSpan,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), BackendContractError> {
        let source = try_operand(self.provider, expression, open.instructions())?;
        let BackendValueType::Enum { layout } = self
            .provider
            .value_type(source)
            .ok_or_else(|| unsupported(span, "try return value type is unavailable"))?
        else {
            return Err(unsupported(span, "try return requires a Result value"));
        };
        let condition = self.provider.lower_enum_variant_condition_value(
            source,
            "Ok",
            span,
            open.instructions(),
        )?;
        let ok_block = self.allocate_block();
        let error_block = self.allocate_block();
        let (mut ok_instructions, payload_value, payload_type) =
            self.lower_try_payload(source, span)?;
        let result = self.provider.allocate_value(BackendValueType::Enum { layout });
        ok_instructions.push(BackendInstruction::EnumConstruct {
            result,
            discriminant: crate::codegen::abi::RESULT_OK,
            payload: Some(payload_value),
            layout,
            payload_type: Some(payload_type),
            span,
        });
        ok_instructions.extend(exit_return(self.provider, result, exit, span)?);
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: ok_block,
            instructions: ok_instructions,
        });
        self.blocks.push(BackendBlock {
            parameters: Vec::new(),
            id: error_block,
            instructions: exit_return_error(self.provider, source, exit, span)?,
        });
        append_try_condition_branch(open.instructions(), condition, ok_block, error_block, span);
        Ok(())
    }

    /// Reads the payload of the `Ok` that the `?` at `span` found. REQ-CG-0048: the binding of
    /// the payload is not written in the verb, so it takes an identity that follows those of
    /// the verb.
    /// REQ-CG-0057: no program writes this sub-pattern, so it names the slot it stands for.
    fn lower_try_payload(
        &mut self,
        source: super::BackendValueId,
        span: SourceSpan,
    ) -> Result<
        (Vec<BackendInstruction>, super::BackendValueId, BackendValueType),
        BackendContractError,
    > {
        let payload_name = format!("payload {}..{}", span.start, span.end);
        let binding =
            PatternBinding { name: payload_name.clone(), span, id: self.node_ids.fresh() };
        let payload = NamedPattern { name: "0".to_owned(), binding, span };
        let mut instructions = Vec::new();
        self.provider.enter_scope(span);
        self.provider.bind_enum_variant_payload(
            source,
            "Ok",
            Some(&VariantPayload::Named(vec![payload])),
            CaseMode::Dat,
            span,
            &mut instructions,
        )?;
        let value = self
            .provider
            .binding_value(&payload_name)
            .ok_or_else(|| unsupported(span, "try Ok payload binding is unavailable"))?;
        let ty = self
            .provider
            .value_type(value)
            .ok_or_else(|| unsupported(span, "try Ok payload type is unavailable"))?;
        self.provider.exit_scope_without_cleanup()?;
        Ok((instructions, value, ty))
    }
}

fn append_try_condition_branch(
    instructions: &mut Vec<BackendInstruction>,
    condition: super::BackendValueId,
    ok_block: BackendBlockId,
    error_block: BackendBlockId,
    span: SourceSpan,
) {
    instructions.push(BackendInstruction::Branch {
        condition,
        then_block: ok_block,
        else_block: error_block,
        then_arguments: Vec::new(),
        else_arguments: Vec::new(),
        span,
    });
}
