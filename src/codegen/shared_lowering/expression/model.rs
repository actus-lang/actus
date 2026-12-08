use super::super::super::{
    BackendExpressionProvider, BackendInstruction, BackendPassingMode, BackendSymbolBindings,
    BackendValueId, BackendValueType, SymbolIdentity,
};
use super::parameter_state;
use crate::ast::VerbDecl;
use std::collections::BTreeMap;

pub(crate) struct SharedExpressionProvider<'a> {
    pub(super) namespace: &'a str,
    pub(in crate::codegen::shared_lowering) current_symbol: SymbolIdentity,
    pub(super) layouts: &'a dyn super::super::super::BackendLayoutProvider,
    pub(super) parameters: BTreeMap<String, BackendValueId>,
    pub(super) scalar_loan_parameters:
        Vec<(String, BackendValueId, BackendValueId, BackendValueType)>,
    aggregate_loan_parameters:
        BTreeMap<String, (BackendValueId, super::super::super::BackendLayout)>,
    pub(super) locals: Vec<BTreeMap<String, BackendValueId>>,
    /// The source span of each open lexical scope, innermost last.
    pub(super) scope_spans: Vec<crate::lexer::SourceSpan>,
    pub(super) verb_name: String,
    pub(super) return_types: &'a BTreeMap<String, Option<BackendValueType>>,
    pub(super) return_nominal_types: &'a BTreeMap<String, Option<crate::ast::TypeName>>,
    pub(super) return_payload_types: &'a BTreeMap<String, [Option<BackendValueType>; 2]>,
    pub(super) parameter_modes: &'a BTreeMap<String, Vec<BackendPassingMode>>,
    pub(super) parameter_types: &'a BTreeMap<String, Vec<BackendValueType>>,
    pub(super) performance_symbols: &'a BTreeMap<(String, String), SymbolIdentity>,
    pub(super) external_symbols: &'a BTreeMap<String, SymbolIdentity>,
    pub(super) bindings: Option<&'a BackendSymbolBindings>,
    /// The vtables and dynamic parameters of the program (REQ-CG-0012).
    pub(super) dispatch: &'a super::super::dynamic_dispatch::DynamicDispatch,
    /// The values that are `abs dynamic` role objects, with their role: the
    /// parameters that take one and the records built for one (REQ-CG-0012).
    dynamic_objects: BTreeMap<BackendValueId, String>,
    /// The analyzer's exit lists of this verb body (ADR-0125).
    pub(super) exits: Option<&'a super::super::exits::VerbExits>,
    /// The values of the temporaries the exit lists release, by the span of
    /// the expression that produced them, until they are released.
    pub(super) temporaries: Vec<(crate::lexer::SourceSpan, BackendValueId)>,
    /// The one-byte slot of each `abs` binding whose held fresh owner is released only when the
    /// branch that produced it ran: the branch sets it, the release tests and clears it
    /// (REQ-CLEAN-0082). The slots are made in the entry block, so every exit sees them.
    pub(super) held_flags: BTreeMap<usize, BackendValueId>,
    value_types: BTreeMap<BackendValueId, BackendValueType>,
    nominal_types: BTreeMap<BackendValueId, crate::ast::TypeName>,
    /// Integer values that only unsuffixed literals gave their type, such as
    /// the merge of a conditional whose branch values are all literals; they
    /// take the type of the other operand of an operation.
    pub(super) literal_typed: std::collections::BTreeSet<BackendValueId>,
    array_big_endian: BTreeMap<BackendValueId, bool>,
    aggregate_places: std::collections::BTreeSet<BackendValueId>,
    heap_owned_aggregate_values: std::collections::BTreeSet<BackendValueId>,
    pub(super) enum_payload_types: BTreeMap<(BackendValueId, u32), BackendValueType>,
    next_value: u32,
    pub(super) loop_depth: usize,
}

impl<'a> SharedExpressionProvider<'a> {
    pub(in crate::codegen::shared_lowering) fn new(
        namespace: &'a str,
        verb: &VerbDecl,
        current_symbol: SymbolIdentity,
        layouts: &'a impl super::super::super::BackendLayoutProvider,
        return_types: &'a BTreeMap<String, Option<BackendValueType>>,
        return_nominal_types: &'a BTreeMap<String, Option<crate::ast::TypeName>>,
        return_payload_types: &'a BTreeMap<String, [Option<BackendValueType>; 2]>,
        parameter_modes: &'a BTreeMap<String, Vec<BackendPassingMode>>,
        call_parameter_types: &'a BTreeMap<String, Vec<BackendValueType>>,
        performance_symbols: &'a BTreeMap<(String, String), SymbolIdentity>,
        external_symbols: &'a BTreeMap<String, SymbolIdentity>,
        bindings: Option<&'a BackendSymbolBindings>,
        dispatch: &'a super::super::dynamic_dispatch::DynamicDispatch,
        exits: Option<&'a super::super::exits::VerbExits>,
    ) -> Self {
        let parameter_state = parameter_state::initialize(verb, layouts);
        Self {
            namespace,
            current_symbol,
            layouts,
            parameters: parameter_state.parameters,
            scalar_loan_parameters: parameter_state.scalar_loan_parameters,
            aggregate_loan_parameters: parameter_state.aggregate_loan_parameters,
            locals: Vec::new(),
            temporaries: Vec::new(),
            held_flags: BTreeMap::new(),
            scope_spans: Vec::new(),
            verb_name: verb.name.clone(),
            return_types,
            return_nominal_types,
            return_payload_types,
            parameter_modes,
            parameter_types: call_parameter_types,
            performance_symbols,
            external_symbols,
            bindings,
            dispatch,
            dynamic_objects: parameter_state.dynamic_objects,
            exits,
            value_types: parameter_state.value_types,
            nominal_types: parameter_state.nominal_types,
            literal_typed: std::collections::BTreeSet::new(),
            array_big_endian: BTreeMap::new(),
            aggregate_places: std::collections::BTreeSet::new(),
            heap_owned_aggregate_values: std::collections::BTreeSet::new(),
            enum_payload_types: parameter_state.enum_payload_types,
            next_value: parameter_state.next_value,
            loop_depth: 0,
        }
    }
    /// The role of the `abs dynamic` object `value` is, if it is one.
    pub(in crate::codegen::shared_lowering) fn dynamic_object_role(
        &self,
        value: BackendValueId,
    ) -> Option<&str> {
        self.dynamic_objects.get(&value).map(String::as_str)
    }
    pub(in crate::codegen::shared_lowering) fn remember_dynamic_object(
        &mut self,
        value: BackendValueId,
        role: &str,
    ) {
        self.dynamic_objects.insert(value, role.to_owned());
    }
    pub(in crate::codegen::shared_lowering) fn allocate(&mut self) -> BackendValueId {
        let result = BackendValueId(self.next_value);
        self.next_value += 1;
        result
    }
    pub(in crate::codegen::shared_lowering) fn aggregate_loan_parameter(
        &self,
        name: &str,
    ) -> Option<(BackendValueId, super::super::super::BackendLayout)> {
        self.aggregate_loan_parameters.get(name).copied()
    }
    pub(in crate::codegen::shared_lowering) fn materialize_aggregate_assignment(
        &mut self,
        value: BackendValueId,
        span: crate::lexer::SourceSpan,
        instructions: &mut Vec<BackendInstruction>,
    ) -> Result<BackendValueId, super::super::super::BackendContractError> {
        if !self.is_aggregate_place(value) {
            return Ok(value);
        }
        let BackendValueType::Aggregate { layout } = self.value_type(value).ok_or_else(|| {
            super::super::errors::unsupported(span, "aggregate assignment value has no layout")
        })?
        else {
            return Err(super::super::errors::unsupported(
                span,
                "aggregate assignment value has an invalid type",
            ));
        };
        let copy = self.allocate_value(BackendValueType::Aggregate { layout });
        if let Some(type_name) = self.nominal_type(value).cloned() {
            self.remember_nominal_type(copy, type_name);
        }
        instructions.push(BackendInstruction::AggregateCopy {
            result: copy,
            source: value,
            layout,
            span,
        });
        self.remember_heap_owned_aggregate(copy, layout);
        Ok(copy)
    }
    pub(in crate::codegen::shared_lowering) fn scalar_loan_prologue(
        &self,
    ) -> Vec<BackendInstruction> {
        self.scalar_loan_parameters
            .iter()
            .map(|(_, address, loaded, ty)| BackendInstruction::ScalarLoanLoad {
                result: *loaded,
                address: *address,
                ty: *ty,
                span: crate::lexer::SourceSpan::new(0, 0),
            })
            .collect()
    }

    /// REQ-CLEAN-0082: the instructions of the entry block that make the cleared flag slot of
    /// each held fresh owner whose release depends on the branch that produced it.
    pub(in crate::codegen::shared_lowering) fn held_flag_slots(&self) -> Vec<BackendInstruction> {
        self.held_flags
            .values()
            .map(|flag| BackendInstruction::AggregateConstruct {
                result: *flag,
                layout: super::cleanup::HELD_FLAG_LAYOUT,
                fields: Vec::new(),
                span: crate::lexer::SourceSpan::new(0, 0),
            })
            .collect()
    }

    pub(in crate::codegen::shared_lowering) fn scalar_loan_writebacks(
        &self,
    ) -> Vec<BackendInstruction> {
        self.scalar_loan_parameters
            .iter()
            .filter_map(|(name, address, _, ty)| {
                self.binding_value(name).map(|value| BackendInstruction::ScalarLoanStore {
                    address: *address,
                    value,
                    ty: *ty,
                    span: crate::lexer::SourceSpan::new(0, 0),
                })
            })
            .collect()
    }
    pub(in crate::codegen::shared_lowering) fn binding_value(
        &self,
        name: &str,
    ) -> Option<BackendValueId> {
        self.locals
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
            .or_else(|| self.parameters.get(name).copied())
    }
    pub(in crate::codegen::shared_lowering) fn value_type(
        &self,
        value: BackendValueId,
    ) -> Option<BackendValueType> {
        self.value_types.get(&value).copied()
    }
    pub(in crate::codegen::shared_lowering) fn remember_value(
        &mut self,
        value: BackendValueId,
        ty: BackendValueType,
    ) {
        self.value_types.insert(value, ty);
    }
    pub(in crate::codegen::shared_lowering) fn nominal_type(
        &self,
        value: BackendValueId,
    ) -> Option<&crate::ast::TypeName> {
        self.nominal_types.get(&value)
    }
    pub(in crate::codegen::shared_lowering) fn enum_layout(
        &self,
        type_name: &crate::ast::TypeName,
    ) -> Option<super::super::super::BackendEnumLayout> {
        self.layouts.enum_layout_for(type_name)
    }
    pub(in crate::codegen::shared_lowering) fn enum_variant(
        &self,
        type_name: &crate::ast::TypeName,
        variant: &str,
    ) -> Option<(u32, bool)> {
        self.layouts.enum_variant(type_name, variant)
    }
    pub(in crate::codegen::shared_lowering) fn enum_variant_payload_fields(
        &self,
        type_name: &crate::ast::TypeName,
        variant: &str,
    ) -> Option<Vec<super::super::super::BackendEnumPayloadField>> {
        self.layouts.enum_variant_payload_fields(type_name, variant)
    }

    pub(in crate::codegen::shared_lowering) fn backend_value_type(
        &self,
        type_name: &crate::ast::TypeName,
    ) -> Option<super::super::super::BackendValueType> {
        super::super::scalar_types::backend_value_type(self.layouts, type_name)
    }
    pub(in crate::codegen::shared_lowering) fn enum_variant_for_layout(
        &self,
        layout: super::super::super::BackendEnumLayout,
        variant: &str,
    ) -> Option<(u32, bool)> {
        self.layouts.enum_variant_for_layout(layout, variant)
    }
    pub(in crate::codegen::shared_lowering) fn remember_nominal_type(
        &mut self,
        value: BackendValueId,
        type_name: crate::ast::TypeName,
    ) {
        let type_name = if type_name.resolved.is_none()
            && crate::ast::lookup_builtin_type(&type_name.name).is_some()
        {
            crate::ast::TypeName::builtin(
                type_name.name.clone(),
                type_name.arguments.clone(),
                type_name.reference_role.clone(),
                type_name.span,
            )
        } else {
            type_name
        };
        self.nominal_types.insert(value, type_name);
    }
    pub(in crate::codegen::shared_lowering) fn remember_array_endianness(
        &mut self,
        value: BackendValueId,
        big_endian: bool,
    ) {
        self.array_big_endian.insert(value, big_endian);
    }
    pub(in crate::codegen::shared_lowering) fn array_is_big_endian(
        &self,
        value: BackendValueId,
    ) -> bool {
        self.array_big_endian.get(&value).copied().unwrap_or(false)
    }
    pub(in crate::codegen::shared_lowering) fn remember_aggregate_place(
        &mut self,
        value: BackendValueId,
    ) {
        self.aggregate_places.insert(value);
    }
    pub(in crate::codegen::shared_lowering) fn is_aggregate_place(
        &self,
        value: BackendValueId,
    ) -> bool {
        self.aggregate_places.contains(&value)
    }
    pub(in crate::codegen::shared_lowering) fn remember_heap_owned_aggregate(
        &mut self,
        value: BackendValueId,
        layout: super::super::super::BackendLayout,
    ) {
        if layout.size >= crate::codegen::LARGE_AGGREGATE_THRESHOLD {
            self.heap_owned_aggregate_values.insert(value);
        }
    }
    /// Forgets that `value` owns a heap block, once the block was freed.
    pub(in crate::codegen::shared_lowering) fn forget_heap_owned_aggregate(
        &mut self,
        value: BackendValueId,
    ) {
        self.heap_owned_aggregate_values.remove(&value);
    }
    pub(in crate::codegen::shared_lowering) fn is_heap_owned_aggregate(
        &self,
        value: BackendValueId,
    ) -> bool {
        self.heap_owned_aggregate_values.contains(&value)
    }
    pub(in crate::codegen::shared_lowering) fn remember_enum_payload(
        &mut self,
        value: BackendValueId,
        discriminant: u32,
        ty: BackendValueType,
    ) {
        self.enum_payload_types.insert((value, discriminant), ty);
    }
}
