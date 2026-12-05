use std::collections::HashSet;

use crate::ast::{ConstantDecl, Expr, Program, TopLevelDecl};

use super::super::errors::{ConstantError, SemanticError, SemanticErrorKind};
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

    /// The type of the constant a type names: as written, or by the bare member
    /// name of the only constant that has it (REQ-MOD-0010).
    pub(crate) fn type_constant_type(&self, name: &str) -> Option<&crate::ast::TypeName> {
        self.constants
            .get(name)
            .or_else(|| self.constant_members.get(name).and_then(|key| self.constants.get(key)))
    }

    /// REQ-MOD-0010: a type or a pack offset of one module names a constant of its
    /// own module (`config::LIMIT`), and once the declaration reaches another
    /// program the qualifier it was written with may have been dropped. A
    /// constant whose member name no other constant shares can be named by that
    /// bare name in a type, as it could when one name meant one constant. This is
    /// a limit of ADR-0141 step 2, removed by its type step; the
    /// bare name is not a constant a program may write (`constants` is not
    /// touched), and a name that two constants share is never reached this way.
    fn add_unique_member_initializers(&mut self) {
        let mut members = std::collections::HashMap::<String, Vec<String>>::new();
        for name in self.constants.keys() {
            let member = name.rsplit("::").next().unwrap_or(name);
            members.entry(member.to_owned()).or_default().push(name.clone());
        }
        for (member, names) in members {
            if let [only] = names.as_slice()
                && only != &member
                && !self.constant_initializers.contains_key(&member)
                && let Some(initializer) = self.constant_initializers.get(only).cloned()
            {
                self.constant_initializers.insert(member.clone(), initializer);
                self.constant_members.insert(member, only.clone());
            }
        }
    }

    pub(super) fn register_constants(&mut self, program: &Program) -> Result<(), SemanticError> {
        for declaration in &program.declarations {
            let TopLevelDecl::Constant(constant) = declaration else { continue };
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
        self.add_unique_member_initializers();
        for declaration in &program.declarations {
            let TopLevelDecl::Constant(constant) = declaration else { continue };
            self.validate_constant(constant)?;
        }
        for name in self.constants.keys().cloned().collect::<Vec<_>>() {
            if self.constant_has_cycle(&name, &mut Vec::new()) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::Constant(ConstantError::Cycle { name: name.clone() }),
                    span: program
                        .declarations
                        .iter()
                        .find_map(|declaration| match declaration {
                            TopLevelDecl::Constant(constant) if constant.name == name => {
                                Some(constant.span)
                            }
                            _ => None,
                        })
                        .unwrap_or(crate::lexer::SourceSpan::new(0, 0)),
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
        if let Some(found) = self.expression_type_name(&constant.initializer)
            && found != super::canonical_type_name(&constant.ty)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::BindingTypeMismatch {
                    binding: constant.name.clone(),
                    expected: super::canonical_type_name(&constant.ty),
                    found,
                },
                span: constant.span,
            });
        }
        Ok(())
    }

    fn constant_has_cycle(&self, name: &str, path: &mut Vec<String>) -> bool {
        if path.iter().any(|entry| entry == name) {
            return true;
        }
        let Some(initializer) = self.constant_initializers.get(name) else { return false };
        path.push(name.to_owned());
        let dependencies = constant_dependencies(initializer, &self.constants);
        let cycle = dependencies.iter().any(|dependency| self.constant_has_cycle(dependency, path));
        path.pop();
        cycle
    }
}

fn is_compile_time_expression(
    expression: &Expr,
    constants: &std::collections::HashMap<String, crate::ast::TypeName>,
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

fn constant_dependencies(
    expression: &Expr,
    constants: &std::collections::HashMap<String, crate::ast::TypeName>,
) -> HashSet<String> {
    let mut dependencies = HashSet::new();
    collect_dependencies(expression, constants, &mut dependencies);
    dependencies
}

fn collect_dependencies(
    expression: &Expr,
    constants: &std::collections::HashMap<String, crate::ast::TypeName>,
    dependencies: &mut HashSet<String>,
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
