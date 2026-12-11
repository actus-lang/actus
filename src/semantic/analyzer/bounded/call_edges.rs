use std::collections::BTreeMap;

use crate::ast::{Block, Expr, IfBranch, Stmt, VerbDecl};
use crate::lexer::SourceSpan;

use super::super::super::model::VerbBody;
use super::call_names::CallNames;

/// What a call-graph walk knows about the body it walks.
pub(super) struct CallContext<'a> {
    /// `perform::Role::Target` of a performance body; `None` for a plain verb.
    performance_prefix: Option<&'a str>,
    body: VerbBody,
    /// The `dynamic` parameters of the body: parameter name to role name.
    dynamic_roles: BTreeMap<&'a str, &'a str>,
    /// The verbs that take `self`: a call `name(self: ROLE x)` of one of them
    /// is an ordinary call, unless a role method shares its name.
    names: &'a CallNames,
}

impl<'a> CallContext<'a> {
    pub(super) fn new(
        performance_prefix: Option<&'a str>,
        verb: &'a VerbDecl,
        names: &'a CallNames,
    ) -> Self {
        let dynamic_roles = verb
            .params
            .iter()
            .filter(|param| param.dispatch == crate::ast::DispatchMode::Dynamic)
            .map(|param| (param.name.as_str(), param.ty.name.as_str()))
            .collect();
        let body = VerbBody { name: verb.name.clone(), span: verb.span };
        Self { performance_prefix, body, dynamic_roles, names }
    }

    /// The call target of `method(self: ROLE receiver, ...)`: the role when
    /// the receiver is a `dynamic` parameter, so another role's method of the
    /// same name is not mistaken for it.
    ///
    /// REQ-EFF-0004, BUG-0205: inside a performed method, a call that the
    /// analysis resolved takes the method of the type it resolved to (a
    /// `@performed::Type::method` target), or, for a generic or `dynamic`
    /// receiver, every method that may answer it. Only a call that no analysis
    /// resolved keeps the method of the same `perform`.
    fn method_target(&self, receiver: &Expr, method: &str, span: SourceSpan) -> String {
        if let Some(prefix) = self.performance_prefix {
            if let Some(type_name) = self.names.performed_type(&self.body, method, span) {
                return format!("@performed::{type_name}::{method}");
            }
            if !self.names.is_resolved(&self.body, method, span) {
                return format!("{prefix}::{method}");
            }
        }
        match receiver {
            Expr::Identifier { name, .. } if self.dynamic_roles.contains_key(name.as_str()) => {
                format!("@method::{}::{method}", role_key(self.dynamic_roles[name.as_str()]))
            }
            _ => format!("@method::{method}"),
        }
    }
}

/// The part of the name of a node or of a target that names the role `role`. The program spells
/// two roles of one name with their modules (REQ-TYPE-0026), so they are two keys.
pub(super) fn role_key(role: &str) -> String {
    role.replace("::", ".")
}

pub(super) fn block_calls(block: &Block, context: &CallContext<'_>) -> Vec<(String, SourceSpan)> {
    block.statements.iter().flat_map(|statement| statement_calls(statement, context)).collect()
}

fn statement_calls(statement: &Stmt, context: &CallContext<'_>) -> Vec<(String, SourceSpan)> {
    match statement {
        Stmt::OwnerDecl { initializer, .. } => expression_calls(initializer, context),
        Stmt::Assignment { target, value, .. } | Stmt::CompoundAssignment { target, value, .. } => {
            let parts = target.indexes().into_iter().chain([value]);
            parts.flat_map(|part| expression_calls(part, context)).collect()
        }
        Stmt::Expression { expression, .. } => expression_calls(expression, context),
        Stmt::Return { value, .. } => {
            value.as_ref().map_or_else(Vec::new, |value| expression_calls(value, context))
        }
        Stmt::If { condition, then_branch, else_branch, .. } => {
            conditional_calls(condition, then_branch, else_branch, context)
        }
        Stmt::Loop(block) | Stmt::Block(block) => block_calls(block, context),
        Stmt::ForRange { start, end, body, .. } => expression_calls(start, context)
            .into_iter()
            .chain(expression_calls(end, context))
            .chain(block_calls(body, context))
            .collect(),
        Stmt::ForArray { collection, body, .. } => expression_calls(collection, context)
            .into_iter()
            .chain(block_calls(body, context))
            .collect(),
        Stmt::Drop { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => Vec::new(),
    }
}

fn conditional_calls(
    condition: &Expr,
    then_branch: &Block,
    else_branch: &Option<IfBranch>,
    context: &CallContext<'_>,
) -> Vec<(String, SourceSpan)> {
    let mut calls = expression_calls(condition, context);
    calls.extend(block_calls(then_branch, context));
    match else_branch {
        Some(IfBranch::Block(block)) => calls.extend(block_calls(block, context)),
        Some(IfBranch::ElseIf(nested)) => calls.extend(expression_calls(nested, context)),
        None => {}
    }
    calls
}

fn expression_calls(expression: &Expr, context: &CallContext<'_>) -> Vec<(String, SourceSpan)> {
    match expression {
        Expr::Call { callee, arguments, span, .. } => {
            match explicit_receiver(callee, arguments, *span, context) {
                Some(receiver) => {
                    explicit_receiver_calls(receiver, callee, &arguments[1..], *span, context)
                }
                None => call_expression_calls(callee, arguments, *span, context),
            }
        }
        Expr::Constructor { arguments, .. } => arguments
            .iter()
            .flat_map(|argument| expression_calls(&argument.expression, context))
            .collect(),
        Expr::If { condition, then_branch, else_branch, .. } => {
            conditional_calls(condition, then_branch, else_branch, context)
        }
        Expr::Case { subject, branches, .. } => case_expression_calls(subject, branches, context),
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::Try { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::BufferLiteral { length: expression, .. }
        | Expr::FieldAccess { object: expression, .. } => expression_calls(expression, context),
        Expr::Binary { left, right, .. } => expression_calls(left, context)
            .into_iter()
            .chain(expression_calls(right, context))
            .collect(),
        Expr::Index { target, index, .. } => expression_calls(target, context)
            .into_iter()
            .chain(expression_calls(index, context))
            .collect(),
        Expr::StructLit { fields, .. } => {
            fields.iter().flat_map(|field| expression_calls(&field.value, context)).collect()
        }
        _ => Vec::new(),
    }
}

/// BUG-0162, ADR-0095, ADR-0103, REQ-EFF-0004: the receiver of a call
/// `name(self: ROLE x, ...)` that can be a role method, so the call gets the
/// edges of the role method that `x` takes (a role method of a `perform`, of a
/// generic bound or of a `dynamic` receiver). A call of a plain verb that takes
/// `self`, of a name that collides when the call resolved to the verb, or of a
/// qualified or generic callee, is an ordinary call.
fn explicit_receiver<'e>(
    callee: &str,
    arguments: &'e [crate::ast::Argument],
    span: SourceSpan,
    context: &CallContext<'_>,
) -> Option<&'e Expr> {
    if callee.contains("::")
        || callee.contains('[')
        || context.names.self_verbs.contains(callee)
        || context.names.takes_verb(&context.body, callee, span)
    {
        return None;
    }
    arguments
        .first()
        .filter(|argument| argument.name.as_deref() == Some("self"))
        .map(|argument| &argument.expression)
}

/// BUG-0162, REQ-EFF-0004: the edges of a call `name(self: ROLE x, ...)` that
/// can be a role method: those of the role method that `x` takes, and, when
/// no analysis resolved the call, the verb `name` as well when a verb that
/// takes `self` has that name.
fn explicit_receiver_calls(
    receiver: &Expr,
    callee: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    context: &CallContext<'_>,
) -> Vec<(String, SourceSpan)> {
    let mut calls = method_expression_calls(receiver, callee, arguments, span, context);
    if context.names.takes_either(&context.body, callee, span) {
        calls.insert(0, (callee.to_owned(), span));
        context.names.note_collision(callee, span);
    }
    calls
}

fn call_expression_calls(
    callee: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    context: &CallContext<'_>,
) -> Vec<(String, SourceSpan)> {
    std::iter::once((callee.to_owned(), span))
        .chain(
            arguments.iter().flat_map(|argument| expression_calls(&argument.expression, context)),
        )
        .collect()
}

fn method_expression_calls(
    receiver: &Expr,
    method: &str,
    arguments: &[crate::ast::Argument],
    span: SourceSpan,
    context: &CallContext<'_>,
) -> Vec<(String, SourceSpan)> {
    let callee = context.method_target(receiver, method, span);
    std::iter::once((callee, span))
        .chain(expression_calls(receiver, context))
        .chain(
            arguments.iter().flat_map(|argument| expression_calls(&argument.expression, context)),
        )
        .collect()
}

fn case_expression_calls(
    subject: &Expr,
    branches: &[crate::ast::CaseBranch],
    context: &CallContext<'_>,
) -> Vec<(String, SourceSpan)> {
    let mut calls = expression_calls(subject, context);
    for branch in branches {
        if let Some(guard) = &branch.guard {
            calls.extend(expression_calls(guard, context));
        }
        match &branch.body {
            crate::ast::CaseBody::Expression(expression) => {
                calls.extend(expression_calls(expression, context))
            }
            crate::ast::CaseBody::Block(block) => calls.extend(block_calls(block, context)),
        }
    }
    calls
}
