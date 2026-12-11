use crate::ast::{Expr, Role, TypeName};

use super::super::Analyzer;

impl Analyzer {
    /// Records the type of the binding `binding_index`, as it is written or as `initializer` has
    /// it. What an `abs` binding observes is a view by the role of the binding.
    /// REQ-VIEW-0112
    pub(super) fn record_binding_type(
        &mut self,
        role: &Role,
        binding_index: usize,
        declared: Option<&TypeName>,
        initializer: &Expr,
        span: crate::lexer::SourceSpan,
    ) {
        if let Some(type_name) = declared {
            self.binding_type_names.insert(binding_index, type_name.clone());
        } else {
            self.record_inferred_binding_type(binding_index, initializer, span);
        }
        if *role == Role::Abs
            && let Some(type_name) = self.binding_type_names.get_mut(&binding_index)
        {
            type_name.reference_role = None;
        }
    }

    fn record_inferred_binding_type(
        &mut self,
        binding_index: usize,
        initializer: &Expr,
        span: crate::lexer::SourceSpan,
    ) {
        if let Some(type_name) = self.resolved_type_name(initializer) {
            self.binding_type_names.insert(binding_index, type_name);
            return;
        }
        if initializer.arms_always_leave() {
            // No arm hands the binding a value, so it holds none and nothing is released.
            let nothing = TypeName::builtin("Void", Vec::new(), None, span);
            self.binding_type_names.insert(binding_index, nothing);
            return;
        }
        let Some(type_name) = self.expression_type_name(initializer) else { return };
        let Some(type_name) = super::super::calls::parse_type_name_key(&type_name, span) else {
            return;
        };
        if is_inferred_builtin_type(&type_name.name) {
            let arguments =
                type_name.arguments.into_iter().map(mark_inferred_builtin_types).collect();
            let mut type_name = TypeName::builtin(
                type_name.name,
                arguments,
                type_name.reference_role,
                type_name.span,
            );
            self.normalize_array_capacities(&mut type_name).ok();
            self.binding_type_names.insert(binding_index, type_name);
            return;
        }
        self.binding_type_names.insert(binding_index, type_name.clone());
    }
}

fn is_inferred_builtin_type(name: &str) -> bool {
    crate::ast::lookup_builtin_type(name).is_some()
        || crate::ast::primitive_type(name).is_some()
        || matches!(name, "Option" | "Result" | "Arena")
}

fn mark_inferred_builtin_types(mut type_name: TypeName) -> TypeName {
    let arguments = type_name.arguments.into_iter().map(mark_inferred_builtin_types).collect();
    if is_inferred_builtin_type(&type_name.name) {
        return TypeName::builtin(
            type_name.name,
            arguments,
            type_name.reference_role,
            type_name.span,
        );
    }
    type_name.arguments = arguments;
    type_name
}
