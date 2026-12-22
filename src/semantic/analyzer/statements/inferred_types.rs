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
        if crate::ast::names_builtin_type(&type_name.name) {
            let mut type_name = builtin_by_name(type_name);
            self.normalize_array_capacities(&mut type_name).ok();
            self.binding_type_names.insert(binding_index, type_name);
            return;
        }
        self.binding_type_names.insert(binding_index, type_name.clone());
    }
}

/// `type_name`, a type that the analysis spelled and that was read back from the spelling, with
/// what the names of the language in it name.
/// REQ-CG-0049: each name of it, at every depth, is the builtin type
/// of that name when the one list of the builtin names has it ([`TypeName::or_builtin_by_name`]).
fn builtin_by_name(mut type_name: TypeName) -> TypeName {
    type_name.arguments = type_name.arguments.into_iter().map(builtin_by_name).collect();
    type_name.or_builtin_by_name()
}
