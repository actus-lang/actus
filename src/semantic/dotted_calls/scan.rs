//! The walk that finds the first dotted call of a program.

use crate::ast::{
    Block, CaseBody, CaseBranch, CaseMode, Expr, IfBranch, Param, Pattern, Place, Program, Role,
    Stmt, TopLevelDecl, VariantPayload, VerbDecl,
};

use super::super::errors::SemanticError;
use super::bindings::{BindingFact, Scope};
use super::declarations::Declarations;

/// REQ-TYPE-0016, REQ-DIAG-0013: reports the first dotted call of `program`
/// that is not a constructor, in source order and innermost first, as `E1152`
/// with the one form that its fix writes. The analysis that follows receives
/// no dotted call. Constructors were resolved by the annotation of the
/// program (REQ-TYPE-0015), so every dotted call left is the method spelling.
pub(crate) fn report_dotted_calls(program: &Program) -> Result<(), SemanticError> {
    let declarations = Declarations::of(program);
    let mut scan = Scan { declarations: &declarations, scope: Scope::default() };
    for declaration in &program.declarations {
        scan.declaration(declaration)?;
    }
    Ok(())
}

pub(super) struct Scan<'program> {
    pub(super) declarations: &'program Declarations,
    pub(super) scope: Scope,
}

impl Scan<'_> {
    fn declaration(&mut self, declaration: &TopLevelDecl) -> Result<(), SemanticError> {
        match declaration {
            TopLevelDecl::Verb(verb) => self.verb(verb),
            TopLevelDecl::Perform(perform) => {
                perform.methods.iter().try_for_each(|method| self.verb(method))
            }
            TopLevelDecl::Constant(constant) => self.expression(&constant.initializer),
            TopLevelDecl::Pack(pack) => pack
                .fields
                .iter()
                .filter_map(|field| field.default_value.as_ref())
                .try_for_each(|value| self.expression(value)),
            _ => Ok(()),
        }
    }

    fn verb(&mut self, verb: &VerbDecl) -> Result<(), SemanticError> {
        let bindings = self.scope.mark();
        verb.params.iter().for_each(|parameter| self.parameter(parameter));
        let result = self.block_statements(&verb.body);
        self.scope.leave(bindings);
        result
    }

    fn parameter(&mut self, parameter: &Param) {
        self.bind_local(&parameter.role, &parameter.name, true);
    }

    fn block(&mut self, block: &Block) -> Result<(), SemanticError> {
        let mark = self.scope.mark();
        let result = self.block_statements(block);
        self.scope.leave(mark);
        result
    }

    fn block_statements(&mut self, block: &Block) -> Result<(), SemanticError> {
        block.statements.iter().try_for_each(|statement| self.statement(statement))
    }

    fn statement(&mut self, statement: &Stmt) -> Result<(), SemanticError> {
        match statement {
            Stmt::OwnerDecl { role, name, initializer, .. } => {
                self.expression(initializer)?;
                self.bind_local(role, name, true);
                Ok(())
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.place(target)?;
                self.expression(value)
            }
            Stmt::Expression { expression, .. } => self.expression(expression),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.conditional(condition, then_branch, else_branch.as_ref())
            }
            Stmt::Return { value, .. } => value.iter().try_for_each(|value| self.expression(value)),
            Stmt::Loop(block) | Stmt::Block(block) => self.block(block),
            Stmt::ForRange { binding, start, end, body, .. } => {
                self.expression(start)?;
                self.expression(end)?;
                self.loop_body(&binding.role, &binding.name, body)
            }
            Stmt::ForArray { binding, collection, body, .. } => {
                self.expression(collection)?;
                self.loop_body(&binding.role, &binding.name, body)
            }
            Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Drop { .. } => Ok(()),
        }
    }

    fn bind_local(&mut self, role: &Role, name: &str, declared: bool) {
        self.scope.bind(BindingFact { name: name.to_owned(), role: role.clone(), declared });
    }

    fn loop_body(&mut self, role: &Role, name: &str, body: &Block) -> Result<(), SemanticError> {
        let mark = self.scope.mark();
        self.bind_local(role, name, false);
        let result = self.block_statements(body);
        self.scope.leave(mark);
        result
    }

    fn place(&mut self, place: &Place) -> Result<(), SemanticError> {
        match place {
            Place::Binding { .. } => Ok(()),
            Place::Field { object, .. } => self.place(object),
            Place::Index { target, index, .. } => {
                self.place(target)?;
                self.expression(index)
            }
        }
    }

    fn conditional(
        &mut self,
        condition: &Expr,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
    ) -> Result<(), SemanticError> {
        self.expression(condition)?;
        self.block(then_branch)?;
        match else_branch {
            Some(IfBranch::Block(block)) => self.block(block),
            Some(IfBranch::ElseIf(condition)) => self.expression(condition),
            None => Ok(()),
        }
    }

    /// The expression and everything inside it, in source order. A dotted call
    /// is reported after its receiver, so the call that is reported is the
    /// innermost one; its own arguments are not read.
    pub(super) fn expression(&mut self, expression: &Expr) -> Result<(), SemanticError> {
        match expression {
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => Ok(()),
            Expr::BufferLiteral { length: inner, .. }
            | Expr::Grouping { expression: inner, .. }
            | Expr::Unary { expression: inner, .. }
            | Expr::Cast { expression: inner, .. }
            | Expr::Borrow { expression: inner, .. }
            | Expr::Try { expression: inner, .. }
            | Expr::FieldAccess { object: inner, .. } => self.expression(inner),
            Expr::Binary { left, right, .. } => {
                self.expression(left)?;
                self.expression(right)
            }
            Expr::Index { target, index, .. } => {
                self.expression(target)?;
                self.expression(index)
            }
            Expr::Call { arguments, .. } | Expr::Constructor { arguments, .. } => {
                arguments.iter().try_for_each(|argument| self.expression(&argument.expression))
            }
            Expr::DottedCall { target, name, span, .. } => {
                self.expression(target)?;
                Err(self.dotted_call_error(target, name, *span))
            }
            Expr::StructLit { fields, .. } => {
                fields.iter().try_for_each(|field| self.expression(&field.value))
            }
            Expr::Case { mode, subject, branches, .. } => self.case(*mode, subject, branches),
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.conditional(condition, then_branch, else_branch.as_ref())
            }
        }
    }

    fn case(
        &mut self,
        mode: CaseMode,
        subject: &Expr,
        branches: &[CaseBranch],
    ) -> Result<(), SemanticError> {
        self.expression(subject)?;
        let role = match mode {
            CaseMode::Plain => Role::Erg,
            CaseMode::Abs => Role::Abs,
            CaseMode::Dat => Role::Dat,
        };
        for branch in branches {
            let mark = self.scope.mark();
            self.bind_pattern(&branch.pattern, &role);
            let result = self.branch(branch);
            self.scope.leave(mark);
            result?;
        }
        Ok(())
    }

    /// The guard and the body of a branch, which see the pattern's bindings.
    fn branch(&mut self, branch: &CaseBranch) -> Result<(), SemanticError> {
        if let Some(guard) = &branch.guard {
            self.expression(guard)?;
        }
        match &branch.body {
            CaseBody::Expression(value) => self.expression(value),
            CaseBody::Block(block) => self.block(block),
        }
    }

    fn bind_pattern(&mut self, pattern: &Pattern, role: &Role) {
        let Pattern::Variant { payload, .. } = pattern else { return };
        let names = match payload {
            VariantPayload::Unit => Vec::new(),
            VariantPayload::Positional(bindings) => {
                bindings.iter().map(|binding| binding.name.clone()).collect()
            }
            VariantPayload::Named(fields) => {
                fields.iter().map(|field| field.binding.name.clone()).collect()
            }
        };
        for name in names {
            self.bind_local(role, &name, false);
        }
    }
}

/// REQ-TYPE-0016: a dotted call that reaches the analysis is an internal error;
/// `report_dotted_calls` rejected every one before it started.
pub(crate) fn dotted_call_reached_analysis() -> ! {
    panic!("internal compiler error: a dotted call reached semantic analysis")
}
