//! Calls `name(self: ROLE x, ...)` that resolved to a role method
//! (REQ-TYPE-0012). The call is lowered as an ordinary call of the symbol of
//! the performed method, so its arguments are passed as for every verb, `ins`
//! arguments by address, and a method without a result is a statement.

use std::collections::{BTreeMap, HashMap};

use crate::ast::{
    Argument, Block, CaseBody, Expr, IfBranch, PerformDecl, Place, Program, Stmt, TopLevelDecl,
    TypeName, VerbDecl,
};
use crate::semantic::{ReceiverCallFact, ReceiverCallTarget};

use super::{BackendPassingMode, BackendSignature, BackendValueType};

/// The name under which the lowering knows a performed method as a callee:
/// `method@type`, with the lookup key of the performed type, or `method@`
/// for the one performance of a method that a `dynamic` receiver calls. No
/// verb name contains `@`.
pub(super) fn performance_callee(type_key: &str, method: &str) -> String {
    format!("{method}@{type_key}")
}

/// The method and the type key of a callee made by [`performance_callee`].
pub(super) fn split_performance_callee(callee: &str) -> Option<(&str, &str)> {
    callee.split_once('@')
}

/// The per-callee maps of the shared declarations that a performed method is
/// registered in, so that a call of it uses the lowering of every other call.
pub(super) struct CalleeMaps<'a> {
    pub(super) return_types: &'a mut BTreeMap<String, Option<BackendValueType>>,
    pub(super) return_nominal_types: &'a mut BTreeMap<String, Option<TypeName>>,
    pub(super) return_payload_types: &'a mut BTreeMap<String, [Option<BackendValueType>; 2]>,
    pub(super) parameter_modes: &'a mut BTreeMap<String, Vec<BackendPassingMode>>,
    pub(super) parameter_types: &'a mut BTreeMap<String, Vec<BackendValueType>>,
}

/// REQ-TYPE-0012: registers each performed method under its [`performance_callee`]
/// name, and under `method@` when no other performance has that method name.
pub(super) fn register_performance_callees(
    performances: &[(&PerformDecl, &VerbDecl, &BackendSignature)],
    maps: &mut CalleeMaps<'_>,
) {
    for (perform, method, signature) in performances {
        let key = perform.target.canonical_lookup_key();
        register(maps, performance_callee(&key, &method.name), method, signature);
        let unique = performances.iter().filter(|(_, other, _)| other.name == method.name).count();
        if unique == 1 {
            register(maps, performance_callee("", &method.name), method, signature);
        }
    }
}

fn register(
    maps: &mut CalleeMaps<'_>,
    callee: String,
    method: &VerbDecl,
    signature: &BackendSignature,
) {
    let result =
        (signature.return_value.ty != BackendValueType::Unit).then_some(signature.return_value.ty);
    maps.return_types.insert(callee.clone(), result);
    maps.return_nominal_types.insert(
        callee.clone(),
        method.return_type.as_ref().map(|return_type| return_type.ty.clone()),
    );
    if let Some(payload) = maps.return_payload_types.get(&method.name).copied() {
        maps.return_payload_types.insert(callee.clone(), payload);
    }
    maps.parameter_modes.insert(
        callee.clone(),
        signature.parameters.iter().map(|parameter| parameter.passing.clone()).collect(),
    );
    maps.parameter_types
        .insert(callee, signature.parameters.iter().map(|parameter| parameter.ty).collect());
}

/// REQ-TYPE-0012: gives each call that the analysis resolved to a performed
/// method the callee name of that method, and its arguments after `self` their
/// declaration order. A program without such a call is returned unchanged.
pub(crate) fn name_performed_callees(program: &Program, facts: &[ReceiverCallFact]) -> Program {
    let mut named = program.clone();
    if facts.is_empty() {
        return named;
    }
    let namer = Namer {
        facts: facts
            .iter()
            .map(|fact| ((fact.span.start, fact.span.end, fact.callee.as_str()), fact))
            .collect(),
    };
    for declaration in &mut named.declarations {
        match declaration {
            TopLevelDecl::Verb(verb) => namer.block(&mut verb.body),
            TopLevelDecl::Perform(perform) => {
                for method in &mut perform.methods {
                    namer.block(&mut method.body);
                }
            }
            _ => {}
        }
    }
    named
}

struct Namer<'a> {
    facts: HashMap<(usize, usize, &'a str), &'a ReceiverCallFact>,
}

impl Namer<'_> {
    fn block(&self, block: &mut Block) {
        for statement in &mut block.statements {
            self.statement(statement);
        }
    }

    fn statement(&self, statement: &mut Stmt) {
        match statement {
            Stmt::OwnerDecl { initializer, .. } => self.expression(initializer),
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target);
                self.expression(value);
            }
            Stmt::Expression { expression, .. } => self.expression(expression),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.expression(condition);
                self.conditional(then_branch, else_branch.as_mut());
            }
            Stmt::Return { value: Some(expression), .. } => self.expression(expression),
            Stmt::Loop(nested) | Stmt::Block(nested) => self.block(nested),
            Stmt::ForRange { start, end, body, .. } => {
                self.expression(start);
                self.expression(end);
                self.block(body);
            }
            Stmt::ForArray { collection, body, .. } => {
                self.expression(collection);
                self.block(body);
            }
            Stmt::Return { value: None, .. }
            | Stmt::Break { .. }
            | Stmt::Continue { .. }
            | Stmt::Drop { .. } => {}
        }
    }

    fn place(&self, place: &mut Place) {
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target);
                self.expression(index);
            }
        }
    }

    fn conditional(&self, then_branch: &mut Block, else_branch: Option<&mut IfBranch>) {
        self.block(then_branch);
        match else_branch {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(expression)) => self.expression(expression),
            None => {}
        }
    }

    fn expression(&self, expression: &mut Expr) {
        match expression {
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Cast { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. } => self.expression(expression),
            Expr::Binary { left, right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            Expr::Call { callee, arguments, span, .. } => {
                self.arguments(arguments);
                self.name_callee(callee, arguments, (span.start, span.end));
            }
            Expr::MethodCall { receiver, arguments, .. } => {
                self.expression(receiver);
                self.arguments(arguments);
            }
            Expr::StructLit { fields, .. } => {
                for field in fields {
                    self.expression(&mut field.value);
                }
            }
            Expr::FieldAccess { object, .. } => self.expression(object),
            Expr::Index { target, index, .. } => {
                self.expression(target);
                self.expression(index);
            }
            Expr::Case { subject, branches, .. } => {
                self.expression(subject);
                for branch in branches {
                    if let Some(guard) = &mut branch.guard {
                        self.expression(guard);
                    }
                    match &mut branch.body {
                        CaseBody::Expression(value) => self.expression(value),
                        CaseBody::Block(block) => self.block(block),
                    }
                }
            }
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.expression(condition);
                self.conditional(then_branch, else_branch.as_mut());
            }
            Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::BufferLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::Identifier { .. } => {}
        }
    }

    fn arguments(&self, arguments: &mut [Argument]) {
        for argument in arguments {
            self.expression(&mut argument.expression);
        }
    }

    fn name_callee(&self, callee: &mut String, arguments: &mut [Argument], span: (usize, usize)) {
        let Some(fact) = self.facts.get(&(span.0, span.1, callee.as_str())) else { return };
        let type_key = match &fact.target {
            ReceiverCallTarget::Performed(type_name) if type_name.resolved.is_some() => {
                type_name.canonical_lookup_key()
            }
            ReceiverCallTarget::Dynamic => String::new(),
            ReceiverCallTarget::Performed(_) | ReceiverCallTarget::Bound => return,
        };
        if arguments.first().is_none_or(|receiver| receiver.name.as_deref() != Some("self")) {
            return;
        }
        let position = |argument: &Argument| {
            fact.parameters
                .iter()
                .position(|name| Some(name) == argument.name.as_ref())
                .unwrap_or(usize::MAX)
        };
        arguments[1..].sort_by_key(position);
        *callee = performance_callee(&type_key, callee);
    }
}
