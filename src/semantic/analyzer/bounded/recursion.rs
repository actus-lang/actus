use crate::ast::{
    Argument, Block, BoundedContract, CaseBody, CaseBranch, Expr, IfBranch, NodeId, Stmt, VerbDecl,
    evaluate_constant_expression,
};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::packs::evaluate_constant_name;
use crate::semantic::program_facts::{Cost, CostPlan};
use crate::semantic::resolutions::{Callee, LanguageAction};

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    pub(in crate::semantic::analyzer) fn validate_bounded_contract(
        &self,
        verb: &VerbDecl,
    ) -> Result<(), SemanticError> {
        let Some(contract) = bounded_metadata(&verb.metadata) else { return Ok(()) };
        self.undeclared_limits.borrow_mut().clear();
        let plan = self.block_plan(&verb.body);
        let cost = plan.cost();
        self.budgets.borrow_mut().push(((verb.name.clone(), verb.span), plan));
        self.reject_undeclared_limits(contract, &cost, verb.span)?;
        let Some((dimension, limit, required)) = cost.beyond(contract) else { return Ok(()) };
        let required = required.map(|required| required.to_string());
        let required = required.as_deref().unwrap_or("an unbounded path");
        Err(bounded_error(dimension, limit, required, verb.span))
    }

    /// Rejects a limit of calls or of depth that a callee, which declares none of its own, makes
    /// unknown, with the callee and what it declares.
    /// REQ-EFF-0011
    fn reject_undeclared_limits(
        &self,
        contract: &BoundedContract,
        cost: &Cost,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let undeclared = self.undeclared_limits.borrow();
        let limits = [
            ("max_calls", contract.max_calls, cost.calls),
            ("max_call_depth", contract.max_call_depth, cost.call_depth),
        ];
        for (dimension, limit, required) in limits {
            let (Some(limit), None) = (limit, required) else { continue };
            let Some((_, callee)) = undeclared.iter().find(|(name, _)| *name == dimension) else {
                continue;
            };
            let cause = format!(
                "callee `{callee}` declares no `{dimension}`; declare it in the `meta bounded` \
                 of `{callee}`"
            );
            return Err(bounded_error(dimension, u64::from(limit), &cause, span));
        }
        Ok(())
    }

    fn block_plan(&self, block: &Block) -> CostPlan {
        let statements = block.statements.iter().map(|statement| self.statement_plan(statement));
        CostPlan::Scope {
            span: block.span,
            body: Box::new(CostPlan::Sequence(statements.collect())),
        }
    }

    fn loop_plan(&self, turns: Option<u64>, body: &Block) -> CostPlan {
        CostPlan::Repeated { turns, turn: Box::new(self.block_plan(body)) }
    }

    fn statement_plan(&self, statement: &Stmt) -> CostPlan {
        match statement {
            Stmt::Loop(block) => self.loop_plan(None, block),
            Stmt::ForRange { start, end, body, .. } => CostPlan::Sequence(vec![
                self.evaluated_plan([start, end.as_ref()]),
                self.loop_plan(self.range_count(start, end), body),
            ]),
            Stmt::ForArray { collection, body, .. } => CostPlan::Sequence(vec![
                self.expression_plan(collection),
                self.loop_plan(self.array_count(collection), body),
            ]),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.if_plan(condition, then_branch, else_branch.as_ref())
            }
            Stmt::OwnerDecl { initializer, ty, .. } => {
                let stack_bytes = ty.as_deref().and_then(type_size);
                let stored = CostPlan::Known(Cost { stack_bytes, ..Cost::NONE });
                CostPlan::Sequence(vec![self.expression_plan(initializer), stored])
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.evaluated_plan(target.indexes().into_iter().chain([value]))
            }
            Stmt::Expression { expression, .. } => self.expression_plan(expression),
            Stmt::Return { value, .. } => self.expression_plan(value),
            Stmt::Block(block) => self.block_plan(block),
            Stmt::Drop { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => CostPlan::NONE,
        }
    }

    /// The plan of `parts`, which are evaluated one after the other.
    fn evaluated_plan<'e>(&self, parts: impl IntoIterator<Item = &'e Expr>) -> CostPlan {
        CostPlan::Sequence(parts.into_iter().map(|part| self.expression_plan(part)).collect())
    }

    fn if_plan(
        &self,
        condition: &Expr,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
    ) -> CostPlan {
        let otherwise = match else_branch {
            Some(IfBranch::Block(block)) => self.block_plan(block),
            Some(IfBranch::ElseIf(expression)) => self.expression_plan(expression),
            None => CostPlan::NONE,
        };
        let branches = CostPlan::Branches(vec![self.block_plan(then_branch), otherwise]);
        CostPlan::Sequence(vec![self.expression_plan(condition), branches])
    }

    /// The plan of a `case`: the subject and every guard, and then one of the arms. The `case` is a
    /// scope, which holds what the subject gives, and so is each arm.
    fn case_plan(&self, subject: &Expr, branches: &[CaseBranch], span: SourceSpan) -> CostPlan {
        let guards = branches.iter().filter_map(|branch| branch.guard.as_deref());
        // What a guard makes ends with the guard, also when its arm is not taken.
        let guards = guards.map(|guard| CostPlan::Scope {
            span: guard.span(),
            body: Box::new(self.expression_plan(guard)),
        });
        let asked = [self.expression_plan(subject)].into_iter().chain(guards).collect();
        let asked = CostPlan::Sequence(asked);
        let arms = branches.iter().map(|branch| {
            let body = match &branch.body {
                CaseBody::Expression(expression) => self.expression_plan(expression),
                CaseBody::Block(block) => self.block_plan(block),
            };
            CostPlan::Scope { span: branch.span, body: Box::new(body) }
        });
        let arms = CostPlan::Branches(arms.collect());
        CostPlan::Scope { span, body: Box::new(CostPlan::Sequence(vec![asked, arms])) }
    }

    /// The number of turns of a loop from `start` to `end`.
    /// REQ-EFF-0009
    fn range_count(&self, start: &Expr, end: &Expr) -> Option<u64> {
        let (start, end) = (self.known_integer(start)?, self.known_integer(end)?);
        u64::try_from(end.checked_sub(start)?.max(0)).ok()
    }

    /// The number of elements of the array `collection`, by its record: the scopes of the verb are
    /// closed when its contract is proven, so a name in it means nothing any more.
    /// REQ-EFF-0009
    fn array_count(&self, collection: &Expr) -> Option<u64> {
        let Some(NodeYield::Value(held)) = self.recorded(collection.id()) else { return None };
        let mut array = held.type_name(collection.span());
        self.normalize_array_capacities(&mut array).ok()?;
        match (array.name.as_str(), array.arguments.as_slice()) {
            ("Array", [_, capacity]) => capacity.name.parse().ok(),
            _ => None,
        }
    }

    /// The value of `expression`, which literals and constants tell.
    fn known_integer(&self, expression: &Expr) -> Option<i128> {
        evaluate_constant_expression(expression, &mut |name| {
            evaluate_constant_name(name, &self.constant_initializers, &mut Vec::new())
        })
    }

    /// The plan of an expression. BUG-0168: a constructor is not a call; it
    /// costs what its payload costs and counts no call, whether the variant has
    /// a payload or not. An array and an arena are made by the language too.
    fn expression_plan(&self, expression: &Expr) -> CostPlan {
        match expression {
            Expr::Call { callee, arguments, id, .. } => {
                call_plan(self, (callee, *id), self.arguments_plan(arguments))
            }
            Expr::Constructor { arguments, .. } => self.arguments_plan(arguments),
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.if_plan(condition, then_branch, else_branch.as_ref())
            }
            Expr::Case { subject, branches, span, .. } => self.case_plan(subject, branches, *span),
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. }
            | Expr::Cast { expression, .. } => self.expression_plan(expression),
            Expr::Binary { left, right, .. } => {
                self.evaluated_plan([left.as_ref(), right.as_ref()])
            }
            Expr::Index { target, index, .. } => {
                self.evaluated_plan([target.as_ref(), index.as_ref()])
            }
            Expr::FieldAccess { object, .. } => self.expression_plan(object),
            Expr::StructLit { fields, .. } => {
                self.evaluated_plan(fields.iter().map(|field| &field.value))
            }
            Expr::BufferLiteral { length, .. } => {
                let bytes = self.known_integer(length).and_then(|bytes| bytes.try_into().ok());
                let made = Cost { allocations: Some(1), allocation_bytes: bytes, ..Cost::NONE };
                CostPlan::Sequence(vec![self.expression_plan(length), CostPlan::Known(made)])
            }
            _ => CostPlan::NONE,
        }
    }

    fn arguments_plan(&self, arguments: &[Argument]) -> CostPlan {
        self.evaluated_plan(arguments.iter().map(|argument| &argument.expression))
    }
}

fn bounded_metadata(metadata: &[crate::ast::MetaAttribute]) -> Option<&BoundedContract> {
    metadata.iter().find_map(|attribute| match attribute {
        crate::ast::MetaAttribute::Bounded(contract) => Some(contract),
        _ => None,
    })
}

/// REQ-EFF-0004, BUG-0204: the cost of a call is the contract of the
/// declaration it resolved to: a role method that a call `name(self: ROLE x,
/// ...)` takes (REQ-TYPE-0012), or a verb. A call that names no declaration (an
/// intrinsic) costs one call of depth one. REQ-EFF-0010: an array and an arena
/// are made by the language, which is not a call.
///
/// REQ-EFF-0011: the calls and the depth of a callee are those that its contract declares. One
/// that it does not declare is not known, and the callee is noted for the message.
fn call_plan(analyzer: &Analyzer, (callee, call): (&str, NodeId), arguments: CostPlan) -> CostPlan {
    let named = analyzer.resolved_call(call).map(|call| &call.callee);
    if let Some(Callee::Language(LanguageAction::MakeArray | LanguageAction::MakeArena)) = named {
        return arguments;
    }
    let arguments = Box::new(arguments);
    let Some(signature) = named.and_then(|named| analyzer.callees.contracts_of(named)) else {
        let callee = Cost { calls: Some(1), call_depth: Some(1), ..Cost::NONE };
        return CostPlan::Call { arguments, callee };
    };
    let cost = Cost::of_callee(&signature.effects, signature.bounded.as_ref());
    for (dimension, declared) in [("max_calls", cost.calls), ("max_call_depth", cost.call_depth)] {
        if declared.is_none() {
            analyzer.undeclared_limits.borrow_mut().push((dimension, callee.to_owned()));
        }
    }
    CostPlan::Call { arguments, callee: cost }
}

fn bounded_error(dimension: &str, limit: u64, required: &str, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::BoundedBudgetExceeded {
            dimension: dimension.to_owned(),
            limit,
            required: required.to_owned(),
        },
        span,
    }
}

fn type_size(type_name: &str) -> Option<u64> {
    match type_name {
        "Bool" | "u8" | "i8" => Some(1),
        "u16" | "i16" => Some(2),
        "u32" | "i32" | "f32" => Some(4),
        "u64" | "i64" | "f64" => Some(8),
        "Int" => Some(8),
        _ => None,
    }
}
