//! What a generic verb needs of the types that its type parameters are given: a participant that
//! the verb owns, or an instrument that it lends, is one that somebody can hand over, and `abs
//! Page` names one that is only observed.

use crate::ast::{Expr, HeldType, Role};
use crate::semantic::analyzer::Analyzer;
use crate::semantic::expression_types::NodeYield;

impl Analyzer {
    /// Records that the generic verb that is analysed takes `value`, which the analysis has
    /// judged, as an owner: it hands it on, binds it, stores it in a place that owns, drops it or
    /// returns it.
    /// REQ-OWN-0129
    pub(in crate::semantic) fn record_owned_value(&mut self, value: &Expr) {
        if let Some(NodeYield::Value(held)) = self.recorded(value.ungrouped().id()) {
            self.record_owned_type(held);
        }
    }

    /// Records that the generic verb that is analysed lends `value` with `ins`. A participant that
    /// was lent to the verb itself is one that its caller owns, whatever its type is.
    /// REQ-OWN-0129
    pub(in crate::semantic) fn record_lent_value(&mut self, value: &Expr) {
        let lent_on = matches!(value.ungrouped(), Expr::Identifier { name, .. }
        if self.declared_binding(name).is_some_and(|index| {
            self.model.bindings[index].role == Role::Ins
        }));
        if !lent_on {
            self.record_owned_value(value);
        }
    }

    /// Records that the generic verb that is analysed takes an owner of the type `held`, when that
    /// is one of its type parameters.
    /// REQ-OWN-0129
    pub(in crate::semantic) fn record_owned_type(&mut self, held: HeldType) {
        let identity = held.ty.declaration().identity();
        if let Some(verb) = &self.current_generic_owner
            && identity.is_type_parameter()
            && let Some(parameter) = identity.declared_name()
        {
            self.owned_parameters.insert((verb.clone(), parameter.to_owned()));
        }
    }
}
