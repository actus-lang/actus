//! `Boxed[T]`, the owner of one value in a block of its own, and the verb
//! `box` that builds it (ADR-0147).
//!
//! The block that holds the value is a participant, and the box is its owner.
//! The contents take part in an action through the role of that owner: `abs`
//! observes them, `ins` lends them and `dat` hands over the box. This module
//! answers which type a box holds, which places and arguments reach the
//! contents, and what a call of `box` releases when no block is left.

use crate::ast::{
    Argument, BOXED_TYPE_NAME, DeclarationIdentity, Expr, Role, StructFieldRole, TypeName,
    WrittenValue,
};
use crate::lexer::SourceSpan;

use super::TypeSubstitution;
use super::analyzer::{Analyzer, canonical_type_name};
use super::calls::VerbSignature;
use super::calls::shapes::expression_span;
use super::cleanup::{BoxCall, TemporaryRelease};
use super::enums::payload_slots;
use super::errors::{BoxedFormError, SemanticError, SemanticErrorKind};
use super::expression_types::Handed;
use super::generics::{ElementSizes, ResolvedType, arity_error};

impl Analyzer {
    /// REQ-STD-0018: checks the type `Boxed[T]`: it owns one `T`, so its one
    /// argument is a type that is not a view (REQ-STD-0021). `None` for any
    /// other type, a declaration of the program named `Boxed` included.
    pub(in crate::semantic) fn resolve_boxed_type(
        &self,
        type_name: &TypeName,
        sizes: ElementSizes,
    ) -> Option<Result<ResolvedType, SemanticError>> {
        match type_name.resolved_identity() {
            Some(DeclarationIdentity::Builtin { name }) if name == BOXED_TYPE_NAME => {}
            _ => return None,
        }
        let [contents] = type_name.arguments.as_slice() else {
            let found = type_name.arguments.len();
            return Some(Err(arity_error(BOXED_TYPE_NAME, 1, found, type_name.span)));
        };
        if let Some(role) = &contents.reference_role {
            let kind = SemanticErrorKind::Boxed(BoxedFormError::ViewContents {
                role: role.clone(),
                contents: contents.to_string(),
            });
            return Some(Err(SemanticError { kind, span: contents.span }));
        }
        Some(self.resolve_written_type(contents, sizes).map(|resolved| ResolvedType::Applied {
            name: BOXED_TYPE_NAME.to_owned(),
            arguments: vec![resolved],
        }))
    }

    /// REQ-STD-0020: the type whose fields or elements a place of `type_name`
    /// has: the contents of a box, and any other type itself.
    pub(in crate::semantic) fn contents_type(&self, type_name: TypeName) -> TypeName {
        match type_name.boxed_contents() {
            Some(contents) => contents.clone(),
            None => type_name,
        }
    }

    /// REQ-STD-0020: the type of the value that a field or an element of
    /// `object` is read from or written to. It is asked before the place is judged, and it judges
    /// neither the state of its root nor an index in it.
    /// REQ-TYPE-0084
    pub(in crate::semantic) fn place_type(&self, object: &Expr) -> Option<TypeName> {
        self.offered_type(object).map(|type_name| self.contents_type(type_name))
    }

    /// REQ-STD-0020: the struct whose fields the place `object` has.
    pub(in crate::semantic) fn place_struct_type(&self, object: &Expr) -> Option<String> {
        self.place_type(object)
            .filter(|type_name| self.struct_types.contains_key(&type_name.name))
            .map(|type_name| canonical_type_name(&type_name))
    }

    /// REQ-STD-0020: the pack whose fields the place `object` has.
    pub(in crate::semantic) fn place_pack_type(&self, object: &Expr) -> Option<String> {
        self.place_type(object)
            .filter(|type_name| self.pack_types.contains_key(&type_name.name))
            .map(|type_name| canonical_type_name(&type_name))
    }

    /// REQ-STD-0020: whether the argument `expression` is a box whose contents
    /// an `abs` parameter of the type `expected` observes or an `ins` parameter
    /// borrows for the call. A `dat` or `erg` parameter takes an owner, and the
    /// owner of the contents is the box, so it never takes the contents
    /// (REQ-STD-0021).
    pub(in crate::semantic) fn lends_boxed_contents(
        &self,
        role: &Role,
        expected: &TypeName,
        expression: &Expr,
    ) -> bool {
        matches!(role, Role::Abs | Role::Ins)
            && self.resolved_type_name(expression).is_some_and(|found| {
                found.boxed_contents().is_some_and(|contents| contents == expected)
            })
    }

    /// REQ-STD-0020: records that `argument` lends the contents of a box to `parameter`, so
    /// that code generation passes their place and not the box.
    pub(in crate::semantic) fn record_lent_contents(
        &mut self,
        argument: &Argument,
        (_, role, expected): &(String, Role, TypeName),
    ) {
        if !self.lends_boxed_contents(role, expected, &argument.expression) {
            return;
        }
        let span = expression_span(&argument.expression);
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.lent.start);
        if !self.model.lent_contents[start..].contains(&span) {
            self.model.lent_contents.push(span);
        }
    }

    /// REQ-STD-0020: whether a value of `type_name` takes part as the receiver of `role`: its type
    /// performs the role, or it is a box whose contents do and no method of the role takes its
    /// receiver as an owner, which the contents of a box never are.
    pub(in crate::semantic) fn performs_role(&self, role: &str, type_name: &TypeName) -> bool {
        if self.has_performance(role, type_name) {
            return true;
        }
        let Some(contents) = type_name.boxed_contents() else { return false };
        let lent = self.role_types.get(role).is_some_and(|definition| {
            definition.methods.iter().all(|method| {
                method
                    .params
                    .first()
                    .is_some_and(|receiver| matches!(receiver.role, Role::Abs | Role::Ins))
            })
        });
        lent && self.performs_role(role, contents)
    }
}

impl Analyzer {
    /// REQ-STD-0019, REQ-STD-0022: a call of `box`: the argument is what the block is built
    /// from, the call is checked like the call of any verb, and the owners that it releases
    /// without a block are recorded.
    pub(in crate::semantic) fn visit_box_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        signature: &VerbSignature,
    ) -> Result<Handed, SemanticError> {
        self.validate_box_argument(arguments)?;
        let handed = self.visit_call_with_signature(callee, arguments, span, signature, None)?;
        let ([argument], [(_, _, contents)]) = (arguments, signature.params.as_slice()) else {
            unreachable!("a call of `box` that was accepted has the one argument of its signature")
        };
        self.record_box_call(&argument.expression, contents, span);
        Ok(handed)
    }

    /// REQ-STD-0019: the value of `box` is written directly into the block, so
    /// the argument says what to write there: a struct literal or an array
    /// constructor. A value that a binding or a call already holds would first
    /// be held in a frame and is rejected with `E1164`.
    fn validate_box_argument(&self, arguments: &[Argument]) -> Result<(), SemanticError> {
        let rejected =
            arguments.iter().find(|argument| !self.is_built_in_place(&argument.expression));
        let Some(argument) = rejected else { return Ok(()) };
        let found = describe_box_argument(&argument.expression);
        Err(SemanticError {
            kind: SemanticErrorKind::Boxed(BoxedFormError::ArgumentNotInPlace { found }),
            span: expression_span(&argument.expression),
        })
    }

    /// Whether the argument `value` of `box` says what to write into the
    /// block: a struct literal or an array constructor. A pack literal is one
    /// scalar.
    fn is_built_in_place(&self, value: &Expr) -> bool {
        match value.written_value() {
            Some(WrittenValue::Literal(_)) => !self.is_pack_literal(value),
            Some(WrittenValue::ZeroedArray) => true,
            Some(WrittenValue::Variant { .. }) | None => false,
        }
    }

    fn is_pack_literal(&self, value: &Expr) -> bool {
        let Expr::StructLit { name, .. } = value.ungrouped() else { return false };
        self.pack_types.contains_key(name)
    }

    /// REQ-STD-0022: records the call of `box` at `span`, which builds `value` of the type
    /// `contents`, and the owners it releases when no block could be allocated: each owner
    /// handed over for a part of the value, in the reverse declaration order of the fields that
    /// would have held them, as a struct releases its fields. The value itself was never built,
    /// and neither was a value written for a part of it, so no drop contract of either runs.
    fn record_box_call(&mut self, value: &Expr, contents: &TypeName, span: SourceSpan) {
        let mut owners = Vec::new();
        self.collect_handed_over(value, contents, span, &mut owners);
        let contents = contents.clone();
        let start = self.model.verb_cleanups.last().map_or(0, |record| record.boxes.start);
        let known = self.model.box_calls[start..].iter_mut().find(|call| call.span == span);
        match known {
            Some(call) => call.owners = owners,
            None => self.model.box_calls.push(BoxCall { span, contents, owners }),
        }
    }

    /// Adds the owners that `value` hands over to a place of `type_name`. A
    /// value written part by part is no owner: it is made in its place, so
    /// only the owners its parts receive exist before, the last declared part
    /// first. Any other value that owns a resource is handed over itself.
    fn collect_handed_over(
        &self,
        value: &Expr,
        type_name: &TypeName,
        call: SourceSpan,
        owners: &mut Vec<TemporaryRelease>,
    ) {
        match value.written_value() {
            Some(WrittenValue::ZeroedArray) => {}
            Some(WrittenValue::Literal(fields)) if !self.is_pack_literal(value) => {
                let accepted = "a struct literal that was accepted gives every field its value";
                for (name, declared) in self.owned_fields(type_name).into_iter().rev() {
                    let written = fields.iter().find(|field| field.name == name);
                    let value = &written.expect(accepted).value;
                    self.collect_handed_over(value, &declared, call, owners);
                }
            }
            Some(WrittenValue::Variant { variant, arguments, .. }) => {
                let accepted = "a variant that was accepted gives every payload field its value";
                let fields = self.payload_fields(type_name, variant);
                let slots =
                    fields.iter().map(|(name, slot)| (name.as_str(), !slot.holds_nothing()));
                let names = payload_slots::argument_names(arguments);
                let filled = payload_slots::slots_stood_for(names, &slots.collect::<Vec<_>>());
                for (place, (_, declared)) in fields.iter().enumerate().rev() {
                    let views = matches!(declared.reference_role, Some(Role::Abs | Role::Ins));
                    if views || declared.holds_nothing() {
                        continue;
                    }
                    let written = filled.iter().position(|slot| *slot == Some(place));
                    let value = &arguments[written.expect(accepted)].expression;
                    self.collect_handed_over(value, declared, call, owners);
                }
            }
            Some(WrittenValue::Literal(_)) | None => {
                if self.type_owns_released_resource(type_name) {
                    owners.push(TemporaryRelease {
                        span: expression_span(value.ungrouped()),
                        release_after: call,
                        type_name: type_name.clone(),
                        taken: None,
                    });
                }
            }
        }
    }

    /// The fields of the struct `type_name` that own their values, in
    /// declaration order, with the types they have in it.
    fn owned_fields(&self, type_name: &TypeName) -> Vec<(String, TypeName)> {
        let definition = self.struct_types.get(&type_name.name);
        let definition = definition.expect("a struct literal names a struct");
        let owned = definition
            .fields
            .iter()
            .filter(|field| !matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins));
        owned
            .map(|field| {
                let declared = self.specialized_field_type(type_name, &field.name);
                (field.name.clone(), declared.expect("a field has a type"))
            })
            .collect()
    }

    /// The payload fields of `variant` of the enum `type_name`, in declaration order, with the
    /// types they have in it. A field without a name is named by its place.
    fn payload_fields(&self, type_name: &TypeName, variant: &str) -> Vec<(String, TypeName)> {
        let declared = self.enum_types.get(&type_name.name).and_then(|definition| {
            let found = definition.variants.iter().find(|found| found.name == variant)?;
            Some((definition, &found.payload))
        });
        let (definition, payload) = declared.expect("a constructor names a variant");
        let fields = payload_slots::declared_slots(payload);
        let substitution = TypeSubstitution::for_type(
            &definition.name,
            &definition.generic_parameters,
            &type_name.arguments,
            type_name.span,
        )
        .expect("a type that was accepted gives every type parameter its argument");
        fields.into_iter().map(|(name, ty)| (name, substitution.apply(ty))).collect()
    }
}

/// What the argument of `box` is, as the message of `E1164` names it.
fn describe_box_argument(expression: &Expr) -> String {
    match expression {
        Expr::Grouping { expression, .. } => describe_box_argument(expression),
        Expr::Identifier { name, .. } => format!("the binding `{name}`"),
        Expr::FieldAccess { field, .. } => format!("the field `{field}`"),
        Expr::Index { .. } => "an element".to_owned(),
        Expr::Call { callee, .. } => format!("the result of `{callee}`"),
        Expr::StructLit { name, .. } => format!("the pack `{name}`"),
        Expr::Constructor { enum_type, variant, .. } => format!("`{enum_type}.{variant}`"),
        _ => "an expression".to_owned(),
    }
}
