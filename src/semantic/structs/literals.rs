use crate::semantic::OwnershipCause;
use std::collections::BTreeSet;

use crate::ast::{Expr, StructDef, StructField, StructFieldInit, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::TypeSubstitution;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::views::Origin;

impl Analyzer {
    pub(crate) fn validate_struct_literal(
        &mut self,
        name: &str,
        type_arguments: &[TypeName],
        resolved_type: Option<&TypeName>,
        fields: &[StructFieldInit],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let Some(definition) = self.struct_types.get(name).cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownType { name: name.to_owned() },
                span,
            });
        };
        let declared_type = resolved_type.expect(
            "internal compiler error: struct literal reached semantic validation without a resolved type",
        );
        self.validate_type_reference(declared_type)?;
        let substitution =
            TypeSubstitution::for_type(name, &definition.generic_parameters, type_arguments, span)?;
        self.validate_struct_initializers(name, &definition, &substitution, fields, span)
    }

    fn validate_struct_initializers(
        &mut self,
        name: &str,
        definition: &StructDef,
        substitution: &TypeSubstitution,
        fields: &[StructFieldInit],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        let mut initialized = BTreeSet::new();
        for initializer in fields {
            if !initialized.insert(initializer.name.clone()) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::DuplicateStructField {
                        struct_name: name.to_owned(),
                        field: initializer.name.clone(),
                    },
                    span: initializer.span,
                });
            }
        }
        let mut holder = self.holder_fields(name, fields);
        self.take_parts(|analyzer| {
            let mut held = Origin::none();
            for initializer in fields {
                let observes =
                    analyzer.validate_struct_initializer(name, substitution, initializer)?;
                if let Some(holder) = &mut holder {
                    analyzer.judge_holder_field(name, initializer, observes, holder)?;
                }
                analyzer.ensure_held_views_alive(&held, initializer.span)?;
                held = held.with(analyzer.held_by_part(&initializer.value, observes));
            }
            Ok(())
        })?;
        self.validate_missing_struct_fields(name, definition, &initialized, span)
    }

    /// REQ-COPY-0001, REQ-COPY-0002: a struct literal moves its sources and copies nothing
    /// implicitly. REQ-VIEW-0098: an `abs` field never holds a fresh owner (`E1160`).
    /// REQ-OWN-0037, BUG-0238: a plain field that receives a value of a type parameter's type
    /// moves it.
    /// REQ-OWN-0129: a field that is written with `erg` owns what it takes; one without a role takes
    /// it as the type argument says, so it observes where the argument is a view (REQ-VIEW-0124).
    /// Gives whether the field observes.
    fn validate_struct_initializer(
        &mut self,
        name: &str,
        substitution: &TypeSubstitution,
        initializer: &StructFieldInit,
    ) -> Result<bool, SemanticError> {
        let Some(field) = self.struct_field(name, &initializer.name).cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownStructField {
                    struct_name: name.to_owned(),
                    field: initializer.name.clone(),
                },
                span: initializer.span,
            });
        };
        let mut expected = substitution.apply(&field.ty);
        self.normalize_array_capacities(&mut expected)?;
        let observes = field_observes(&field, &expected);
        if observes {
            expected.reference_role = None;
        }
        self.visit_consumed_expression_with_expected(&initializer.value, &expected)?;
        // An `abs` field may observe the contents of a box.
        let views_box = observes && self.views_boxed_contents(&expected, &initializer.value);
        if !views_box {
            let (value, span) = (&initializer.value, initializer.span);
            let slot = (initializer.name.as_str(), observes);
            self.validate_field_value_type(name, slot, &expected, value, span)?;
        }
        // An `erg` field takes ownership of its source (ADR-0046 2.2). A plain
        // field has no ownership marker, but a move-only value placed in it is
        // part of the new aggregate's move and cleanup plan (ADR-0046 2.1, 3),
        // so the source is consumed as for an `erg` field and cannot stay
        // behind as a second owner of the same store (ADR-0030).
        let owning = field.role == StructFieldRole::Erg
            || (field.role == StructFieldRole::Value
                && !observes
                && self.moves_as_owned_value(&initializer.value));
        if owning {
            let cause = OwnershipCause::FieldInitializer {
                struct_name: name.to_owned(),
                field: initializer.name.clone(),
            };
            self.take_part(&initializer.value, initializer.span, cause)?;
            if field.role == StructFieldRole::Erg {
                self.record_owned_value(&initializer.value);
            }
        } else if observes {
            let holder = format!("the `abs` field `{}` of `{name}`", initializer.name);
            self.reject_fresh_owner_in_view(&expected, &initializer.value, holder)?;
            self.register_view_borrow(&initializer.value, initializer.span)?;
        }
        Ok(observes)
    }

    fn validate_missing_struct_fields(
        &self,
        name: &str,
        definition: &StructDef,
        initialized: &BTreeSet<String>,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        for field in &definition.fields {
            if !initialized.contains(&field.name) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::MissingStructField {
                        struct_name: name.to_owned(),
                        field: field.name.clone(),
                    },
                    span,
                });
            }
        }
        Ok(())
    }

    /// Checks that `value` has the type of the field `field`, or is a literal that names no type
    /// and is settled by the field.
    /// REQ-TYPE-0069: a computed value and a literal with a suffix have a type of their own.
    /// REQ-CG-0085, REQ-VIEW-0124: a field that observes takes an owner and every view of its type,
    /// and one that owns takes no view. REQ-OWN-0132: whatever the type argument says, nobody gives a
    /// field that is written with `erg` a participant that is only observed.
    /// REQ-TYPE-0081
    pub(crate) fn validate_field_value_type(
        &self,
        struct_name: &str,
        (field, observes): (&str, bool),
        expected_type: &TypeName,
        value: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if !observes {
            self.reject_view_in_slot(expected_type, value, span)?;
        }
        // A number and a `String` are values that no owner releases, so who holds one is not asked.
        let valued = self
            .type_of(value)
            .is_some_and(|held| self.is_scalar_type(held) || held.is_language_type("String"));
        let owned = expected_type.reference_role.is_none() && !self.is_observed(value);
        let takes = self.value_has_type(expected_type, value) && (observes || valued || owned);
        if takes || literal_takes_type(&expected_type.name, value) {
            return self.validate_expected_literal(value, expected_type);
        }
        // A field that owns asks for an owner, also where its type argument is a view.
        let asked = TypeName { reference_role: None, ..expected_type.clone() };
        let asked = if observes || !self.is_observed(value) { expected_type } else { &asked };
        let (expected, found) = self.mismatched_type_names(asked, value);
        Err(SemanticError {
            kind: SemanticErrorKind::StructFieldTypeMismatch {
                struct_name: struct_name.to_owned(),
                field: field.to_owned(),
                expected,
                found,
            },
            span,
        })
    }
}

/// Whether the field `field` observes what it is given, where the type arguments give it the type
/// `given`: it is declared `abs`, or it takes a type argument that is a view as it is given. A
/// field that is written with `erg` owns what it takes.
/// REQ-OWN-0129, REQ-VIEW-0124
pub(super) fn field_observes(field: &StructField, given: &TypeName) -> bool {
    field.role == StructFieldRole::Abs
        || field.role == StructFieldRole::Value && given.reference_role.is_some()
}
