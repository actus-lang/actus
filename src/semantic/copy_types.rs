use crate::ast::{
    DeclarationId, EnumDef, EnumPayload, PackDecl, StructDef, StructFieldRole, TypeName,
};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{ArrayCopyError, SemanticError, SemanticErrorKind};
use crate::semantic::types::canonical_type_name;

/// One field of a struct or one payload of an enum variant under `meta copy`.
struct CopyField<'a> {
    name: String,
    type_name: &'a TypeName,
    span: SourceSpan,
    /// An `abs` or `ins` field is a view, which is never a copy type.
    view: bool,
}

impl Analyzer {
    /// Whether a value of this type may be duplicated by the written
    /// `copy(value: abs x)` (ADR-0124): a scalar, a `String` (REQ-COPY-0035), a struct, enum or pack
    /// declared `meta copy`, or an array of copy types. A view never is.
    /// A type parameter is one when only a number can be given for it, whatever it is called
    /// (REQ-COPY-0032, REQ-TYPE-0081).
    /// REQ-COPY-0010, REQ-COPY-0012: the types that the written `copy(value: abs x)` may duplicate.
    pub(in crate::semantic) fn type_is_copy(&self, type_name: &TypeName) -> bool {
        if type_name.reference_role.is_some() {
            return false;
        }
        let name = type_name.name.as_str();
        if type_name.is_type_parameter() {
            return self.is_numeric_parameter(name);
        }
        if name == "Array" {
            return type_name.arguments.first().is_some_and(|element| self.type_is_copy(element));
        }
        self.type_is_value(type_name)
            || self.struct_types.get(name).is_some_and(StructDef::is_copy)
            || self.enum_types.get(name).is_some_and(EnumDef::is_copy)
            || self.pack_types.get(name).is_some_and(PackDecl::is_copy)
    }

    /// The error of a use of the binding `index` after its value moved. An array was copied if the
    /// program had written so (REQ-OWN-0035).
    /// REQ-OWN-0116: an owner that a conditional handed over on one path and released on
    /// another is reported as that (`E1173`).
    pub(in crate::semantic) fn use_after_move(&self, index: usize) -> SemanticErrorKind {
        let name = self.model.bindings[index].name.clone();
        if let Some(construct) = self.ended_apart.get(&index).copied() {
            let fault = crate::semantic::BranchReleaseFault::UseAfter { name, construct };
            return SemanticErrorKind::BranchRelease(fault);
        }
        match self.uncopied_element(index) {
            Some(element) => SemanticErrorKind::ArrayCopy(Box::new(ArrayCopyError::UseAfterMove {
                name,
                element,
                in_turn_before: false,
            })),
            None => SemanticErrorKind::UseAfterMove { name },
        }
    }

    /// [`Analyzer::use_after_move`] of a value that a turn of a loop moves again.
    pub(in crate::semantic) fn moved_in_previous_iteration(
        &self,
        index: usize,
    ) -> SemanticErrorKind {
        let name = self.model.bindings[index].name.clone();
        match self.uncopied_element(index) {
            Some(element) => SemanticErrorKind::ArrayCopy(Box::new(ArrayCopyError::UseAfterMove {
                name,
                element,
                in_turn_before: true,
            })),
            None => SemanticErrorKind::MovedInPreviousIteration { name },
        }
    }

    /// For a binding of an array that can be copied, what its elements lack for it: nothing when
    /// they are copy types, and `meta copy` for a declared type that holds no resource. `None`
    /// for any other binding.
    fn uncopied_element(&self, index: usize) -> Option<Option<String>> {
        let array = self.binding_type_names.get(&index)?;
        let mut element = array.is_language_type("Array").then(|| array.arguments.first())??;
        while element.is_language_type("Array") {
            element = element.arguments.first()?;
        }
        if self.type_is_copy(element) {
            return Some(None);
        }
        let name = element.name.as_str();
        let declared = self.struct_types.contains_key(name)
            || self.enum_types.contains_key(name)
            || self.pack_types.contains_key(name);
        let plain = declared && !self.type_holds_resource(element);
        plain.then(|| Some(canonical_type_name(element)))
    }

    /// Rejects `meta copy` on a struct, enum or pack with a drop contract or
    /// with a field or payload that is not a copy type (E1146). Declarations
    /// are checked in source order so the first offender reported is
    /// deterministic.
    /// REQ-COPY-0009, REQ-COPY-0010: `meta copy` is accepted only when every field and payload is a
    /// copy type. REQ-COPY-0011: otherwise the declaration is rejected with `E1146`.
    /// REQ-COPY-0033: so is a declaration with a drop contract for one of its instances.
    pub(in crate::semantic) fn validate_copy_declarations(&self) -> Result<(), SemanticError> {
        for (declared, fields) in self.copy_declarations() {
            let (name, span) = (declared.name.as_str(), declared.span);
            if self.has_instance_with_drop_contract(&declared) {
                return Err(copy_error(name, "it has a drop contract".to_owned(), span));
            }
            for field in fields {
                let type_name = canonical_type_name(field.type_name);
                let reason = if field.view {
                    format!(
                        "field `{}` is a view of `{type_name}`, which is not a copy",
                        field.name
                    )
                } else if !self.type_is_copy(field.type_name) {
                    format!(
                        "field `{}` has type `{type_name}`, which is not a copy type",
                        field.name
                    )
                } else {
                    continue;
                };
                return Err(copy_error(name, reason, field.span));
            }
        }
        Ok(())
    }

    /// Whether a drop contract is performed for a type of the declaration `declared`, whatever its
    /// type arguments are: `meta copy` is written once and holds for every instance.
    /// REQ-COPY-0033
    fn has_instance_with_drop_contract(&self, declared: &TypeName) -> bool {
        self.performer(declared).is_some_and(|copied| {
            self.drop_contracts
                .keys()
                .any(|contract| contract.declaration() == copied.declaration())
        })
    }

    /// Every struct, enum and pack declared `meta copy` with its fields, in
    /// source order.
    fn copy_declarations(&self) -> Vec<(TypeName, Vec<CopyField<'_>>)> {
        let mut declarations: Vec<(TypeName, Vec<CopyField<'_>>)> = Vec::new();
        let declared = |name: &str, identity: Option<DeclarationId>, span| TypeName {
            resolved: identity,
            ..TypeName::unresolved(name, Vec::new(), None, span)
        };
        for definition in self.struct_types.values().filter(|definition| definition.is_copy()) {
            let fields = definition
                .fields
                .iter()
                .map(|field| CopyField {
                    name: field.name.clone(),
                    type_name: &field.ty,
                    span: field.span,
                    view: matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins),
                })
                .collect();
            declarations
                .push((declared(&definition.name, definition.identity, definition.span), fields));
        }
        for definition in self.enum_types.values().filter(|definition| definition.is_copy()) {
            let payloads = enum_copy_fields(definition);
            declarations
                .push((declared(&definition.name, definition.identity, definition.span), payloads));
        }
        for definition in self.pack_types.values().filter(|definition| definition.is_copy()) {
            let fields = definition
                .fields
                .iter()
                .map(|field| CopyField {
                    name: field.name.clone(),
                    type_name: &field.ty,
                    span: field.span,
                    view: false,
                })
                .collect();
            declarations
                .push((declared(&definition.name, definition.identity, definition.span), fields));
        }
        declarations.sort_by(|(one, _), (other, _)| {
            (one.span.start, &one.name).cmp(&(other.span.start, &other.name))
        });
        declarations
    }
}

/// Every payload of every variant of an enum, named `Variant.0` when
/// positional and `Variant.name` when named.
fn enum_copy_fields(definition: &EnumDef) -> Vec<CopyField<'_>> {
    let mut payloads = Vec::new();
    for variant in &definition.variants {
        match &variant.payload {
            EnumPayload::Unit => {}
            EnumPayload::Tuple(types) => {
                payloads.extend(types.iter().enumerate().map(|(index, ty)| CopyField {
                    name: format!("{}.{index}", variant.name),
                    type_name: ty,
                    span: ty.span,
                    view: false,
                }))
            }
            EnumPayload::Struct(fields) => payloads.extend(fields.iter().map(|field| CopyField {
                name: format!("{}.{}", variant.name, field.name),
                type_name: &field.ty,
                span: field.span,
                view: false,
            })),
        }
    }
    payloads
}

fn copy_error(declaration: &str, reason: String, span: SourceSpan) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidCopyType { declaration: declaration.to_owned(), reason },
        span,
    }
}
