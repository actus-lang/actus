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
    /// REQ-CG-0049, REQ-CG-0079: it is the type in the record of the initializer, with the identity
    /// of what it names; where control leaves the initializer, the type that it names. One that
    /// names none leaves a binding that holds nothing. No type is read back from a spelling.
    fn record_inferred_binding_type(
        &mut self,
        binding_index: usize,
        initializer: &Expr,
        span: crate::lexer::SourceSpan,
    ) {
        let named = match self.type_of(initializer) {
            Some(named) => self.spelled(named, span),
            None => TypeName::builtin("Void", Vec::new(), None, span),
        };
        self.binding_type_names.insert(binding_index, named);
    }
}
