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

    /// Records the type that `initializer` gives the binding `binding_index`, declared at `span`.
    /// REQ-CG-0049: it is the type that the analysis has for the initializer, with the identity
    /// of what it names, and for a value that has no other type, like the number that an
    /// intrinsic gives, the builtin type of that value. No type is read back from a spelling.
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
        if initializer.always_leaves() {
            // Nothing hands the binding a value. It has the type that the initializer names, and
            // one that names none leaves a binding that holds nothing.
            let named = self.type_of(initializer).map(|named| self.spelled(named, span));
            let named = named.unwrap_or_else(|| TypeName::builtin("Void", Vec::new(), None, span));
            self.binding_type_names.insert(binding_index, named);
            return;
        }
        if let Some(type_name) = self.builtin_type_name(initializer, span) {
            self.binding_type_names.insert(binding_index, type_name);
        }
    }
}
