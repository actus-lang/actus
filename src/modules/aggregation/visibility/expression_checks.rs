use std::cell::RefCell;
use std::collections::BTreeSet;

use crate::ast::{Block, CaseBody, Expr, GenericParam, IfBranch, Stmt, VerbDecl};

use super::super::types::ModuleError;
use super::super::unit::ModuleUnit;

pub(super) struct VisibilityContext<'a> {
    pub(super) private_verbs: &'a BTreeSet<String>,
    pub(super) private_types: &'a BTreeSet<String>,
    pub(super) private_constants: &'a BTreeSet<String>,
    pub(super) module_path: &'a str,
    /// The local namespace the importer binds for this module, so a
    /// qualified call `namespace::verb` is checked like an unqualified one.
    pub(super) namespace: Option<&'a str>,
    /// The verbs, the types and the constants the importer declares itself: an
    /// unqualified name of one of them names that declaration, never a
    /// private one of the imported unit (BUG-0254).
    pub(super) own_verbs: &'a BTreeSet<String>,
    /// Whether the importer has a name from another module that it opens or
    /// selects it from.
    pub(super) offers: &'a dyn Fn(&str) -> bool,
    pub(super) own_types: &'a BTreeSet<String>,
    pub(super) own_constants: &'a BTreeSet<String>,
    pub(super) unit: &'a ModuleUnit,
    /// The bindings in scope: parameters, locals and the variables of patterns.
    pub(super) bindings: RefCell<Vec<String>>,
    /// The type and the constant parameters in scope.
    pub(super) parameters: RefCell<Vec<String>>,
}

impl VisibilityContext<'_> {
    /// Whether the unqualified `name` is the importer's own: a declaration of its own, in `own`,
    /// or, when a declaration of the imported unit that is `private` has the same name, one that
    /// the importer opens from another module.
    /// REQ-MOD-0026, REQ-MOD-0021
    pub(super) fn is_own(
        &self,
        name: &str,
        own: &BTreeSet<String>,
        private: &BTreeSet<String>,
    ) -> bool {
        own.contains(name)
            || self.parameters.borrow().iter().any(|parameter| parameter == name)
            || (private.contains(name) && (self.offers)(name))
    }

    /// Declares a binding until the scope around it ends.
    fn bind(&self, name: &str) {
        self.bindings.borrow_mut().push(name.to_owned());
    }

    /// Whether `name` is a binding in scope.
    fn is_bound(&self, name: &str) -> bool {
        self.bindings.borrow().iter().any(|binding| binding == name)
    }

    /// Checks a scope, whose bindings end with it.
    fn scope(&self, check: impl FnOnce() -> Result<(), ModuleError>) -> Result<(), ModuleError> {
        let outer = self.bindings.borrow().len();
        let checked = check();
        self.bindings.borrow_mut().truncate(outer);
        checked
    }

    /// Checks a part of a declaration that has the type and constant parameters `generics`.
    pub(super) fn with_parameters(
        &self,
        generics: &[GenericParam],
        check: impl FnOnce() -> Result<(), ModuleError>,
    ) -> Result<(), ModuleError> {
        let outer = self.parameters.borrow().len();
        let names = generics.iter().map(|parameter| parameter.name.clone());
        self.parameters.borrow_mut().extend(names);
        let checked = check();
        self.parameters.borrow_mut().truncate(outer);
        checked
    }
}

/// Checks the body of `verb`. A name that a binding in scope has is the binding's, whatever the
/// imported unit declares.
/// REQ-MOD-0020
pub(super) fn check_verb_body(
    verb: &VerbDecl,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    context.with_parameters(&verb.generic_parameters, || {
        context.scope(|| {
            verb.params.iter().for_each(|parameter| context.bind(&parameter.name));
            check_block_with_context(&verb.body, context)
        })
    })
}

fn check_block_with_context(
    block: &Block,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    context.scope(|| check_statements(block, context))
}

/// The body of a loop over `binding`.
fn check_loop_body(
    binding: &crate::ast::ForBinding,
    body: &Block,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    context.scope(|| {
        context.bind(&binding.name);
        check_block_with_context(body, context)
    })
}

fn check_statements(block: &Block, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    for statement in &block.statements {
        match statement {
            Stmt::OwnerDecl { name, initializer, ty, resolved_type, span, .. } => {
                match (resolved_type, ty) {
                    (Some(type_name), _) => check_type(type_name, context, *span)?,
                    (None, Some(type_name)) => check_type_name(type_name, context, *span)?,
                    (None, None) => {}
                }
                check_expr_with_context(initializer, context)?;
                context.bind(name);
            }
            Stmt::Assignment { target, value, .. } => {
                check_expr_with_context(&target.to_expr(), context)?;
                check_expr_with_context(value, context)?;
            }
            Stmt::Expression { expression: value, .. } | Stmt::Return { value, .. } => {
                check_expr_with_context(value, context)?
            }
            Stmt::CompoundAssignment { target, value, .. } => {
                check_expr_with_context(&target.to_expr(), context)?;
                check_expr_with_context(value, context)?;
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            Stmt::Loop(nested) | Stmt::Block(nested) => {
                check_block_with_context(nested, context)?;
            }
            Stmt::ForRange { binding, start, end, body, .. } => {
                check_binding_type(binding, context)?;
                check_expr_with_context(start, context)?;
                check_expr_with_context(end, context)?;
                check_loop_body(binding, body, context)?;
            }
            Stmt::ForArray { binding, collection, body, .. } => {
                check_binding_type(binding, context)?;
                check_expr_with_context(collection, context)?;
                check_loop_body(binding, body, context)?;
            }
            Stmt::If { condition, then_branch, else_branch, .. } => {
                check_expr_with_context(condition, context)?;
                check_block_with_context(then_branch, context)?;
                if let Some(else_branch) = else_branch {
                    check_else(else_branch, context)?;
                }
            }
            Stmt::Drop { .. } => {}
        }
    }
    Ok(())
}

fn check_expr_with_context(
    expression: &Expr,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    match expression {
        Expr::Call { .. } => check_call(expression, context)?,
        Expr::StructLit { .. } => check_struct_literal(expression, context)?,
        Expr::Grouping { expression, .. }
        | Expr::Unary { expression, .. }
        | Expr::Borrow { expression, .. }
        | Expr::BufferLiteral { length: expression, .. }
        | Expr::Try { expression, .. } => check_expr_with_context(expression, context)?,
        Expr::Cast { .. } => check_cast(expression, context)?,
        Expr::Binary { .. } => check_binary(expression, context)?,
        Expr::DottedCall { .. } => check_dotted_call(expression, context)?,
        Expr::Constructor { .. } => check_constructor(expression, context)?,
        Expr::FieldAccess { .. } | Expr::Index { .. } => check_access(expression, context)?,
        Expr::Case { .. } => check_case(expression, context)?,
        Expr::If { .. } => check_if_expression(expression, context)?,
        Expr::Identifier { name, span, .. } => {
            let own = |name: &str| {
                context.is_bound(name)
                    || context.is_own(name, context.own_types, context.private_types)
                    || context.is_own(name, context.own_constants, context.private_constants)
            };
            if let Some(name) = super::imported_spelling(name, context.namespace, own) {
                super::reject_private(
                    name,
                    &context.private_types.union(context.private_constants).cloned().collect(),
                    context.module_path,
                    context.unit,
                    *span,
                )?;
            }
        }
        Expr::Integer { .. }
        | Expr::BoolLiteral { .. }
        | Expr::FloatLiteral { .. }
        | Expr::StringLiteral { .. } => {}
    }
    Ok(())
}

/// Rejects a private type of the imported unit anywhere in `type_name`,
/// including nested type arguments such as `Array[Private, 4]`. The type is
/// reported at `span`; a type argument at its own span when it lies inside
/// `span`, at every depth, and at `span` otherwise (BUG-0179). A type written
/// through the importer's namespace is checked as its member (BUG-0247).
/// REQ-MOD-0020
fn check_type(
    type_name: &crate::ast::TypeName,
    context: &VisibilityContext<'_>,
    span: crate::lexer::SourceSpan,
) -> Result<(), ModuleError> {
    check_type_name(&type_name.name, context, span)?;
    type_name
        .arguments
        .iter()
        .try_for_each(|argument| check_type(argument, context, written_span(argument, span)))
}

/// Rejects `name` written in a type position when it names a private type of
/// the imported unit: through the importer's namespace, or unqualified when
/// the importer declares no type of that name itself (BUG-0247, BUG-0254).
/// REQ-MOD-0020, REQ-MOD-0021
fn check_type_name(
    name: &str,
    context: &VisibilityContext<'_>,
    span: crate::lexer::SourceSpan,
) -> Result<(), ModuleError> {
    let own = |name: &str| context.is_own(name, context.own_types, context.private_types);
    match super::imported_spelling(name, context.namespace, own) {
        Some(name) => super::check_type_name(
            name,
            context.private_types,
            context.module_path,
            context.unit,
            span,
        ),
        None => Ok(()),
    }
}

/// Rejects a private type of the imported unit that `type_name` writes
/// through the importer's namespace, `m::Secret`, at every depth. The type
/// arguments of a constructor target are checked only in that spelling: an
/// unqualified name there was never checked and may name the importer's own
/// type, so checking it would reject programs that are accepted today.
/// REQ-MOD-0020
fn check_qualified_type(
    type_name: &crate::ast::TypeName,
    context: &VisibilityContext<'_>,
    span: crate::lexer::SourceSpan,
) -> Result<(), ModuleError> {
    let member = unqualified(&type_name.name, context);
    if member != type_name.name {
        super::check_type_name(
            member,
            context.private_types,
            context.module_path,
            context.unit,
            span,
        )?;
    }
    type_name.arguments.iter().try_for_each(|argument| {
        check_qualified_type(argument, context, written_span(argument, span))
    })
}

/// Rejects a private type in the declared type of a loop binding, at the
/// spelling of the type and of each type argument (BUG-0243).
/// REQ-MOD-0020
fn check_binding_type(
    binding: &crate::ast::ForBinding,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    binding
        .written_type
        .as_ref()
        .map_or(Ok(()), |written| check_type(written, context, written.span))
}

/// The span of `type_name` when the parser recorded it inside `span`, the
/// span of the expression or statement that writes it; `span` otherwise.
fn written_span(
    type_name: &crate::ast::TypeName,
    span: crate::lexer::SourceSpan,
) -> crate::lexer::SourceSpan {
    let inside = span.start <= type_name.span.start && type_name.span.end <= span.end;
    if inside { type_name.span } else { span }
}

/// REQ-MOD-0026: an unqualified call of a verb that the importer declares or opens names that
/// one, never a private verb of the imported unit.
fn check_call(expression: &Expr, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    let Expr::Call { callee, generic_arguments, resolved_type, span, arguments, .. } = expression
    else {
        unreachable!()
    };
    let verb = callee.split_once('[').map_or(callee.as_str(), |(verb, _)| verb);
    let own = |name: &str| context.is_own(name, context.own_verbs, context.private_verbs);
    if let Some(verb) = super::imported_spelling(verb, context.namespace, own) {
        let (module_path, unit) = (context.module_path, context.unit);
        super::reject_private(verb, context.private_verbs, module_path, unit, *span)?;
    }
    for type_name in generic_arguments {
        check_type(type_name, context, written_span(type_name, *span))?;
    }
    if let Some(type_name) = resolved_type {
        check_type(type_name, context, *span)?;
    }
    for argument in arguments {
        check_expr_with_context(&argument.expression, context)?;
    }
    Ok(())
}

/// Strips the importer's own namespace from `namespace::member`; any other
/// qualifier is left for name resolution to report.
fn unqualified<'a>(name: &'a str, context: &VisibilityContext<'_>) -> &'a str {
    super::unqualified(name, context.namespace)
}

fn check_struct_literal(
    expression: &Expr,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    let Expr::StructLit { name, span, fields, .. } = expression else { unreachable!() };
    check_type_name(name, context, *span)?;
    for field in fields {
        check_expr_with_context(&field.value, context)?;
    }
    Ok(())
}

fn check_cast(expression: &Expr, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    let Expr::Cast { expression, target, span, .. } = expression else { unreachable!() };
    check_type(target, context, *span)?;
    check_expr_with_context(expression, context)
}

fn check_binary(expression: &Expr, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    let Expr::Binary { left, right, .. } = expression else { unreachable!() };
    check_expr_with_context(left, context)?;
    check_expr_with_context(right, context)
}

fn check_dotted_call(
    expression: &Expr,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    let Expr::DottedCall { target, target_type, arguments, span, .. } = expression else {
        unreachable!()
    };
    // The type application of `Option[m::Secret].Some(1)`, with the span of
    // each argument; its flattened spelling in `target` names no type.
    if let Some(written) = target_type {
        check_qualified_type(written, context, written_span(written, *span))?;
    }
    check_expr_with_context(target, context)?;
    for argument in arguments {
        check_expr_with_context(&argument.expression, context)?;
    }
    Ok(())
}

fn check_constructor(
    expression: &Expr,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    let Expr::Constructor { enum_type, arguments, span, .. } = expression else { unreachable!() };
    enum_type.iter().try_for_each(|enum_type| check_type(enum_type, context, *span))?;
    for argument in arguments {
        check_expr_with_context(&argument.expression, context)?;
    }
    Ok(())
}

fn check_access(expression: &Expr, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    let object = match expression {
        Expr::FieldAccess { object, .. } | Expr::Index { target: object, .. } => object,
        _ => unreachable!(),
    };
    // The unresolved type application of `Option[m::Secret].None`.
    if let Expr::FieldAccess { resolved_type: Some(written), span, .. } = expression {
        check_qualified_type(written, context, written_span(written, *span))?;
    }
    check_expr_with_context(object, context)?;
    if let Expr::Index { index, .. } = expression {
        check_expr_with_context(index, context)?;
    }
    Ok(())
}

fn check_case(expression: &Expr, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    let Expr::Case { subject, branches, .. } = expression else { unreachable!() };
    check_expr_with_context(subject, context)?;
    check_case_branches(branches, context)
}

fn check_case_branches(
    branches: &[crate::ast::CaseBranch],
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    branches.iter().try_for_each(|branch| {
        check_pattern(&branch.pattern, context)?;
        context.scope(|| {
            branch.pattern.binding_names().for_each(|name| context.bind(name));
            if let Some(guard) = &branch.guard {
                check_expr_with_context(guard, context)?;
            }
            match &branch.body {
                CaseBody::Expression(value) => check_expr_with_context(value, context),
                CaseBody::Block(block) => check_block_with_context(block, context),
            }
        })
    })
}

fn check_pattern(
    pattern: &crate::ast::Pattern,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    if let crate::ast::Pattern::Variant { enum_name, span, .. } = pattern {
        check_type_name(enum_name, context, *span)?;
    }
    Ok(())
}

fn check_if_expression(
    expression: &Expr,
    context: &VisibilityContext<'_>,
) -> Result<(), ModuleError> {
    let Expr::If { condition, then_branch, else_branch, .. } = expression else {
        unreachable!("conditional visibility check received a non-conditional expression")
    };
    check_expr_with_context(condition, context)?;
    check_block_with_context(then_branch, context)?;
    if let Some(else_branch) = else_branch {
        check_else(else_branch, context)?;
    }
    Ok(())
}

fn check_else(else_branch: &IfBranch, context: &VisibilityContext<'_>) -> Result<(), ModuleError> {
    match else_branch {
        IfBranch::Block(block) => check_block_with_context(block, context),
        IfBranch::ElseIf(nested) => check_if_expression(nested, context),
    }
}
