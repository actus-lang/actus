//! REQ-VIEW-0116: what the type of a view tells. A verb of Actus hands out a view of a value of
//! that type, which a participant of the call owns or observes. A C function can hand out a view
//! of the bytes of any participant, and so can the verb that calls it.

use std::collections::HashSet;

use crate::ast::{EnumPayload, GenericParam, ReturnAccess, ReturnType, TypeName};

use crate::semantic::analyzer::Analyzer;
use crate::semantic::calls::VerbSignature;
use crate::semantic::errors::SemanticError;
use crate::semantic::origins::Origin;
use crate::semantic::program_facts::ForeignViewCheck;

use super::escaping_views::names_any;

impl Analyzer {
    /// Whether a view that a call of `signature` gives may be one of any place of what the call
    /// observes, because no participant has a part of its type.
    /// REQ-VIEW-0116
    pub(in crate::semantic) fn gives_any_place(&self, signature: &VerbSignature) -> bool {
        let Some(returned) = signature.return_type_name.as_ref() else { return false };
        let viewed = match signature.return_access {
            Some(ReturnAccess::Abs) => vec![returned.name.clone()],
            _ => self.viewed_and_owned(returned).0.into_iter().map(|view| view.name).collect(),
        };
        let parts = self.names_in(signature.params.iter().map(|(_, _, ty)| ty).collect());
        let known = |name: &str| parts.contains(name) || self.is_participant_parameter(name);
        !parts.iter().any(|part| self.is_participant_parameter(part))
            && !viewed.iter().all(|view| known(view))
    }

    /// Notes that `error` is one when a call that gives a view of `origin` gives a foreign one,
    /// which is known when every unit of the program was analysed.
    /// REQ-VIEW-0116
    pub(super) fn reject_if_foreign(&self, origin: &Origin, error: SemanticError) {
        if origin.calls().is_empty() {
            return;
        }
        let body = self.current_body().expect("a view that is kept stands in a body");
        let check = ForeignViewCheck { calls: origin.calls().clone(), error };
        self.foreign_view_checks.borrow_mut().push((body, check));
    }

    /// Whether a value of the type `returned`, which a verb with the type parameters `generic`
    /// gives, may be a view or hold one.
    /// REQ-VIEW-0116
    pub(in crate::semantic) fn may_give_view(
        &self,
        returned: Option<&ReturnType>,
        generic: &[GenericParam],
    ) -> bool {
        let is_parameter = |name: &str| generic.iter().any(|parameter| parameter.name == name);
        returned.is_some_and(|returned| {
            returned.access == ReturnAccess::Abs
                || self.type_holds_view(&returned.ty)
                || names_any(&returned.ty, &is_parameter)
        })
    }

    /// The names of `types`, of their arguments and of every part that a value of one of them
    /// owns or observes, at any depth.
    fn names_in(&self, types: Vec<&TypeName>) -> HashSet<String> {
        let mut names = HashSet::new();
        let mut open = types;
        while let Some(type_name) = open.pop() {
            open.extend(&type_name.arguments);
            if !names.insert(type_name.name.clone()) {
                continue;
            }
            if let Some(definition) = self.struct_types.get(&type_name.name) {
                open.extend(definition.fields.iter().map(|field| &field.ty));
            }
            let variants = self.enum_types.get(&type_name.name).map(|found| &found.variants);
            for variant in variants.into_iter().flatten() {
                match &variant.payload {
                    EnumPayload::Unit => {}
                    EnumPayload::Tuple(types) => open.extend(types),
                    EnumPayload::Struct(fields) => {
                        open.extend(fields.iter().map(|field| &field.ty))
                    }
                }
            }
        }
        names
    }
}
