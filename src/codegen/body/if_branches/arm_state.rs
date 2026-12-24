//! The state that the branches of an `if` value leave behind
//! (ADR-0133, REQ-CG-0010, bug #146).
//!
//! A name of a body is bound to a value of the backend contract, so a branch
//! that assigns a participant declared outside it, or adds to or lends a
//! scalar, binds the name to a new value inside that branch only. The
//! merge block of the `if` value takes one parameter for each such name and
//! every arm hands it the value it left, which makes the state after the
//! conditional the state of the branch that was taken, as it is after an `if`
//! statement.

use crate::ast::{Block, IfBranch};
use crate::codegen::BackendValueType;
use crate::codegen::body::loops::CarriedBinding;
use crate::codegen::body::loops::carried::{
    collect_assignment_names, collect_else_assignment_names, collect_else_ins_argument_names,
    collect_ins_argument_names,
};
use crate::codegen::body::{
    BackendBlockParameter, BackendEdgeArgument, BackendExpressionProvider, BackendValueId,
    BodyLowering,
};
use crate::lexer::SourceSpan;

/// The values of the carried names at the end of an arm, in the order of the
/// carried bindings.
pub(super) type ArmState = Vec<BackendValueId>;

impl<P: BackendExpressionProvider> BodyLowering<'_, P> {
    /// The participants declared outside the `if` that one of its branches
    /// assigns, and the scalars and boxes that one lends as `ins`, in name
    /// order. The branches of an `else if` chain are all searched, and what is
    /// written inside a branch at any depth. The rule is one for an `if`
    /// statement and an `if` value, inside a loop and outside: a name that no
    /// branch writes keeps the value that it has before the `if`, so a
    /// conditional around this one, which carries what its own arms write,
    /// never misses a name that this one binds anew (GitHub issue #302).
    /// REQ-CG-0010, BUG-0276, BUG-0147: these are the names the merge block carries.
    pub(super) fn if_carried(
        &self,
        then_branch: &Block,
        else_branch: Option<&IfBranch>,
    ) -> Vec<CarriedBinding> {
        let mut names = Vec::new();
        collect_assignment_names(then_branch, &mut names);
        collect_else_assignment_names(else_branch, &mut names);
        let mut lent = Vec::new();
        collect_ins_argument_names(then_branch, &mut lent);
        collect_else_ins_argument_names(else_branch, &mut lent);
        names.extend(self.scalar_names(lent));
        self.carried_bindings(names)
    }

    /// The bindings of `names` that are declared outside the branches, in name
    /// order, with the values they have before the branches.
    /// REQ-CG-0010
    pub(in crate::codegen::body) fn carried_bindings(
        &self,
        mut names: Vec<String>,
    ) -> Vec<CarriedBinding> {
        names.sort();
        names.dedup();
        names
            .into_iter()
            .filter_map(|name| {
                let value = self.provider.binding_value(&name)?;
                let ty = self.provider.value_type(value)?;
                Some(CarriedBinding {
                    name,
                    value,
                    ty,
                    nominal_type: self.provider.nominal_type(value),
                    owns_heap_block: self.provider.owns_heap_block(value),
                })
            })
            .collect()
    }

    /// The names of `names` that are bound to one word: a scalar or a box. A
    /// word that a verb borrows with `ins` is bound to a new value after the
    /// call, which the statement that merges its branches has to carry; any
    /// other participant keeps the value it has.
    /// REQ-CG-0010, REQ-STD-0020
    pub(in crate::codegen::body) fn scalar_names(&self, names: Vec<String>) -> Vec<String> {
        names
            .into_iter()
            .filter(|name| {
                self.provider.binding_value(name).is_some_and(|value| self.is_one_word(value))
            })
            .collect()
    }

    /// Whether `value` is a scalar, or a box, which is the address of its
    /// block: a binding of one holds the word itself.
    pub(super) fn is_one_word(&self, value: BackendValueId) -> bool {
        let boxed = || {
            let type_name = self.provider.nominal_type(value);
            type_name.is_some_and(|type_name| type_name.boxed_contents().is_some())
        };
        self.provider.value_type(value).is_some_and(is_scalar_type) || boxed()
    }

    /// The current values of the `carried` names.
    fn carried_values(&self, carried: &[CarriedBinding]) -> ArmState {
        carried
            .iter()
            .map(|binding| self.provider.binding_value(&binding.name).unwrap_or(binding.value))
            .collect()
    }

    /// Binds every carried name to `values`.
    fn rebind_carried(&mut self, carried: &[CarriedBinding], values: &[BackendValueId]) {
        for (binding, value) in carried.iter().zip(values) {
            self.provider.set_binding_value(&binding.name, *value);
        }
    }

    /// Runs `lower` for one arm of an `if` value and returns what it lowered
    /// with the state it left the carried names in. The names are bound to
    /// their values at the start of the arm again afterwards, so that the next
    /// arm starts from the state before the conditional.
    /// REQ-CG-0010
    pub(super) fn lower_arm_with_state<T>(
        &mut self,
        carried: &[CarriedBinding],
        lower: impl FnOnce(&mut Self) -> Result<T, crate::codegen::body::BackendContractError>,
    ) -> Result<(T, ArmState), crate::codegen::body::BackendContractError> {
        let entry = self.carried_values(carried);
        let lowered = lower(self);
        let state = self.carried_values(carried);
        self.rebind_carried(carried, &entry);
        Ok((lowered?, state))
    }

    /// Gives the merge block one parameter for each carried name and binds the
    /// name to it, so that the statements after the `if` value see the state
    /// the taken arm left.
    /// REQ-CG-0010
    pub(super) fn merge_state_parameters(
        &mut self,
        carried: &[CarriedBinding],
        span: SourceSpan,
    ) -> Vec<BackendBlockParameter> {
        carried
            .iter()
            .map(|binding| {
                let value = self.provider.allocate_value(binding.ty);
                self.bind_carried_value(binding, value);
                BackendBlockParameter { value, ty: binding.ty, span }
            })
            .collect()
    }
}

/// The edge arguments that hand the state of an arm to the merge block.
/// REQ-CG-0010
pub(super) fn state_arguments(
    carried: &[CarriedBinding],
    state: &[BackendValueId],
    span: SourceSpan,
) -> Vec<BackendEdgeArgument> {
    carried
        .iter()
        .zip(state)
        .map(|(binding, value)| BackendEdgeArgument { value: *value, ty: binding.ty, span })
        .collect()
}

fn is_scalar_type(ty: BackendValueType) -> bool {
    matches!(
        ty,
        BackendValueType::Bool | BackendValueType::Integer { .. } | BackendValueType::Float { .. }
    )
}
