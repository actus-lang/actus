//! The uses inside the bodies of verbs: statements and expressions.

use crate::ast::{Argument, Block, CaseBody, Expr, IfBranch, NodeId, Place, Stmt};
use crate::lexer::SourceSpan;
use crate::semantic::Callee;

use super::index::NamedDeclaration;
use super::use_sites::UseCollector;

impl UseCollector<'_> {
    pub(super) fn block(&mut self, block: &Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::OwnerDecl { resolved_type, initializer, .. } => {
                self.optional_type(resolved_type.as_ref());
                self.expression(initializer);
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target);
                self.expression(value);
            }
            Stmt::Expression { expression, .. } => self.expression(expression),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.expression(condition);
                self.block(then_branch);
                self.if_branch(else_branch.as_ref());
            }
            Stmt::Return { value, .. } => self.expression(value),
            Stmt::Loop(block) | Stmt::Block(block) => self.block(block),
            Stmt::ForRange { start, end, body, .. } => {
                self.expression(start);
                self.expression(end);
                self.block(body);
            }
            Stmt::ForArray { collection, body, .. } => {
                self.expression(collection);
                self.block(body);
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => {}
        }
    }

    fn if_branch(&mut self, branch: Option<&IfBranch>) {
        match branch {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(expression)) => self.expression(expression),
            None => {}
        }
    }

    fn place(&mut self, place: &Place) {
        match place {
            Place::Binding { .. } => {}
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target);
                self.expression(index);
            }
        }
    }

    fn arguments(&mut self, arguments: &[Argument]) {
        for argument in arguments {
            self.expression(&argument.expression);
        }
    }

    fn expression(&mut self, expression: &Expr) {
        match expression {
            Expr::Call {
                id, callee, resolved_type, generic_arguments, arguments, span, ..
            } => {
                self.callee(*id, callee, *span);
                self.optional_type(resolved_type.as_ref());
                generic_arguments.iter().for_each(|ty| self.type_name(ty));
                self.arguments(arguments);
            }
            Expr::Constructor { enum_type, arguments, .. } => {
                self.optional_type(enum_type.as_ref());
                self.arguments(arguments);
            }
            Expr::StructLit { name, type_arguments, resolved_type, fields, span, .. } => {
                self.struct_literal(name, resolved_type.as_ref(), *span);
                type_arguments.iter().for_each(|ty| self.type_name(ty));
                fields.iter().for_each(|field| self.expression(&field.value));
            }
            Expr::Cast { expression, target, .. } => {
                self.type_name(target);
                self.expression(expression);
            }
            Expr::Grouping { expression, .. }
            | Expr::Unary { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. } => self.expression(expression),
            Expr::BufferLiteral { length, .. } => self.expression(length),
            Expr::Binary { left, right, .. } => {
                self.expression(left);
                self.expression(right);
            }
            Expr::DottedCall { target, arguments, .. } => {
                self.expression(target);
                self.arguments(arguments);
            }
            Expr::FieldAccess { object, .. } => self.expression(object),
            Expr::Index { target, index, .. } => {
                self.expression(target);
                self.expression(index);
            }
            Expr::Case { subject, branches, .. } => self.case(subject, branches),
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.expression(condition);
                self.block(then_branch);
                self.if_branch(else_branch.as_ref());
            }
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => {}
        }
    }

    fn case(&mut self, subject: &Expr, branches: &[crate::ast::CaseBranch]) {
        self.expression(subject);
        for branch in branches {
            if let Some(guard) = &branch.guard {
                self.expression(guard);
            }
            match &branch.body {
                CaseBody::Expression(value) => self.expression(value),
                CaseBody::Block(block) => self.block(block),
            }
        }
    }

    /// The call `id` at `call`, which starts with the text `written` of its callee, names what the
    /// analysis recorded for it.
    /// REQ-CG-0095, REQ-DIAG-0036
    fn callee(&mut self, id: NodeId, written: &str, call: SourceSpan) {
        let Some(callee) = self.body.and_then(|body| body.callee_of(id)) else { return };
        let written = written.split('[').next().unwrap_or(written);
        let named = match callee {
            Callee::Language(_) => {
                self.actions.get(written).copied().map(NamedDeclaration::Declaration)
            }
            _ => NamedDeclaration::of_callee(callee),
        };
        let end = (call.start + written.len()).min(call.end);
        self.uses.extend(named.map(|named| (SourceSpan::new(call.start, end), named)));
    }

    /// A struct literal names its type at its start.
    fn struct_literal(
        &mut self,
        name: &str,
        resolved: Option<&crate::ast::TypeName>,
        span: SourceSpan,
    ) {
        let Some(id) = resolved.and_then(|ty| ty.resolved) else { return };
        let end = (span.start + name.len()).min(span.end);
        let named = NamedDeclaration::Declaration(id);
        self.uses.push((SourceSpan::new(span.start, end), named));
    }
}
