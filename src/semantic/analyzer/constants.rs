use std::collections::BTreeSet;

use crate::ast::{ConstantDecl, DeclarationId, Expr, Program, TopLevelDecl};

use super::super::errors::{ConstantError, DeclaredPlace, SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    /// A constant is not a binding, so an assignment that names one is an
    /// assignment to a constant (E1142), not an undeclared identifier. `span`
    /// is the assignment target.
    pub(crate) fn reject_constant_assignment(
        &self,
        name: &str,
        span: crate::lexer::SourceSpan,
    ) -> Result<(), SemanticError> {
        if self.binding(name, span).is_err() && self.is_constant_name(name) {
            return Err(SemanticError {
                kind: SemanticErrorKind::AssignToConstant { name: name.to_owned() },
                span,
            });
        }
        Ok(())
    }

    /// REQ-MOD-0010: an imported constant is registered under the name its
    /// importer writes (`binding::NAME`), so a name is looked up as written and
    /// never reduced to the bare member of another module.
    pub(crate) fn is_constant_name(&self, name: &str) -> bool {
        self.constants.contains_key(name)
    }

    pub(crate) fn constant_type(&self, name: &str) -> Option<&crate::ast::TypeName> {
        self.constants.get(name)
    }

    pub(super) fn register_constants(&mut self, program: &Program) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Constant(constant) = declaration else { continue };
            self.reject_void_declaration(&constant.ty, || {
                DeclaredPlace::Constant(declared_name(constant).to_owned())
            })?;
            self.validate_type_reference(&constant.ty)?;
            if self.constants.contains_key(&constant.name) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::DuplicateConstantName { name: constant.name.clone() },
                    span: constant.span,
                });
            }
            self.constants.insert(constant.name.clone(), constant.ty.clone());
            self.constant_initializers.insert(constant.name.clone(), constant.initializer.clone());
        }
        for owner in program.owners() {
            let crate::ast::OwnerBody::Constant(constant) = owner.body else { continue };
            self.judge_owner(&owner, |analyzer| analyzer.validate_constant(constant))?;
        }
        self.reject_constant_cycles(program)
    }

    /// Reports a cycle at the first declared constant that takes part in it, so the same program
    /// always names the same constant (BUG-0260).
    fn reject_constant_cycles(&self, program: &Program) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Constant(constant) = declaration else { continue };
            if self.constant_in_cycle(&constant.name) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::Constant(ConstantError::Cycle {
                        name: declared_name(constant).to_owned(),
                    }),
                    span: constant.span,
                });
            }
        }
        Ok(())
    }

    fn validate_constant(&mut self, constant: &ConstantDecl) -> Result<(), SemanticError> {
        if !is_compile_time_expression(&constant.initializer, &self.constants) {
            return Err(SemanticError {
                kind: SemanticErrorKind::Constant(ConstantError::RuntimeDependency {
                    name: constant.name.clone(),
                }),
                span: constant.span,
            });
        }
        self.visit_expression(&constant.initializer)?;
        self.validate_expected_literal(&constant.initializer, &constant.ty)?;
        // A literal has the type its text allows (`1` is no `Bool`, `1.5` is no `Int`), so it is
        // checked like the initializer of a binding.
        let literal_initializer = constant.initializer.is_plain_integer_literal()
            || matches!(
                constant.initializer,
                crate::ast::Expr::BoolLiteral { .. }
                    | crate::ast::Expr::Integer { .. }
                    | crate::ast::Expr::FloatLiteral { .. }
            );
        if literal_initializer {
            return self.validate_named_value_type(
                &constant.name,
                &constant.ty,
                &constant.initializer,
                constant.span,
            );
        }
        let given = self.type_of(&constant.initializer).is_some();
        if given && !self.value_has_type(&constant.ty, &constant.initializer) {
            let (expected, found) = self.mismatched_type_names(&constant.ty, &constant.initializer);
            return Err(SemanticError {
                kind: SemanticErrorKind::BindingTypeMismatch {
                    binding: constant.name.clone(),
                    expected,
                    found,
                },
                span: constant.span,
            });
        }
        Ok(())
    }

    /// Whether the initializer of `name` leads back to `name`. A constant that only uses a cycle of
    /// other constants is not part of it.
    fn constant_in_cycle(&self, name: &str) -> bool {
        let mut pending = vec![name.to_owned()];
        let mut visited = BTreeSet::new();
        while let Some(current) = pending.pop() {
            let Some(initializer) = self.constant_initializers.get(&current) else { continue };
            for dependency in constant_dependencies(initializer, &self.constants) {
                if dependency == name {
                    return true;
                }
                if visited.insert(dependency.clone()) {
                    pending.push(dependency);
                }
            }
        }
        false
    }
}

fn is_compile_time_expression(
    expression: &Expr,
    constants: &std::collections::BTreeMap<String, crate::ast::TypeName>,
) -> bool {
    match expression {
        Expr::BoolLiteral { .. } | Expr::Integer { .. } | Expr::FloatLiteral { .. } => true,
        Expr::Identifier { name, .. } => constants.contains_key(name),
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. } => is_compile_time_expression(expression, constants),
        Expr::Binary { left, right, .. } => {
            is_compile_time_expression(left, constants)
                && is_compile_time_expression(right, constants)
        }
        Expr::BufferLiteral { .. }
        | Expr::StringLiteral { .. }
        | Expr::Borrow { .. }
        | Expr::Try { .. }
        | Expr::Call { .. }
        | Expr::DottedCall { .. }
        | Expr::Constructor { .. }
        | Expr::StructLit { .. }
        | Expr::FieldAccess { .. }
        | Expr::Index { .. }
        | Expr::Case { .. }
        | Expr::If { .. } => false,
    }
}

/// The name of `constant` in a message: the one that its module gives it when the program cannot
/// name it.
fn declared_name(constant: &ConstantDecl) -> &str {
    let added = constant.name.starts_with('@');
    let declared = constant.identity.filter(|_| added).and_then(DeclarationId::declaration_parts);
    declared.map_or(constant.name.as_str(), |(_, _, name)| name)
}

fn constant_dependencies(
    expression: &Expr,
    constants: &std::collections::BTreeMap<String, crate::ast::TypeName>,
) -> BTreeSet<String> {
    let mut dependencies = BTreeSet::new();
    collect_dependencies(expression, constants, &mut dependencies);
    dependencies
}

fn collect_dependencies(
    expression: &Expr,
    constants: &std::collections::BTreeMap<String, crate::ast::TypeName>,
    dependencies: &mut BTreeSet<String>,
) {
    match expression {
        Expr::Identifier { name, .. } => {
            if constants.contains_key(name) {
                dependencies.insert(name.clone());
            }
        }
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Cast { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::Try { expression, .. } => collect_dependencies(expression, constants, dependencies),
        Expr::Binary { left, right, .. } => {
            collect_dependencies(left, constants, dependencies);
            collect_dependencies(right, constants, dependencies);
        }
        Expr::Call { arguments, .. }
        | Expr::DottedCall { arguments, .. }
        | Expr::Constructor { arguments, .. } => {
            for argument in arguments {
                collect_dependencies(&argument.expression, constants, dependencies);
            }
        }
        Expr::StructLit { fields, .. } => {
            for field in fields {
                collect_dependencies(&field.value, constants, dependencies);
            }
        }
        Expr::FieldAccess { object, .. } => collect_dependencies(object, constants, dependencies),
        Expr::Index { target, index, .. } => {
            collect_dependencies(target, constants, dependencies);
            collect_dependencies(index, constants, dependencies);
        }
        Expr::Case { subject, branches, .. } => {
            collect_dependencies(subject, constants, dependencies);
            for branch in branches {
                if let Some(guard) = &branch.guard {
                    collect_dependencies(guard, constants, dependencies);
                }
                match &branch.body {
                    crate::ast::CaseBody::Expression(value) => {
                        collect_dependencies(value, constants, dependencies)
                    }
                    crate::ast::CaseBody::Block(_) => {}
                }
            }
        }
        Expr::If { condition, .. } => collect_dependencies(condition, constants, dependencies),
        Expr::BoolLiteral { .. }
        | Expr::Integer { .. }
        | Expr::BufferLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => {}
    }
}
