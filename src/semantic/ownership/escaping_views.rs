use std::collections::HashSet;

use crate::ast::{Argument, EnumPayload, Expr, Role, StructFieldRole, TypeName};

use crate::semantic::analyzer::{Analyzer, expression_span};
use crate::semantic::errors::SemanticError;
use crate::semantic::origins::OriginRoot;

impl Analyzer {
    /// Whether a value of this type can hold a view: it is a view itself (`abs T`), or a part of
    /// it, at any depth, is one (ADR-0046 2.3).
    /// REQ-VIEW-0103
    pub(in crate::semantic) fn type_holds_view(&self, type_name: &TypeName) -> bool {
        self.some_part(type_name, &mut HashSet::new(), &|part| {
            part.reference_role.is_some()
                || self.struct_types.get(&part.name).is_some_and(|definition| {
                    definition.fields.iter().any(|field| is_view_field(&field.role))
                })
        })
    }

    /// Whether the release of a value of this type runs a drop contract that can reach a view.
    /// REQ-VIEW-0105
    pub(in crate::semantic) fn release_acts(&self, type_name: &TypeName) -> bool {
        let contracts = self.drop_types.iter().map(|name| name.split('[').next().unwrap_or(name));
        let contracts = contracts.collect::<HashSet<_>>();
        self.some_part(type_name, &mut HashSet::new(), &|part| {
            contracts.contains(part.name.as_str()) && self.type_holds_view(part)
        })
    }

    /// Whether `found` holds for `type_name` or for a part that a value of it owns, at any depth.
    /// The parts of a declaration are searched once.
    fn some_part<'a>(
        &'a self,
        type_name: &'a TypeName,
        searched: &mut HashSet<&'a str>,
        found: &dyn Fn(&TypeName) -> bool,
    ) -> bool {
        if found(type_name) {
            return true;
        }
        let mut parts = type_name.arguments.iter().collect::<Vec<_>>();
        if let Some((name, definition)) = self.struct_types.get_key_value(&type_name.name)
            && searched.insert(name)
        {
            let owned = definition.fields.iter().filter(|field| !is_view_field(&field.role));
            parts.extend(owned.map(|field| &field.ty));
        }
        if let Some((name, definition)) = self.enum_types.get_key_value(&type_name.name)
            && searched.insert(name)
        {
            for variant in &definition.variants {
                match &variant.payload {
                    EnumPayload::Unit => {}
                    EnumPayload::Tuple(types) => parts.extend(types),
                    EnumPayload::Struct(fields) => {
                        parts.extend(fields.iter().map(|field| &field.ty))
                    }
                }
            }
        }
        parts.into_iter().any(|part| self.some_part(part, searched, found))
    }

    /// Freezes the sources of a call whose result can hold a view of them
    /// (ADR-0046 2.3). A callee may return an aggregate that holds a view of
    /// any of its `abs` parameters, and the caller does not track which one,
    /// so every non-scalar argument passed to an `abs` parameter is borrowed
    /// exactly as `Holder { view: source }` would borrow it: frozen until the
    /// end of the block that receives the result, with the same diagnostics
    /// for a later drop, move or mutation. A result that cannot hold a view,
    /// or a `-> abs` result (tracked by its origin), borrows nothing.
    /// REQ-VIEW-0020, REQ-VIEW-0021: a result that can hold a view freezes every non-scalar `abs`
    /// argument. REQ-VIEW-0022: a chained call freezes the holder it reads from.
    pub(in crate::semantic) fn register_call_result_views(
        &mut self,
        arguments: &[Argument],
        parameter_indices: &[usize],
        signature: &crate::semantic::calls::VerbSignature,
    ) -> Result<(), SemanticError> {
        let holds_view = signature.return_access != Some(crate::ast::ReturnAccess::Abs)
            && signature.return_type_name.as_ref().is_some_and(|ty| self.type_holds_view(ty));
        if !holds_view {
            return Ok(());
        }
        for (argument, parameter_index) in arguments.iter().zip(parameter_indices) {
            let scalar = self
                .expression_type_name(&argument.expression)
                .is_some_and(|name| self.names_value_type(&name));
            if signature.params[*parameter_index].1 == Role::Abs && !scalar {
                self.register_view_borrow(
                    &argument.expression,
                    expression_span(&argument.expression),
                )?;
            }
        }
        Ok(())
    }

    /// A returned value may hold only views of what the caller keeps: the verb's own `abs`
    /// parameters, and what an `ins` participant holds (ADR-0021, ADR-0046 2.3). A view of a
    /// participant of the verb, of a value that nothing holds, or of what a participant that was
    /// handed over holds, would dangle after the verb returns, so it is rejected at the
    /// expression.
    /// REQ-VIEW-0013, REQ-VIEW-0033: a view of a local cannot be returned. REQ-DIAG-0001: the
    /// error names the field, the origin and its scope.
    pub(in crate::semantic) fn reject_escaping_views(
        &self,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let escaping = self.views_in(expression).roots().find_map(|root| match root {
            OriginRoot::Parameter(_) => None,
            OriginRoot::Handed(index) if self.model.bindings[index].role == Role::Ins => None,
            OriginRoot::Binding(index) | OriginRoot::Handed(index) => Some(Some(index)),
            OriginRoot::Temporary(_) => Some(None),
        });
        let Some(origin) = escaping else { return Ok(()) };
        Err(self.escaping_field_view(expression, origin, expression_span(expression)))
    }

    /// REQ-VIEW-0104: what is stored in a place of the `ins` participant `lent` goes back to the
    /// caller with it, so it holds no view of a participant of the action: neither of one that
    /// the action observes nor of one that it owns, and of no value that nothing holds.
    fn reject_views_left_in(&self, lent: usize, value: &Expr) -> Result<(), SemanticError> {
        let Some(root) = self.views_in(value).roots().next() else { return Ok(()) };
        let origin = match root {
            OriginRoot::Parameter(index)
            | OriginRoot::Binding(index)
            | OriginRoot::Handed(index) => Some(index),
            OriginRoot::Temporary(_) => None,
        };
        let lent = self.model.bindings[lent].name.clone();
        Err(self.view_left_in(lent, value, origin))
    }

    /// Records what `value`, which the binding `index` is declared with or assigned, carries into
    /// it: its arena and its views.
    pub(in crate::semantic) fn record_binding_provenance(
        &mut self,
        index: usize,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        self.record_binding_arena_provenance(index, value);
        if self.model.bindings[index].role == Role::Ins {
            return self.reject_views_left_in(index, value);
        }
        let origin = self.views_in(value);
        self.hold_views_in_binding(index, &origin, value)?;
        self.binding_held_views.insert(index, origin);
        Ok(())
    }

    /// Records the views that `value`, which is stored in a place of the binding that `target`
    /// starts from, adds to it.
    pub(in crate::semantic) fn record_place_views(
        &mut self,
        target: &Expr,
        value: &Expr,
    ) -> Result<(), SemanticError> {
        let Some(index) = self.root_binding_index(target) else { return Ok(()) };
        if self.model.bindings[index].role == Role::Ins {
            return self.reject_views_left_in(index, value);
        }
        let origin = self.views_in(value);
        self.hold_views_in_binding(index, &origin, value)?;
        let held = self.binding_held_views.remove(&index).unwrap_or_default();
        self.binding_held_views.insert(index, held.with(origin));
        Ok(())
    }
}

/// Whether a struct field of this role holds a view.
fn is_view_field(role: &StructFieldRole) -> bool {
    matches!(role, StructFieldRole::Abs | StructFieldRole::Ins)
}
