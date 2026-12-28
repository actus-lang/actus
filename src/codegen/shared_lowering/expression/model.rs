use super::super::super::{
    BackendContractError, BackendExpressionProvider, BackendInstruction, BackendPassingMode,
    BackendSymbolBindings, BackendValueId, BackendValueType, SymbolIdentity,
};
use super::super::external_callees::ExternalCallee;
use super::super::parameter_metadata::CalleeParameters;
use super::parameter_state;
use crate::ast::{NodeId, VerbDecl};
use crate::semantic::BodyResolutions;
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
    /// The type of the value that the function returns.
    pub(super) return_type: Option<BackendValueType>,
    /// Whether the verb returns a value as its owner, not a view (`-> abs T`).
    pub(super) returns_owned_value: bool,
    pub(super) return_types: &'a BTreeMap<String, Option<BackendValueType>>,
    pub(super) return_nominal_types: &'a BTreeMap<String, Option<crate::ast::TypeName>>,
    pub(super) return_payload_types: &'a BTreeMap<String, [Option<BackendValueType>; 2]>,
    pub(super) parameter_modes: &'a BTreeMap<String, Vec<BackendPassingMode>>,
    pub(super) callee_parameters: &'a CalleeParameters,
    pub(super) performance_symbols: &'a BTreeMap<(String, String), SymbolIdentity>,
    pub(super) external_callees: &'a BTreeMap<String, ExternalCallee>,
    pub(super) bindings: Option<&'a BackendSymbolBindings>,
    /// The vtables and dynamic parameters of the program (REQ-CG-0012).
    pub(super) dispatch: &'a super::super::dynamic_dispatch::DynamicDispatch,
    /// The values that are `abs dynamic` role objects, with their role: the
    /// parameters that take one and the records built for one (REQ-CG-0012).
    dynamic_objects: BTreeMap<BackendValueId, String>,
    /// What the calls and the variants of this verb body name, as the analysis recorded it.
    /// REQ-CG-0096
    pub(super) resolutions: Option<&'a BodyResolutions>,
    /// The analyzer's exit lists of this verb body (ADR-0125).
    pub(super) exits: Option<&'a super::super::exits::VerbExits>,
    /// The values of the temporaries the exit lists release, by the span of
    /// the expression that produced them, until they are released.
    pub(super) temporaries: Vec<(crate::lexer::SourceSpan, BackendValueId)>,
    value_types: BTreeMap<BackendValueId, BackendValueType>,
    nominal_types: BTreeMap<BackendValueId, crate::ast::TypeName>,
    /// Integer values that only unsuffixed literals gave their type, such as
    /// the merge of a conditional whose branch values are all literals; they
    /// take the type of the other operand of an operation.
    pub(super) literal_typed: std::collections::BTreeSet<BackendValueId>,
    aggregate_places: std::collections::BTreeSet<BackendValueId>,
    heap_owned_aggregate_values: std::collections::BTreeSet<BackendValueId>,
    pub(super) enum_payload_types: BTreeMap<(BackendValueId, u32), BackendValueType>,
    next_value: u32,
    /// The blocks that the bodies of the verb own (REQ-CLEAN-0093).
    pub(super) observed_blocks: super::observed_blocks::ObservedBlocks,
}

impl<'a> SharedExpressionProvider<'a> {
    pub(in crate::codegen::shared_lowering) fn new(
        namespace: &'a str,
        verb: &VerbDecl,
        current_symbol: SymbolIdentity,
        return_type: Option<BackendValueType>,
        layouts: &'a impl super::super::super::BackendLayoutProvider,
        return_types: &'a BTreeMap<String, Option<BackendValueType>>,
        return_nominal_types: &'a BTreeMap<String, Option<crate::ast::TypeName>>,
        return_payload_types: &'a BTreeMap<String, [Option<BackendValueType>; 2]>,
        parameter_modes: &'a BTreeMap<String, Vec<BackendPassingMode>>,
        callee_parameters: &'a CalleeParameters,
        performance_symbols: &'a BTreeMap<(String, String), SymbolIdentity>,
        external_callees: &'a BTreeMap<String, ExternalCallee>,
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
            scope_spans: Vec::new(),
            verb_name: verb.name.clone(),
            return_type,
            returns_owned_value: verb
                .return_type
                .as_ref()
                .is_some_and(|ty| ty.access == crate::ast::ReturnAccess::Owned),
            return_types,
            return_nominal_types,
            return_payload_types,
            parameter_modes,
            callee_parameters,
            performance_symbols,
            external_callees,
            bindings,
            dispatch,
            dynamic_objects: parameter_state.dynamic_objects,
            resolutions: None,
            exits,
            value_types: parameter_state.value_types,
            nominal_types: parameter_state.nominal_types,
            literal_typed: std::collections::BTreeSet::new(),
            aggregate_places: std::collections::BTreeSet::new(),
            heap_owned_aggregate_values: parameter_state.heap_owned_parameters,
            enum_payload_types: parameter_state.enum_payload_types,
            next_value: parameter_state.next_value,
            observed_blocks: Default::default(),
        }
    }

    /// The provider of a body whose calls and variants name what `resolutions` holds.
    pub(in crate::codegen::shared_lowering) fn naming(
        self,
        resolutions: Option<&'a BodyResolutions>,
    ) -> Self {
        Self { resolutions, ..self }
    }

    /// The place of the payload slot that each argument of the constructor `node`, or each
    /// sub-pattern of the pattern `node`, stands for among the slots that its variant declares.
    /// REQ-CG-0056, REQ-CG-0057, REQ-CG-0096
    pub(in crate::codegen::shared_lowering) fn slots_of(
        &self,
        node: NodeId,
        span: crate::lexer::SourceSpan,
    ) -> Result<&'a [usize], BackendContractError> {
        self.resolutions.and_then(|resolutions| resolutions.slots_of(node)).ok_or_else(|| {
            let message = "internal compiler error: no record says the payload slots of a variant";
            super::super::errors::unsupported(span, message)
        })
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
        let ty = self.value_type(value).ok_or_else(|| {
            super::super::errors::unsupported(span, "aggregate assignment value has no layout")
        })?;
        // An enum is kept in the frame, whatever its size is.
        let (layout, frame) = match ty {
            BackendValueType::Aggregate { layout } => (layout, false),
            BackendValueType::Enum { layout } => (layout.layout, true),
            _ => {
                return Err(super::super::errors::unsupported(
                    span,
                    "aggregate assignment value has an invalid type",
                ));
            }
        };
        let copy = self.allocate_value(ty);
        super::state::copy_value_metadata(self, value, copy);
        instructions.push(BackendInstruction::AggregateCopy {
            result: copy,
            source: value,
            layout,
            frame,
            span,
        });
        if !frame {
            self.remember_heap_owned_aggregate(copy, layout);
        }
        Ok(copy)
    }
    /// What the verb does before its first statement.
    pub(in crate::codegen::shared_lowering) fn prologue(&mut self) -> Vec<BackendInstruction> {
        let mut prologue = self.take_observed_prologue();
        let loans = self.scalar_loan_parameters.iter().map(|(_, address, loaded, ty)| {
            BackendInstruction::ScalarLoanLoad {
                result: *loaded,
                address: *address,
                ty: *ty,
                span: crate::lexer::SourceSpan::new(0, 0),
            }
        });
        prologue.extend(loans);
        prologue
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
    /// How a payload of type `type_name` is stored, and what is read of it.
    pub(in crate::codegen::shared_lowering) fn payload_slot_types(
        &self,
        type_name: &crate::ast::TypeName,
    ) -> Option<(super::super::super::BackendValueType, super::super::super::BackendValueType)>
    {
        super::super::scalar_types::slot_types(self.layouts, type_name, false)
    }
    /// Remembers that `value` has the type `type_name`.
    /// REQ-CG-0049: a type whose name nothing has resolved is the builtin type of that name when
    /// the one list of the builtin names has it ([`crate::ast::TypeName::or_builtin_by_name`]).
    pub(in crate::codegen::shared_lowering) fn remember_nominal_type(
        &mut self,
        value: BackendValueId,
        type_name: crate::ast::TypeName,
    ) {
        self.nominal_types.insert(value, type_name.or_builtin_by_name());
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
