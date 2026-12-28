use crate::semantic::OwnershipCause;
use std::collections::BTreeSet;

use crate::ast::{Argument, EnumDef, EnumPayload, Expr, NodeId, Role, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::shapes::literal_takes_type;
use crate::semantic::errors::{SemanticError, SemanticErrorKind};
use crate::semantic::views::Origin;

use super::super::payload_slots;
use super::variants;

/// The payload of a variant as a constructor writes it: the payload slots of the variant in
/// the order of its declaration, each with its name and its type in the constructed type,
/// whether the variant declares named fields, and the arguments.
struct WrittenPayload<'a> {
    slots: Vec<(String, TypeName)>,
    named: bool,
    arguments: &'a [Argument],
    span: SourceSpan,
}

impl Analyzer {
    /// REQ-TYPE-0015: checks a constructor against the variant it names: the
    /// variant exists, the payload has the declared shape and each argument
    /// has the declared type. `written` holds the arguments between the parentheses, `None` where
    /// the constructor has no parentheses.
    /// REQ-TYPE-0071: a variant with a payload is written with them, also when no argument stands
    /// for a slot of it (E1041).
    pub(in crate::semantic) fn validate_enum_constructor(
        &mut self,
        enum_type: &TypeName,
        variant: &str,
        written: Option<&[Argument]>,
        (span, node): (SourceSpan, NodeId),
    ) -> Result<(), SemanticError> {
        let arguments = written.unwrap_or_default();
        let enum_name = enum_type.name.clone();
        let definition = self.enum_types[&enum_name].clone();
        let substitution = self.constructed_type_arguments(enum_type, &definition, span)?;
        let declared = definition.variants.iter().position(|declared| declared.name == variant);
        let Some(place) = declared else {
            return Err(variants::unknown_variant(&enum_name, variant, span));
        };
        let candidate = &definition.variants[place];
        let named = self.compared_type(enum_type).map(|held| held.ty);
        self.take_parts(|analyzer| match &candidate.payload {
            EnumPayload::Unit => {
                analyzer.validate_variant_count(&enum_name, variant, 0, arguments, span)?;
                analyzer.record_variant(node, named, place, Vec::new());
                Ok(())
            }
            payload => {
                let apply = |slot: &TypeName| match &substitution {
                    Some(types) => types.apply(slot),
                    None => slot.clone(),
                };
                let declared = payload_slots::declared_slots(payload);
                let slots = declared.into_iter().map(|(name, slot)| (name, apply(slot)));
                let slots = slots.collect::<Vec<_>>();
                let names = slots.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
                let with_names = matches!(payload, EnumPayload::Struct(_));
                let payload = WrittenPayload { slots, named: with_names, arguments, span };
                let stood_for =
                    analyzer.validate_payload_arguments(&enum_name, variant, payload)?;
                if written.is_none() {
                    return Err(variants::without_parentheses(enum_type, variant, span));
                }
                let written = stood_for.iter().map(|slot| names[*slot].clone()).collect();
                analyzer.record_written_slots(node, written);
                analyzer.record_variant(node, named, place, stood_for);
                Ok(())
            }
        })
    }

    /// Judges the type that the constructor at `span` builds and gives what its type arguments
    /// stand for in the generic enum `definition`; `None` for an enum without type parameters.
    fn constructed_type_arguments(
        &mut self,
        enum_type: &TypeName,
        definition: &EnumDef,
        span: SourceSpan,
    ) -> Result<Option<TypeSubstitution>, SemanticError> {
        if definition.generic_parameters.is_empty() {
            return Ok(None);
        }
        if !enum_type.arguments.is_empty() {
            self.validate_derived_type(enum_type)?;
            // The type of a contextual `Ok` or `Err` is the one of its place and is written there.
            if span.start <= enum_type.span.start && enum_type.span.end <= span.end {
                self.validate_written_elements(enum_type)?;
            }
        }
        TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &enum_type.arguments,
            enum_type.span,
        )
        .map(Some)
    }

    /// REQ-TYPE-0057: the arguments of a variant stand for the payload slots that hold
    /// something: the ones without a name for those slots in order, and one that names a field
    /// for that field; a slot of the type `Void` takes none
    /// ([`payload_slots::slots_stood_for`]). Another number of arguments is `E1041`, and the
    /// expected count is the number of slots that hold something. A variant with named
    /// fields is written with names, each once.
    /// REQ-CG-0057: an instance of a generic verb names the slot at each argument, also the
    /// place of a positional slot, which no program can write.
    /// Returns the place of the slot that each argument stands for.
    fn validate_payload_arguments(
        &mut self,
        enum_name: &str,
        variant: &str,
        written: WrittenPayload<'_>,
    ) -> Result<Vec<usize>, SemanticError> {
        let WrittenPayload { slots, named, arguments, span } = written;
        let holds = slots.iter().map(|(name, slot)| (name.as_str(), !slot.holds_nothing()));
        let holds = holds.collect::<Vec<_>>();
        let names = payload_slots::argument_names(arguments);
        let stood_for = self.judged_slots(&names, &holds).map_err(|expected| {
            variants::argument_count(enum_name, variant, expected, arguments.len(), span)
        })?;
        let mut seen = BTreeSet::new();
        let mut filled = Vec::with_capacity(arguments.len());
        let mut held = Origin::none();
        for (argument, place) in arguments.iter().zip(stood_for) {
            let unnamed = variants::unnamed_argument(enum_name, variant, argument);
            let name = match &argument.name {
                None if named => return Err(unnamed),
                name => name,
            };
            let repeated = name.as_ref().is_some_and(|name| !seen.insert(name.clone()));
            let Some(place) = place.filter(|_| !repeated) else {
                let name = name.as_deref().unwrap_or_default();
                return Err(variants::named_argument_error(enum_name, variant, name, argument));
            };
            let (slot, expected) = &slots[place];
            self.validate_variant_argument(enum_name, variant, slot, expected, argument)?;
            self.ensure_held_views_alive(&held, variants::argument_span(argument))?;
            let observes = expected.reference_role == Some(Role::Abs);
            held = held.with(self.held_by_part(&argument.expression, observes));
            filled.push(place);
        }
        Ok(filled)
    }

    fn validate_variant_count(
        &self,
        enum_name: &str,
        variant: &str,
        expected: usize,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if expected == arguments.len() {
            return Ok(());
        }
        Err(variants::argument_count(enum_name, variant, expected, arguments.len(), span))
    }

    /// Checks the argument written for the payload slot `parameter` of the type `expected`.
    /// REQ-TYPE-0057: a slot of the type `Void` holds nothing, so an argument written for it is
    /// rejected (E1141). The argument is judged first as any value is: a call of a verb
    /// without a result hands nothing over and is no argument (REQ-OWN-0106, E1141).
    /// REQ-CG-0057: the instance of a generic verb is no written program, and is not rejected.
    fn validate_variant_argument(
        &mut self,
        enum_name: &str,
        variant: &str,
        parameter: &str,
        expected: &TypeName,
        argument: &Argument,
    ) -> Result<(), SemanticError> {
        self.drops_next_value = false;
        if expected.holds_nothing() {
            self.visit_expression(&argument.expression)?;
            // The instance of a generic verb keeps the argument of a slot of a type
            // parameter, which hands nothing over where the instance gives `Void`.
            if self.instance_gives_void {
                return Ok(());
            }
            return Err(variants::void_slot_argument(enum_name, variant, parameter, argument));
        }
        match self.fill_payload_slot(&format!("{enum_name}.{variant}"), expected, argument)? {
            None => Ok(()),
            Some((expected, found)) => Err(SemanticError {
                kind: SemanticErrorKind::EnumVariantArgumentTypeMismatch {
                    variant: variant.to_owned(),
                    parameter: parameter.to_owned(),
                    expected,
                    found,
                },
                span: variants::argument_span(argument),
            }),
        }
    }

    /// Judges `argument` for the payload `slot` of `constructor` and stores it there. One rule
    /// holds for the slots of every enum, those of `Result` included: a slot that owns takes an
    /// owner of its type, a slot that observes takes any participant of its type, and a literal
    /// takes the type of the slot. Gives the names of the two types back when the slot does not
    /// take the argument.
    /// REQ-TYPE-0081, REQ-TYPE-0087
    pub(in crate::semantic) fn fill_payload_slot(
        &mut self,
        constructor: &str,
        slot: &TypeName,
        argument: &Argument,
    ) -> Result<Option<(String, String)>, SemanticError> {
        let value = &argument.expression;
        self.visit_expression_with_expected(value, Some(slot))?;
        self.reject_view_in_slot(slot, value, variants::argument_span(argument))?;
        // A view in a payload may observe the contents of a box.
        let views_box =
            slot.reference_role == Some(Role::Abs) && self.views_boxed_contents(slot, value);
        if !views_box && !self.slot_takes(slot, value) && !literal_takes_type(&slot.name, value) {
            return Ok(Some(self.mismatched_type_names(slot, value)));
        }
        self.validate_expected_literal(value, slot)?;
        self.store_enum_payload(constructor, slot, value, variants::argument_span(argument))?;
        Ok(None)
    }

    /// Stores a constructor argument in an enum payload. A struct, an enum, a
    /// buffer, an arena, or any type that holds a resource moves into the
    /// enum value (ADR-0046 3, ADR-0059, ADR-0124).
    /// An `abs` payload is a read-only view instead: it freezes its source for
    /// the rest of the block, as for an `abs` binding (ADR-0016, ADR-0046 2.3).
    /// REQ-VIEW-0098: an `abs` payload never holds a fresh owner (`E1160`); `variant` names the
    /// payload in that diagnostic.
    pub(in crate::semantic) fn store_enum_payload(
        &mut self,
        variant: &str,
        payload_type: &TypeName,
        expression: &Expr,
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if payload_type.reference_role == Some(Role::Abs) {
            let holder = format!("the `abs` payload of `{variant}`");
            self.reject_fresh_owner_in_view(payload_type, expression, holder)?;
            return self.register_view_borrow(expression, span);
        }
        self.reject_move_out_of_view(expression, span)?;
        let owns = payload_type.reference_role.is_none() && self.type_moves_on_store(payload_type);
        if owns {
            if payload_type.is_language_type("Arena") {
                self.ensure_given_arena_free(expression, span)?;
            }
            return self.take_part(expression, span, OwnershipCause::Payload);
        }
        Ok(())
    }
}
