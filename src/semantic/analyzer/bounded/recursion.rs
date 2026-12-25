use crate::ast::{
    Block, BoundedContract, Expr, IfBranch, Stmt, VerbDecl, evaluate_constant_expression,
};
use crate::lexer::SourceSpan;
use crate::semantic::NodeYield;
use crate::semantic::packs::evaluate_constant_name;

use super::super::errors::{SemanticError, SemanticErrorKind};
use super::Analyzer;

#[derive(Clone, Copy)]
struct Cost {
    iterations: Option<u64>,
    calls: Option<u64>,
    call_depth: Option<u64>,
    allocations: Option<u64>,
    allocation_bytes: Option<u64>,
    io_bytes: Option<u64>,
    stack_bytes: Option<u64>,
}

impl Cost {
    fn sequence(self, other: Self) -> Self {
        Self {
            iterations: self
                .iterations
                .and_then(|left| other.iterations.map(|right| left.saturating_add(right))),
            calls: add_known(self.calls, other.calls),
            call_depth: max_known(self.call_depth, other.call_depth),
            allocations: add_known(self.allocations, other.allocations),
            allocation_bytes: add_known(self.allocation_bytes, other.allocation_bytes),
            io_bytes: add_known(self.io_bytes, other.io_bytes),
            stack_bytes: add_known(self.stack_bytes, other.stack_bytes),
        }
    }

    /// The cost of a loop that repeats this one `count` times, or a number of times that only a
    /// run of the program tells: then what the body costs once has no limit, and what it does
    /// not cost is not cost by any number of turns.
    /// REQ-EFF-0009
    fn repeated(self, count: Option<u64>) -> Self {
        let times = |once: Option<u64>| match (once, count) {
            (Some(0), _) => Some(0),
            (Some(once), Some(count)) => Some(once.saturating_mul(count)),
            (None, _) | (_, None) => None,
        };
        Self {
            iterations: add_known(count, times(self.iterations)),
            calls: times(self.calls),
            allocations: times(self.allocations),
            allocation_bytes: times(self.allocation_bytes),
            io_bytes: times(self.io_bytes),
            ..self
        }
    }
}

impl Analyzer {
    pub(in crate::semantic::analyzer) fn validate_bounded_contract(
        &self,
        verb: &VerbDecl,
    ) -> Result<(), SemanticError> {
        let Some(contract) = bounded_metadata(&verb.metadata) else { return Ok(()) };
        self.undeclared_limits.borrow_mut().clear();
        let cost = self.bounded_block_cost(&verb.body)?;
        self.reject_undeclared_limits(contract, &cost, verb.span)?;
        validate_limit(
            "max_iterations",
            contract.max_iterations.map(u64::from),
            cost.iterations,
            verb.span,
        )?;
        validate_limit("max_calls", contract.max_calls.map(u64::from), cost.calls, verb.span)?;
        validate_limit(
            "max_call_depth",
            contract.max_call_depth.map(u64::from),
            cost.call_depth,
            verb.span,
        )?;
        validate_limit(
            "max_allocations",
            contract.max_allocations.map(u64::from),
            cost.allocations,
            verb.span,
        )?;
        validate_limit(
            "max_allocation_bytes",
            contract.max_allocation_bytes,
            cost.allocation_bytes,
            verb.span,
        )?;
        validate_limit("max_stack_bytes", contract.max_stack_bytes, cost.stack_bytes, verb.span)?;
        validate_limit("max_io_bytes", contract.max_io_bytes, cost.io_bytes, verb.span)?;
        Ok(())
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

    fn bounded_block_cost(&self, block: &Block) -> Result<Cost, SemanticError> {
        block.statements.iter().try_fold(empty_cost(), |cost, statement| {
            Ok(cost.sequence(self.bounded_statement_cost(statement)?))
        })
    }

    fn bounded_statement_cost(&self, statement: &Stmt) -> Result<Cost, SemanticError> {
        match statement {
            Stmt::Loop(block) => Ok(self.bounded_block_cost(block)?.repeated(None)),
            Stmt::ForRange { start, end, body, .. } => {
                let turns = self.bounded_block_cost(body)?.repeated(self.range_count(start, end));
                Ok(self.evaluated_cost([start, end.as_ref()])?.sequence(turns))
            }
            Stmt::ForArray { collection, body, .. } => {
                let turns = self.bounded_block_cost(body)?.repeated(self.array_count(collection));
                Ok(self.bounded_expr_cost(collection)?.sequence(turns))
            }
            Stmt::If { condition, then_branch, else_branch, .. } => {
                let condition = self.bounded_expr_cost(condition)?;
                let then_cost = self.bounded_block_cost(then_branch)?;
                let else_cost = else_branch_cost(self, else_branch)?;
                Ok(condition.sequence(select_branch(then_cost, else_cost)))
            }
            Stmt::OwnerDecl { initializer, ty, .. } => {
                let cost = self.bounded_expr_cost(initializer)?;
                Ok(cost.sequence(Cost {
                    stack_bytes: ty.as_deref().and_then(type_size),
                    ..empty_cost()
                }))
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.evaluated_cost(target.indexes().into_iter().chain([value]))
            }
            Stmt::Expression { expression, .. } => self.bounded_expr_cost(expression),
            Stmt::Return { value, .. } => self.bounded_expr_cost(value),
            Stmt::Block(block) => self.bounded_block_cost(block),
            Stmt::Drop { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => Ok(empty_cost()),
        }
    }

    /// The cost of `parts`, which are evaluated one after the other.
    fn evaluated_cost<'e>(
        &self,
        parts: impl IntoIterator<Item = &'e Expr>,
    ) -> Result<Cost, SemanticError> {
        parts
            .into_iter()
            .try_fold(empty_cost(), |cost, part| Ok(cost.sequence(self.bounded_expr_cost(part)?)))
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

    /// The cost of an expression. BUG-0168: a constructor is not a call; it
    /// costs what its payload costs and counts no call, whether the variant has
    /// a payload or not. An array and an arena are made by the language too.
    fn bounded_expr_cost(&self, expression: &Expr) -> Result<Cost, SemanticError> {
        let cost = match expression {
            Expr::Call { callee, arguments, .. } if is_constructor(callee) => {
                arguments_cost(self, arguments)?
            }
            Expr::Call { callee, arguments, span, .. } => {
                call_cost(self, (callee, *span), arguments_cost(self, arguments)?)
            }
            Expr::Constructor { arguments, .. } => arguments_cost(self, arguments)?,
            Expr::If { condition, then_branch, else_branch, .. } => {
                let condition_cost = self.bounded_expr_cost(condition)?;
                let then_cost = self.bounded_block_cost(then_branch)?;
                let else_cost = else_branch_cost(self, else_branch)?;
                condition_cost.sequence(select_branch(then_cost, else_cost))
            }
            Expr::Case { subject, branches, .. } => {
                let guards = branches.iter().filter_map(|branch| branch.guard.as_deref());
                let subject = self.evaluated_cost([subject.as_ref()].into_iter().chain(guards))?;
                let branches = branches.iter().try_fold(empty_cost(), |cost, branch| {
                    let branch_cost = match &branch.body {
                        crate::ast::CaseBody::Expression(expression) => {
                            self.bounded_expr_cost(expression)?
                        }
                        crate::ast::CaseBody::Block(block) => self.bounded_block_cost(block)?,
                    };
                    Ok(select_branch(cost, branch_cost))
                })?;
                subject.sequence(branches)
            }
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. }
            | Expr::Cast { expression, .. } => self.bounded_expr_cost(expression)?,
            Expr::Binary { left, right, .. } => {
                self.bounded_expr_cost(left)?.sequence(self.bounded_expr_cost(right)?)
            }
            Expr::Index { target, index, .. } => {
                self.bounded_expr_cost(target)?.sequence(self.bounded_expr_cost(index)?)
            }
            Expr::FieldAccess { object, .. } => self.bounded_expr_cost(object)?,
            Expr::StructLit { fields, .. } => {
                fields.iter().try_fold(empty_cost(), |cost, field| {
                    Ok(cost.sequence(self.bounded_expr_cost(&field.value)?))
                })?
            }
            Expr::BufferLiteral { length, .. } => self.bounded_expr_cost(length)?.sequence(Cost {
                allocations: Some(1),
                allocation_bytes: self
                    .known_integer(length)
                    .and_then(|bytes| bytes.try_into().ok()),
                ..empty_cost()
            }),
            _ => empty_cost(),
        };
        Ok(cost)
    }
}

fn bounded_metadata(metadata: &[crate::ast::MetaAttribute]) -> Option<&BoundedContract> {
    metadata.iter().find_map(|attribute| match attribute {
        crate::ast::MetaAttribute::Bounded(contract) => Some(contract),
        _ => None,
    })
}

fn empty_cost() -> Cost {
    Cost {
        iterations: Some(0),
        calls: Some(0),
        call_depth: Some(0),
        allocations: Some(0),
        allocation_bytes: Some(0),
        io_bytes: Some(0),
        stack_bytes: Some(0),
    }
}

fn max_known(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left.max(right)),
        _ => None,
    }
}

fn add_known(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    left.and_then(|left| right.map(|right| left.saturating_add(right)))
}

fn select_branch(left: Cost, right: Cost) -> Cost {
    Cost {
        iterations: max_known(left.iterations, right.iterations),
        calls: max_known(left.calls, right.calls),
        call_depth: max_known(left.call_depth, right.call_depth),
        allocations: max_known(left.allocations, right.allocations),
        allocation_bytes: max_known(left.allocation_bytes, right.allocation_bytes),
        io_bytes: max_known(left.io_bytes, right.io_bytes),
        stack_bytes: max_known(left.stack_bytes, right.stack_bytes),
    }
}

fn else_branch_cost(analyzer: &Analyzer, branch: &Option<IfBranch>) -> Result<Cost, SemanticError> {
    match branch {
        Some(IfBranch::Block(block)) => analyzer.bounded_block_cost(block),
        Some(IfBranch::ElseIf(expression)) => analyzer.bounded_expr_cost(expression),
        None => Ok(empty_cost()),
    }
}

fn arguments_cost(
    analyzer: &Analyzer,
    arguments: &[crate::ast::Argument],
) -> Result<Cost, SemanticError> {
    arguments.iter().try_fold(empty_cost(), |cost, argument| {
        Ok(cost.sequence(analyzer.bounded_expr_cost(&argument.expression)?))
    })
}

/// Whether `callee` makes a value of the language itself, which is not a call.
/// REQ-EFF-0010
fn is_constructor(callee: &str) -> bool {
    callee.starts_with("Array[") || callee.starts_with("Arena[") || matches!(callee, "Ok" | "Err")
}

/// REQ-EFF-0004, BUG-0204: the cost of a call is the contract of the
/// declaration it resolved to: the role method that a call `name(self: ROLE x,
/// ...)` takes (REQ-TYPE-0012), otherwise the verb of that name. A call that
/// names no declaration (an intrinsic) costs one call of depth one.
///
/// REQ-EFF-0011: the calls and the depth of a callee are those that its contract declares. One
/// that it does not declare is not known, and the callee is noted for the message.
fn call_cost(analyzer: &Analyzer, (callee, span): (&str, SourceSpan), arguments: Cost) -> Cost {
    let key = analyzer.expression_cache_key(span);
    let Some(signature) = analyzer.call_signatures.get(&key) else {
        return Cost {
            calls: add_known(arguments.calls, Some(1)),
            call_depth: add_known(arguments.call_depth, Some(1)),
            ..arguments
        };
    };
    let allocation = signature.effects.contains(&crate::ast::Effect::Allocation);
    let io = signature.effects.iter().any(|effect| {
        matches!(effect, crate::ast::Effect::Filesystem | crate::ast::Effect::Network)
    });
    let bounded = signature.bounded.as_ref();
    let declared = |dimension: &'static str, limit: Option<u32>| {
        if limit.is_none() {
            analyzer.undeclared_limits.borrow_mut().push((dimension, callee.to_owned()));
        }
        limit.map(u64::from)
    };
    let calls = declared("max_calls", bounded.and_then(|value| value.max_calls));
    let call_depth = declared("max_call_depth", bounded.and_then(|value| value.max_call_depth));
    Cost {
        iterations: add_known(
            arguments.iterations,
            bounded.and_then(|value| value.max_iterations.map(u64::from)),
        ),
        calls: add_known(add_known(arguments.calls, Some(1)), calls),
        call_depth: max_known(
            add_known(arguments.call_depth, Some(1)),
            add_known(call_depth, Some(1)),
        ),
        allocations: if allocation {
            add_known(
                arguments.allocations,
                bounded.and_then(|value| value.max_allocations.map(u64::from)),
            )
        } else {
            arguments.allocations
        },
        allocation_bytes: if allocation {
            add_known(
                arguments.allocation_bytes,
                bounded.and_then(|value| value.max_allocation_bytes),
            )
        } else {
            arguments.allocation_bytes
        },
        io_bytes: if io {
            add_known(arguments.io_bytes, bounded.and_then(|value| value.max_io_bytes))
        } else {
            arguments.io_bytes
        },
        stack_bytes: add_known(
            arguments.stack_bytes,
            bounded.and_then(|value| value.max_stack_bytes),
        ),
    }
}

fn validate_limit(
    name: &str,
    limit: Option<u64>,
    required: Option<u64>,
    span: SourceSpan,
) -> Result<(), SemanticError> {
    let Some(limit) = limit else { return Ok(()) };
    let Some(required) = required else {
        return Err(bounded_error(name, limit, "an unbounded path", span));
    };
    if required > limit {
        return Err(bounded_error(name, limit, &required.to_string(), span));
    }
    Ok(())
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
