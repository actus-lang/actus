use crate::ast::{Expr, GenericParam, TopLevelDecl};

use crate::modules::aggregation::registry::DeclarationRegistry;
use crate::modules::aggregation::registry::declarations::Named;

/// Where a type spelling is resolved: the module, and the generic parameters
/// of the declaration being annotated together with their owner's key.
#[derive(Clone, Copy)]
pub(in crate::modules::aggregation::registry) struct Scope<'a> {
    pub(in crate::modules::aggregation::registry) module_path: &'a str,
    pub(in crate::modules::aggregation::registry) generic_owner: &'a str,
    pub(in crate::modules::aggregation::registry) generic_parameters: &'a [GenericParam],
}

impl<'a> Scope<'a> {
    pub(in crate::modules::aggregation::registry) fn module(module_path: &'a str) -> Self {
        Self { module_path, generic_owner: "", generic_parameters: &[] }
    }

    pub(in crate::modules::aggregation::registry) fn generic(
        self,
        generic_owner: &'a str,
        generic_parameters: &'a [GenericParam],
    ) -> Self {
        Self { module_path: self.module_path, generic_owner, generic_parameters }
    }
}

impl DeclarationRegistry {
    pub(crate) fn annotate_program_headers(
        &self,
        module_path: &str,
        program: &mut crate::ast::Program,
    ) {
        for declaration in &mut program.declarations {
            self.annotate_declaration(Scope::module(module_path), declaration);
        }
    }

    pub(in crate::modules::aggregation::registry) fn annotate_declaration(
        &self,
        scope: Scope<'_>,
        declaration: &mut TopLevelDecl,
    ) {
        match declaration {
            TopLevelDecl::Constant(value) => {
                value.identity =
                    value.identity.or_else(|| self.constant_id(scope.module_path, &value.name));
                self.resolve_scoped_type_name(scope, &mut value.ty);
                self.annotate_expr(scope, &mut value.initializer);
            }
            TopLevelDecl::Verb(value) => {
                value.identity =
                    value.identity.or_else(|| self.declared_id(Named::Verb, scope, &value.name));
                self.annotate_generics(scope, &mut value.generic_parameters);
                let owner = self.generic_owner(scope, &value.name, &value.generic_parameters);
                let scope = scope.generic(&owner, &value.generic_parameters);
                annotate_callable(self, scope, &mut value.params, &mut value.return_type);
                self.annotate_block(scope, &mut value.body);
            }
            TopLevelDecl::ExternalVerb(value) => {
                // An imported alias resolves its spelling (`ns::verb`) to the
                // identity of its source verb.
                value.identity =
                    value.identity.or_else(|| self.verb_id(scope.module_path, &value.name));
                // Its signature names types the way the module that declares the verb does.
                let declaring = self.declaring_scope(scope, value.identity);
                self.annotate_generics(declaring, &mut value.generic_parameters);
                let owner = self.generic_owner(scope, &value.name, &value.generic_parameters);
                let scope = declaring.generic(&owner, &value.generic_parameters);
                annotate_callable(self, scope, &mut value.params, &mut value.return_type);
            }
            TopLevelDecl::Struct(value) => self.annotate_struct(scope, value),
            TopLevelDecl::Enum(value) => self.annotate_enum_declaration(scope, value),
            TopLevelDecl::Pack(value) => self.annotate_pack(scope, value),
            TopLevelDecl::Serialize(value) => self.annotate_serialize(scope, value),
            TopLevelDecl::Perform(value) => self.annotate_perform(scope, value),
            TopLevelDecl::Role(value) => self.annotate_role(scope, value),
            TopLevelDecl::Import(_) | TopLevelDecl::OpenSibling(_) => {}
        }
    }

    pub(super) fn annotate_block(&self, scope: Scope<'_>, block: &mut crate::ast::Block) {
        for statement in &mut block.statements {
            self.annotate_stmt(scope, statement);
        }
    }

    /// REQ-TYPE-0026: a binding's written type follows the spelling of its type.
    /// REQ-TYPE-0034, BUG-0275: with the roles of its type arguments.
    fn annotate_stmt(&self, scope: Scope<'_>, statement: &mut crate::ast::Stmt) {
        use crate::ast::Stmt;

        match statement {
            Stmt::OwnerDecl { ty, resolved_type, initializer, span, .. } => {
                // A type the parser carried is unresolved and only holds the
                // source spans; the spelling may have been rewritten since.
                let carried = resolved_type.take_if(|type_name| type_name.resolved.is_none());
                if resolved_type.is_none()
                    && let Some(spelling) = ty
                    && let Some(mut type_name) =
                        crate::semantic::parse_type_name_key(spelling, *span)
                {
                    if let Some(carried) = &carried {
                        crate::ast::copy_source_spans(carried, &mut type_name);
                    }
                    let written = type_name.spelling();
                    self.resolve_scoped_type_name(scope, &mut type_name);
                    // The spelling the binding carries follows its type.
                    if ty.as_deref() == Some(written.as_str()) {
                        *ty = Some(type_name.spelling());
                    }
                    *resolved_type = Some(type_name);
                }
                if resolved_type.is_none() {
                    *resolved_type = carried;
                }
                self.annotate_expr(scope, initializer);
            }
            Stmt::Assignment { target, value, .. }
            | Stmt::CompoundAssignment { target, value, .. } => {
                self.annotate_place(scope, target);
                self.annotate_expr(scope, value);
            }
            Stmt::Expression { expression, .. } => self.annotate_expr(scope, expression),
            Stmt::If { condition, then_branch, else_branch, .. } => {
                self.annotate_conditional_stmt(scope, condition, then_branch, else_branch)
            }
            Stmt::Return { value, .. } => self.annotate_expr(scope, value),
            Stmt::Loop(block) | Stmt::Block(block) => self.annotate_block(scope, block),
            Stmt::ForRange { binding, start, end, body, .. } => {
                self.annotate_for_binding(scope, binding);
                self.annotate_for_range(scope, start, end, body)
            }
            Stmt::ForArray { binding, collection, body, .. } => {
                self.annotate_for_binding(scope, binding);
                self.annotate_for_array(scope, collection, body)
            }
            Stmt::Drop { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }

    fn annotate_conditional_stmt(
        &self,
        scope: Scope<'_>,
        condition: &mut crate::ast::Expr,
        then_branch: &mut crate::ast::Block,
        else_branch: &mut Option<crate::ast::IfBranch>,
    ) {
        self.annotate_expr(scope, condition);
        self.annotate_block(scope, then_branch);
        if let Some(branch) = else_branch {
            self.annotate_if_branch(scope, branch);
        }
    }

    /// REQ-CG-0049: the type that a loop binding declares names its declaration, as the declared
    /// type of an owner does. The spelling `ty` says which type it is, since it may have been
    /// rewritten after the parser read it; the type the parser carried gives the source spans.
    fn annotate_for_binding(&self, scope: Scope<'_>, binding: &mut crate::ast::ForBinding) {
        if binding.written_type.as_ref().is_some_and(|written| written.resolved.is_some()) {
            return;
        }
        let Some(spelling) = &binding.ty else { return };
        let Some(mut type_name) = crate::ast::parse_type_name_key(spelling, binding.span) else {
            return;
        };
        if let Some(carried) = &binding.written_type {
            crate::ast::copy_source_spans(carried, &mut type_name);
        }
        self.resolve_scoped_type_name(scope, &mut type_name);
        binding.written_type = Some(type_name);
    }

    fn annotate_for_range(
        &self,
        scope: Scope<'_>,
        start: &mut crate::ast::Expr,
        end: &mut crate::ast::Expr,
        body: &mut crate::ast::Block,
    ) {
        self.annotate_expr(scope, start);
        self.annotate_expr(scope, end);
        self.annotate_block(scope, body);
    }

    fn annotate_for_array(
        &self,
        scope: Scope<'_>,
        collection: &mut crate::ast::Expr,
        body: &mut crate::ast::Block,
    ) {
        self.annotate_expr(scope, collection);
        self.annotate_block(scope, body);
    }

    fn annotate_if_branch(&self, scope: Scope<'_>, branch: &mut crate::ast::IfBranch) {
        match branch {
            crate::ast::IfBranch::Block(block) => self.annotate_block(scope, block),
            crate::ast::IfBranch::ElseIf(expression) => self.annotate_expr(scope, expression),
        }
    }

    /// REQ-CG-0049: resolves the names in every index of `place`, also in the
    /// index of a place that an element of it is taken from
    /// (`a.rows[i as Usize].cells[j]`), so each type that an index names has
    /// its identity.
    fn annotate_place(&self, scope: Scope<'_>, place: &mut crate::ast::Place) {
        match place {
            crate::ast::Place::Binding { .. } => {}
            crate::ast::Place::Field { object, .. } => self.annotate_place(scope, object),
            crate::ast::Place::Index { target, index, .. } => {
                self.annotate_place(scope, target);
                self.annotate_expr(scope, index);
            }
        }
    }

    pub(super) fn annotate_expr(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        use crate::ast::Expr;

        match expression {
            Expr::BufferLiteral { length, .. }
            | Expr::Grouping { expression: length, .. }
            | Expr::Unary { expression: length, .. }
            | Expr::Borrow { expression: length, .. }
            | Expr::Try { expression: length, .. } => self.annotate_expr(scope, length),
            Expr::Cast { expression, target, .. } => {
                self.resolve_scoped_type_name(scope, target);
                self.annotate_expr(scope, expression);
            }
            Expr::Binary { left, right, .. } => {
                self.annotate_expr(scope, left);
                self.annotate_expr(scope, right);
            }
            Expr::Call { .. } => {
                self.annotate_call(scope, expression);
                Self::resolve_contextual_constructor(expression);
            }
            Expr::DottedCall { .. } => self.annotate_dotted_call(scope, expression),
            Expr::Constructor { .. } => self.annotate_constructor(scope, expression),
            Expr::StructLit { .. } => self.annotate_struct_literal(scope, expression),
            Expr::FieldAccess { .. } => {
                self.annotate_field_access(scope, expression);
                self.resolve_constructor(expression);
            }
            Expr::Index { target, index, .. } => {
                self.annotate_expr(scope, target);
                self.annotate_expr(scope, index);
            }
            Expr::Case { subject, branches, .. } => self.annotate_case(scope, subject, branches),
            Expr::If { condition, then_branch, else_branch, .. } => {
                self.annotate_if_expr(scope, condition, then_branch, else_branch)
            }
            Expr::Identifier { .. }
            | Expr::Integer { .. }
            | Expr::BoolLiteral { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. } => {}
        }
    }

    fn annotate_call(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        let crate::ast::Expr::Call {
            callee,
            resolved_type,
            generic_arguments,
            arguments,
            span,
            ..
        } = expression
        else {
            unreachable!()
        };
        for type_argument in generic_arguments {
            self.resolve_scoped_type_name(scope, type_argument);
        }
        if resolved_type.is_none()
            && callee_base(callee).is_some_and(|base| self.constructs_type(scope.module_path, base))
            && let Some(mut type_name) = crate::semantic::parse_type_name_key(callee, *span)
        {
            self.resolve_scoped_type_name(scope, &mut type_name);
            *resolved_type = Some(type_name);
        }
        for argument in arguments {
            self.annotate_expr(scope, &mut argument.expression);
        }
    }

    /// REQ-TYPE-0015: annotates the target and the arguments of a dotted call,
    /// resolves the type its target spells, and turns the call into a
    /// constructor when that target names an enum type.
    fn annotate_dotted_call(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        let crate::ast::Expr::DottedCall { target, target_type, arguments, span, .. } = expression
        else {
            unreachable!()
        };
        let written = target_type.take();
        let enum_type =
            receiver_type_name(target, *span, written.as_ref()).and_then(|mut type_name| {
                self.resolve_scoped_type_name(scope, &mut type_name);
                type_name.resolved.is_some().then_some(type_name)
            });
        self.annotate_expr(scope, target);
        for argument in arguments {
            self.annotate_expr(scope, &mut argument.expression);
        }
        self.resolve_dotted_constructor(expression, enum_type);
    }

    fn annotate_constructor(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        let Expr::Constructor { enum_type, arguments, .. } = expression else { unreachable!() };
        enum_type.iter_mut().for_each(|enum_type| self.resolve_scoped_type_name(scope, enum_type));
        for argument in arguments {
            self.annotate_expr(scope, &mut argument.expression);
        }
    }

    /// REQ-TYPE-0026: a struct literal names its type by the spelling of its identity.
    fn annotate_struct_literal(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        let Expr::StructLit { name, type_arguments, resolved_type, fields, span, .. } = expression
        else {
            unreachable!()
        };
        for type_argument in type_arguments.iter_mut() {
            self.resolve_scoped_type_name(scope, type_argument);
        }
        if resolved_type.is_none()
            && let Some(identity) = self.resolve(scope.module_path, name)
        {
            // The literal names its type by the spelling of its identity.
            if let Some(spelling) =
                self.type_spelling(crate::ast::DeclarationId::intern(identity.clone()))
            {
                *name = spelling;
            }
            *resolved_type = Some(crate::ast::TypeName::resolved(
                identity,
                name.clone(),
                type_arguments.clone(),
                None,
                *span,
            ));
        }
        for field in fields {
            self.annotate_expr(scope, &mut field.value);
        }
    }

    fn annotate_field_access(&self, scope: Scope<'_>, expression: &mut crate::ast::Expr) {
        let Expr::FieldAccess { object, resolved_type, span, .. } = expression else {
            unreachable!()
        };
        // A type the parser carried is unresolved and only holds the source
        // spans of a target that is a type application.
        let written = resolved_type.take_if(|type_name| type_name.resolved.is_none());
        if resolved_type.is_none()
            && let Some(mut type_name) = receiver_type_name(object, *span, written.as_ref())
        {
            self.resolve_scoped_type_name(scope, &mut type_name);
            if type_name.resolved.is_some() {
                *resolved_type = Some(type_name);
            }
        }
        self.annotate_expr(scope, object);
    }

    fn annotate_case(
        &self,
        scope: Scope<'_>,
        subject: &mut crate::ast::Expr,
        branches: &mut [crate::ast::CaseBranch],
    ) {
        use crate::ast::CaseBody;
        self.annotate_expr(scope, subject);
        for branch in branches {
            self.annotate_pattern(scope, &mut branch.pattern);
            if let Some(guard) = &mut branch.guard {
                self.annotate_expr(scope, guard);
            }
            match &mut branch.body {
                CaseBody::Expression(value) => self.annotate_expr(scope, value),
                CaseBody::Block(block) => self.annotate_block(scope, block),
            }
        }
    }

    fn annotate_if_expr(
        &self,
        scope: Scope<'_>,
        condition: &mut crate::ast::Expr,
        then_branch: &mut crate::ast::Block,
        else_branch: &mut Option<crate::ast::IfBranch>,
    ) {
        use crate::ast::IfBranch;
        self.annotate_expr(scope, condition);
        self.annotate_block(scope, then_branch);
        if let Some(branch) = else_branch {
            match branch {
                IfBranch::Block(block) => self.annotate_block(scope, block),
                IfBranch::ElseIf(expression) => self.annotate_expr(scope, expression),
            }
        }
    }
}

fn callee_base(callee: &str) -> Option<&str> {
    callee.split_once('[').map(|(base, _)| base)
}

/// The type that the target of a dotted call or a field access spells, at
/// `span`. Its type arguments carry their own source spans: those of
/// `written`, the type application as the parser read it, or the span of an
/// index that spells the argument (BUG-0179).
fn receiver_type_name(
    receiver: &Expr,
    span: crate::lexer::SourceSpan,
    written: Option<&crate::ast::TypeName>,
) -> Option<crate::ast::TypeName> {
    match receiver {
        Expr::Identifier { name, .. } => {
            let mut type_name = crate::ast::parse_type_name_with_mode(
                name,
                span,
                crate::ast::TypeNameParseMode::Permissive,
            )?;
            if let Some(written) = written
                && written.arguments.len() == type_name.arguments.len()
            {
                for (source, argument) in written.arguments.iter().zip(&mut type_name.arguments) {
                    crate::ast::copy_source_spans(source, argument);
                }
            }
            Some(type_name)
        }
        Expr::Index { target, index, .. } => {
            let Expr::Identifier { name, .. } = target.as_ref() else { return None };
            let Expr::Identifier { name: argument, span: argument_span, .. } = index.as_ref()
            else {
                return None;
            };
            let mut type_name = crate::ast::parse_type_name_with_mode(
                name,
                span,
                crate::ast::TypeNameParseMode::Permissive,
            )?;
            let argument = crate::ast::parse_type_name_with_mode(
                argument,
                *argument_span,
                crate::ast::TypeNameParseMode::Permissive,
            )?;
            type_name.arguments.push(argument);
            Some(type_name)
        }
        _ => None,
    }
}

pub(super) fn annotate_callable(
    registry: &DeclarationRegistry,
    scope: Scope<'_>,
    params: &mut [crate::ast::Param],
    return_type: &mut Option<crate::ast::ReturnType>,
) {
    for param in params {
        registry.resolve_scoped_type_name(scope, &mut param.ty);
    }
    if let Some(return_type) = return_type {
        registry.resolve_scoped_type_name(scope, &mut return_type.ty);
    }
}

impl crate::modules::aggregation::registry::declarations::DeclarationRegistry {
    /// The canonical identity of the verb `spelling` names: only a declared
    /// verb has one, an unresolved or ambiguous spelling has none.
    pub(in crate::modules::aggregation::registry) fn verb_id(
        &self,
        module_path: &str,
        spelling: &str,
    ) -> Option<crate::ast::DeclarationId> {
        self.resolve_named(Named::Verb, module_path, spelling)
            .filter(|id| matches!(id.identity(), crate::ast::DeclarationIdentity::Declaration(_)))
    }
}
