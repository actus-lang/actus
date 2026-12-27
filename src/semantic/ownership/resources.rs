use std::collections::BTreeSet;

use crate::ast::{
    EnumPayload, EnumVariant, Expr, HeldType, Role, StructFieldRole, TypeId, TypeName,
    names_scalar_type,
};

use crate::semantic::TypeSubstitution;
use crate::semantic::analyzer::Analyzer;
use crate::semantic::state::OwnershipState;

/// The types a search has entered. A type that is met again adds nothing: what it holds was
/// searched, or is being searched, so a declaration that holds a view of itself ends the search.
type Searched = BTreeSet<TypeName>;

impl Analyzer {
    /// Whether a value of this type owns a cleanup obligation (ADR-0059): a
    /// buffer, an arena, a box (REQ-STD-0018), a type with a drop contract, or an array, struct,
    /// enum, or generic instance that contains one. A view (`abs` or `ins`
    /// reference) never owns. Plain data aggregates are not resources.
    ///
    /// The search walks what a value of the type holds: the fields and payloads of a declared
    /// type, and the arguments of a type of the language, which hold its elements. An argument that no
    /// field of a declared type has the type of is held by nobody. The walk ends, since a type
    /// that holds itself is `E1044`.
    /// REQ-CLEAN-0103
    pub(in crate::semantic) fn type_holds_resource(&self, type_name: &TypeName) -> bool {
        self.type_holds_resource_within(type_name, &mut Searched::new())
    }

    /// Whether a drop contract is performed for the type `type_name`, so that the release of its
    /// value acts. A contract is one of an instance: `perform Drop for Row[Int]` says nothing of a
    /// `Row[Bool]`. In a generic verb a type parameter is judged for the worst case, an argument
    /// that the contract is performed for.
    /// REQ-CLEAN-0102
    pub(in crate::semantic) fn has_drop_contract(&self, type_name: &TypeName) -> bool {
        if self.drop_contracts.is_empty() || type_name.reference_role.is_some() {
            return false;
        }
        let Some(asked) = self.compared_type(type_name) else { return false };
        self.drop_contracts.keys().any(|contract| self.may_be_instance(asked.ty, *contract))
    }

    /// Whether `asked` is the type `instance`, or may be it where the type parameters in its
    /// arguments are given their types.
    fn may_be_instance(&self, asked: TypeId, instance: TypeId) -> bool {
        let may_hold = |(asked, held): (&HeldType, &HeldType)| match asked
            .ty
            .declaration()
            .identity()
            .is_type_parameter()
        {
            true => !self.is_numeric_parameter_type(*asked) || self.is_scalar_type(*held),
            false => asked.holding == held.holding && self.may_be_instance(asked.ty, held.ty),
        };
        asked.declaration() == instance.declaration()
            && asked.arguments().len() == instance.arguments().len()
            && asked.arguments().iter().zip(instance.arguments()).all(may_hold)
    }

    /// Whether the named type is a scalar (ADR-0126): `Int`, `Bool`, `Usize`,
    /// a fixed-width integer or a float, or a type parameter that only a number can be given for. A
    /// scalar has no ownership state.
    /// REQ-COPY-0032
    pub(in crate::semantic) fn type_is_scalar(&self, type_name: &TypeName) -> bool {
        names_scalar_type(&type_name.name) || self.is_numeric_parameter(&type_name.name)
    }

    /// Whether the binding at `index` holds a scalar, which is copied by every
    /// read and never moves (ADR-0126).
    /// REQ-COPY-0017, REQ-COPY-0018: a scalar has no ownership state, so no read of it moves it.
    pub(in crate::semantic) fn binding_is_scalar(&self, index: usize) -> bool {
        let type_name = self.binding_type_names.get(&index);
        type_name.is_some_and(|type_name| self.type_is_scalar(type_name))
    }

    /// Whether a value of this type moves out of its source when it is stored
    /// or passed to an owner (ADR-0124): every struct, enum, pack and array,
    /// and a resource. A scalar is not moved here, and a type parameter is
    /// judged for the worst case, a resource (ADR-0126).
    /// REQ-OWN-0035, REQ-OWN-0037: an aggregate, a resource and a type parameter move out of their
    /// source when stored or passed.
    /// REQ-COPY-0008: whatever the spelling of its name.
    /// REQ-CG-0057: only the instance of a generic verb has a participant of the type `Void`, and
    /// it moves as the value of the type parameter does in the verb as it is written.
    pub(in crate::semantic) fn type_moves_on_store(&self, type_name: &TypeName) -> bool {
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins)) {
            return false;
        }
        let name = type_name.name.as_str();
        name == "Array"
            || type_name.holds_nothing()
            || self.is_participant_parameter(name)
            || self.struct_types.contains_key(name)
            || self.enum_types.contains_key(name)
            || self.pack_types.contains_key(name)
            || self.type_holds_resource(type_name)
    }

    /// Whether an argument or stored value moves out of its source, judged by
    /// the declared type it is received as or, for a binding, by its own type. A part that only
    /// observes is asked for as well, whatever it is received as: its participant stays with
    /// another owner, and the move rejects it.
    /// REQ-OWN-0029, REQ-COPY-0008: a struct, enum or pack that is stored or passed moves its
    /// source and is never duplicated implicitly. REQ-OWN-0135
    pub(in crate::semantic) fn argument_moves_source(
        &self,
        expression: &Expr,
        declared: &TypeName,
    ) -> bool {
        if self.type_moves_on_store(declared) || self.is_observed_part(expression) {
            return true;
        }
        let Expr::Identifier { name, span, .. } = expression else { return false };
        self.binding(name, *span)
            .ok()
            .and_then(|index| self.binding_type_names.get(&index))
            .is_some_and(|type_name| self.type_moves_on_store(type_name))
    }

    /// REQ-VIEW-0098: whether a value of this type owns a resource that its own owner must release,
    /// judged by the role of every field. An `abs` field observes a participant that another
    /// owner keeps, so a struct whose fields are all `abs`, or hold no resource, owns nothing to
    /// release; type arguments count only where a field or payload that is not a view holds them.
    pub(in crate::semantic) fn type_owns_released_resource(&self, type_name: &TypeName) -> bool {
        self.type_owns_released_resource_within(type_name, &mut Searched::new())
    }

    /// Whether the binding `index` holds a part of a type that `holds` accepts, now that some of
    /// its parts may have left. A part that is a view holds nothing.
    /// REQ-OWN-0100
    pub(in crate::semantic) fn binding_still_holds(
        &self,
        index: usize,
        holds: &dyn Fn(&TypeName) -> bool,
    ) -> bool {
        let Some(type_name) = self.binding_type_names.get(&index) else { return false };
        match &self.model.bindings[index].ownership {
            OwnershipState::Active => holds(type_name),
            OwnershipState::PartiallyMoved { fields } => {
                let moved = fields.iter().map(String::as_str).collect::<Vec<_>>();
                self.holds_without(type_name, &moved, holds)
            }
            OwnershipState::Moved | OwnershipState::Dropped => false,
        }
    }

    /// [`Analyzer::binding_still_holds`] for a value of `type_name` without the parts at the
    /// paths `moved`.
    fn holds_without(
        &self,
        type_name: &TypeName,
        moved: &[&str],
        holds: &dyn Fn(&TypeName) -> bool,
    ) -> bool {
        let definition = self.struct_types.get(&type_name.name).filter(|_| !moved.is_empty());
        let Some(definition) = definition else { return holds(type_name) };
        let (name, parameters) = (&type_name.name, &definition.generic_parameters);
        let Ok(types) =
            TypeSubstitution::for_type(name, parameters, &type_name.arguments, type_name.span)
        else {
            return holds(type_name);
        };
        definition.fields.iter().any(|field| {
            let below = moved.iter().filter_map(|path| path.strip_prefix(field.name.as_str()));
            let below = below.filter(|rest| rest.is_empty() || rest.starts_with('.'));
            let below = below.map(|rest| rest.trim_start_matches('.')).collect::<Vec<_>>();
            !matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins)
                && !below.contains(&"")
                && self.holds_without(&types.apply(&field.ty), &below, holds)
        })
    }

    fn type_owns_released_resource_within(
        &self,
        type_name: &TypeName,
        searched: &mut Searched,
    ) -> bool {
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
            || !searched.insert(type_name.clone())
        {
            return false;
        }
        let name = type_name.name.as_str();
        if matches!(name, "Buffer" | "Arena")
            || type_name.boxed_contents().is_some()
            || self.has_drop_contract(type_name)
            || self.is_participant_parameter(name)
        {
            return true;
        }
        let (parameters, owned_types): (_, Vec<&TypeName>) =
            if let Some(definition) = self.struct_types.get(name) {
                let owned = definition.fields.iter().filter(|field| {
                    !matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins)
                });
                (&definition.generic_parameters, owned.map(|field| &field.ty).collect())
            } else if let Some(definition) = self.enum_types.get(name) {
                (&definition.generic_parameters, enum_payload_types(&definition.variants))
            } else {
                return type_name
                    .arguments
                    .iter()
                    .any(|argument| self.type_owns_released_resource_within(argument, searched));
            };
        let Ok(substitution) =
            TypeSubstitution::for_type(name, parameters, &type_name.arguments, type_name.span)
        else {
            return self.type_holds_resource(type_name);
        };
        owned_types.into_iter().any(|owned| {
            self.type_owns_released_resource_within(&substitution.apply(owned), searched)
        })
    }

    fn type_holds_resource_within(&self, type_name: &TypeName, searched: &mut Searched) -> bool {
        // A type named through an import alias (`path::Path`) is the declaration
        // it names, so a resource is recognised however it is spelled: a value
        // of it moves when it is stored or passed to an owner, and the callee
        // that receives it releases it (ADR-0125).
        if matches!(type_name.reference_role, Some(Role::Abs | Role::Ins))
            || !searched.insert(type_name.clone())
        {
            return false;
        }
        let name = type_name.name.as_str();
        if matches!(name, "Buffer" | "Arena")
            || type_name.boxed_contents().is_some()
            || self.has_drop_contract(type_name)
        {
            return true;
        }
        let (parameters, held): (_, Vec<&TypeName>) =
            if let Some(definition) = self.struct_types.get(name) {
                let fields = definition.fields.iter().map(|field| &field.ty);
                (&definition.generic_parameters, fields.collect())
            } else if let Some(definition) = self.enum_types.get(name) {
                (&definition.generic_parameters, enum_payload_types(&definition.variants))
            } else {
                return type_name
                    .arguments
                    .iter()
                    .any(|argument| self.type_holds_resource_within(argument, searched));
            };
        // A field is read with the type's own arguments in place of its parameters, so a
        // parameter is never taken for a type of the program that has its name.
        let substitution =
            TypeSubstitution::for_type(name, parameters, &type_name.arguments, type_name.span);
        held.into_iter().any(|held| {
            let held = substitution.as_ref().map_or_else(|_| held.clone(), |read| read.apply(held));
            self.type_holds_resource_within(&held, searched)
        })
    }
}

/// The types every payload of the variants holds.
pub(in crate::semantic) fn enum_payload_types(variants: &[EnumVariant]) -> Vec<&TypeName> {
    variants
        .iter()
        .flat_map(|variant| match &variant.payload {
            EnumPayload::Unit => Vec::new(),
            EnumPayload::Tuple(types) => types.iter().collect(),
            EnumPayload::Struct(fields) => fields.iter().map(|field| &field.ty).collect(),
        })
        .collect()
}
