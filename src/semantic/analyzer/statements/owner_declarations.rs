//! The declaration of a binding: the type it declares, the value it takes and what the analysis
//! keeps of the two.

use crate::ast::{BindingOrigin, Expr, Role, TypeName};
use crate::lexer::SourceSpan;
use crate::semantic::OwnershipCause;
use crate::semantic::calls::shapes::literal_takes_type;

use super::super::errors::{DeclaredPlace, SemanticError, SemanticErrorKind};
use super::Analyzer;

impl Analyzer {
    /// A local binding cannot have the `ins` role: `ins` is an exclusive loan
    /// that lasts for one call, so only a parameter and a call-site argument
    /// can hold it. REQ-VIEW-0090.
    fn reject_instrument_binding(
        role: &Role,
        name: &str,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role != Role::Ins {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidBindingRole {
                name: name.to_owned(),
                role: "ins".to_owned(),
            },
            span,
        })
    }

    pub(super) fn visit_owner_decl(
        &mut self,
        (origin, role, name): (BindingOrigin, &Role, &str),
        declared_type: Option<&TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        Self::reject_instrument_binding(role, name, span)?;
        let generated = origin.is_generated();
        // What the place expects of the value of a step (`step_types`).
        let expected = self.expected_expression_type.take();
        let chosen = expected.as_ref().filter(|expected| {
            matches!(initializer, Expr::If { .. } | Expr::Case { .. })
                || literal_takes_type(&expected.name, initializer)
        });
        let declared_type_name = declared_type
            .or(chosen)
            .map(|type_name| self.declared_binding_type(generated, name, type_name))
            .transpose()?;
        let expected = declared_type_name.as_ref().or(expected.as_ref());
        self.validate_owner_initializer(initializer, expected)?;
        // The place of a step gives a type to a value that has none of its own. Another value keeps
        // its type, such as a box whose contents the place observes, and the place judges it.
        let declared_type_name = declared_type_name.filter(|place| {
            let takes = || self.validate_declared_initializer(name, Some(place), initializer, span);
            declared_type.is_some() || takes().is_ok()
        });
        // A step that takes a view out of an `Option` or a `Result` observes it.
        let role = if generated && self.is_observed(initializer) { &Role::Abs } else { role };
        if let Some(declared) = &declared_type_name {
            self.validate_derived_type(declared)?;
        }
        self.validate_owner_binding(role, name, declared_type_name.as_ref(), initializer, span)?;
        self.initialize_owner_binding((origin, role), initializer, span)?;
        if *role == Role::Erg && origin != BindingOrigin::Read {
            self.reject_observed_part(name, declared_type_name.as_ref(), initializer, span)?;
        }
        let binding_index = self.bind_owner_binding(role, name, span)?;
        self.model.bindings[binding_index].origin = origin;
        if generated {
            self.record_step(initializer, binding_index);
        }
        self.record_owner_metadata(
            role,
            name,
            declared_type_name.as_ref(),
            initializer,
            binding_index,
            span,
        )?;
        self.record_held_value(role, initializer, binding_index)?;
        self.register_unhandled_candidate(role, name, binding_index, initializer, span);
        Ok(())
    }

    /// Keeps what the program wrote in the place of the binding that the analysis made for
    /// `initializer`, and whether the value of the binding belongs to nobody else.
    /// REQ-DIAG-0030, REQ-OWN-0138
    fn record_step(&mut self, initializer: &Expr, binding_index: usize) {
        let written = crate::semantic::methods::written_label(initializer);
        self.written_names.insert(binding_index, written);
        if self.belongs_to_nobody(initializer) || self.chooses_fresh_owner(initializer) {
            self.steps_of_fresh_values.insert(binding_index);
        }
    }

    /// The type that a binding declares, with the capacities of its arrays as numbers.
    /// REQ-OWN-0122: a type that the program writes makes no place of the type `Void`. The type
    /// of a step that the analysis declares is made from types that were checked where they are
    /// written.
    fn declared_binding_type(
        &self,
        generated: bool,
        name: &str,
        declared: &TypeName,
    ) -> Result<TypeName, SemanticError> {
        if !generated {
            let place = || DeclaredPlace::Binding(name.to_owned());
            self.reject_void_declaration(declared, place)?;
        }
        let mut type_name = declared.clone();
        self.normalize_array_capacities(&mut type_name)?;
        if !generated {
            self.validate_written_elements(&type_name)?;
        }
        Ok(type_name)
    }

    fn validate_owner_initializer(
        &mut self,
        initializer: &Expr,
        expected_type: Option<&crate::ast::TypeName>,
    ) -> Result<(), SemanticError> {
        self.visit_expression_with_expected(initializer, expected_type)?;
        self.plan_try_unwind(initializer);
        Ok(())
    }

    /// REQ-STD-0020: an `abs` binding may observe the contents of a box.
    fn validate_owner_binding(
        &mut self,
        role: &Role,
        name: &str,
        declared_type: Option<&crate::ast::TypeName>,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let views_box = *role == Role::Abs
            && declared_type.is_some_and(|ty| self.views_boxed_contents(ty, initializer));
        if !views_box {
            self.validate_declared_initializer(name, declared_type, initializer, span)?;
        }
        self.validate_arena_provenance_for_binding(name, initializer, span)
    }

    /// REQ-OWN-0024: binding an owned aggregate to an `erg` binding moves its source.
    /// REQ-CG-0071: the binding that holds what was read of a compared place takes nothing over.
    /// REQ-OWN-0129: a binding that the program writes owns what it takes. The step of an action
    /// that the analysis declares only passes it on. A part that only observes is no source: the
    /// type of the binding judges it (REQ-OWN-0127).
    fn initialize_owner_binding(
        &mut self,
        (origin, role): (BindingOrigin, &Role),
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role == Role::Erg && origin != BindingOrigin::Read {
            // A struct or enum read from a field moves by its field path.
            if !self.is_observed_part(initializer) {
                self.consume_owned_source(initializer, span, OwnershipCause::Binding)?;
            }
            if !origin.is_generated() {
                self.record_owned_value(initializer);
            }
        }
        if *role == Role::Abs {
            self.register_borrow(initializer, span)?;
        }
        Ok(())
    }

    fn bind_owner_binding(
        &mut self,
        role: &Role,
        name: &str,
        span: SourceSpan,
    ) -> Result<usize, SemanticError> {
        self.bind(role.clone(), name.to_owned(), span)?;
        self.binding(name, span)
    }

    fn record_owner_metadata(
        &mut self,
        role: &Role,
        name: &str,
        declared_type: Option<&crate::ast::TypeName>,
        initializer: &Expr,
        binding_index: usize,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        self.record_binding_type(role, binding_index, declared_type, initializer, span);
        self.record_binding_provenance(binding_index, initializer)?;
        self.record_arena_binding(binding_index);
        self.record_origin_binding(role, name, initializer, span)
    }

    /// Gives an `Arena` binding a fresh arena provenance, whether its type was
    /// declared or inferred from the initializer. An arena moved from another
    /// owner keeps the provenance of that arena.
    pub(in crate::semantic) fn record_arena_binding(&mut self, index: usize) {
        if self.binding_holds_arena(index) && !self.binding_arena_provenance.contains_key(&index) {
            let provenance = self.new_arena(self.binding_scope_depth[&index]);
            self.binding_arena_provenance.insert(index, provenance);
        }
    }

    fn record_origin_binding(
        &mut self,
        role: &Role,
        name: &str,
        initializer: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if *role != Role::Abs {
            return Ok(());
        }
        let index = self.binding(name, span)?;
        self.observe_in_binding(index, initializer, span)
    }
}
