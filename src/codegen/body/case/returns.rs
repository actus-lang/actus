use super::{
    BackendBlock, BackendBlockId, BackendContractError, BackendExpressionProvider, BodyLowering,
};
use crate::ast::{Block, CaseBody, Expr, Stmt};
use crate::lexer::SourceSpan;

/// Lowers the body of a `case` arm. Without a fallthrough the `case` is the
/// value of a `return`, and each arm leaves the verb with a `return` of its
/// own whose exit list the analyzer planned under the arm's span (ADR-0125):
/// the arm's value is returned, or, in a verb without a result, the arm runs
/// as statements and then returns. An arm without a list of its own leaves
/// through the list of the `return` statement at `span`.
pub(super) fn case_return_block<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    id: BackendBlockId,
    branch: &crate::ast::CaseBranch,
    span: SourceSpan,
    fallthrough: Option<BackendBlockId>,
) -> Result<BackendBlock, BackendContractError> {
    let exit_span = if lowering.provider.has_return_exit(branch.span) { branch.span } else { span };
    let block = match &branch.body {
        CaseBody::Block(block) if fallthrough.is_some() => {
            return lowering.lower_block(id, block, fallthrough);
        }
        CaseBody::Block(block) => returning_block(lowering, block, exit_span),
        CaseBody::Expression(value) => {
            let spans = (branch.span, span, exit_span);
            value_block(lowering, value, spans, fallthrough.is_some())
        }
    };
    lowering.lower_block(id, &block, fallthrough)
}

/// The block that an arm written as the expression `value` is lowered as. With a fallthrough
/// (`joins`) the value is a statement of the block at `span`; without one it is returned at
/// `exit_span`, or, in a verb without a result, evaluated before a `return`.
///
/// REQ-CG-0048: the value keeps its identity. The block, the statement that holds the value and
/// the `return` are not written in the verb, so they take identities that follow those of the
/// verb.
fn value_block<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    value: &Expr,
    (arm_span, span, exit_span): (SourceSpan, SourceSpan, SourceSpan),
    joins: bool,
) -> Block {
    let returns_unit = lowering.returns_unit();
    let mut id = || lowering.node_ids.fresh();
    let statements = if joins {
        vec![Stmt::Expression { expression: value.clone(), span, id: id() }]
    } else if returns_unit {
        vec![
            Stmt::Expression { expression: value.clone(), span, id: id() },
            Stmt::Return { value: None, span: exit_span, id: id() },
        ]
    } else {
        vec![Stmt::Return { value: Some(value.clone()), span: exit_span, id: id() }]
    };
    Block { statements, span: arm_span, id: id() }
}

/// The block of an arm that leaves the verb: its tail is returned at `exit_span`, or, in a verb
/// without a result, a `return` follows its statements unless the arm leaves by itself.
///
/// REQ-CG-0048: the block keeps its identity, a tail expression that is returned stays the same
/// statement, and a tail `if` keeps its identity as the value that is returned. A `return` that
/// is added takes an identity that follows those of the verb.
fn returning_block<P: BackendExpressionProvider>(
    lowering: &mut BodyLowering<'_, P>,
    block: &Block,
    exit_span: SourceSpan,
) -> Block {
    let returns_unit = lowering.returns_unit();
    let mut statements = block.statements.clone();
    let value = match statements.last() {
        Some(Stmt::Expression { expression, id, .. }) => Some((expression.clone(), Some(*id))),
        Some(Stmt::If { condition, then_branch, else_branch, span, id }) => {
            let value = Expr::If {
                condition: Box::new(condition.clone()),
                then_branch: then_branch.clone(),
                else_branch: else_branch.clone(),
                span: *span,
                id: *id,
            };
            Some((value, None))
        }
        _ => None,
    };
    let diverges = matches!(
        statements.last(),
        Some(Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. })
    );
    match value {
        Some((expression, written)) if !returns_unit => {
            statements.pop();
            let id = written.unwrap_or_else(|| lowering.node_ids.fresh());
            statements.push(Stmt::Return { value: Some(expression), span: exit_span, id });
        }
        _ if returns_unit && !diverges => {
            let id = lowering.node_ids.fresh();
            statements.push(Stmt::Return { value: None, span: exit_span, id });
        }
        _ => {}
    }
    Block { statements, span: block.span, id: block.id }
}
