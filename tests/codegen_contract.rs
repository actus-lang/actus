use actus::ast::{
    Block, DispatchMode, NodeIds, Param, ReturnAccess, ReturnType, Role, TypeName, VerbDecl,
};
use actus::codegen::{
    BackendAggregateFragment, BackendAggregateLocation, BackendBlock, BackendBlockId,
    BackendBlockParameter, BackendContractError, BackendDirectAggregateAbi, BackendEdgeArgument,
    BackendEnumLayout, BackendExternal, BackendFunction, BackendInstruction, BackendLayout,
    BackendLayoutProvider, BackendModule, BackendParameter, BackendPassingMode, BackendReturn,
    BackendReturnMode, BackendTargetContext, BackendUnsupportedOperation, BackendValueId,
    BackendValueType, RuntimeCheckReporting, SymbolIdentity, SymbolKind, lower_scalar_program,
    lower_verb_signature, runtime_check, validate_edge_arguments,
};
use actus::lexer::{SourceSpan, scan};
use actus::parser::parse;

fn verb_symbol() -> SymbolIdentity {
    SymbolIdentity::new("test", SymbolKind::Verb, "run").expect("valid verb symbol")
}

struct TestLayouts;

impl BackendLayoutProvider for TestLayouts {
    fn layout_for(&self, type_name: &TypeName) -> Option<actus::codegen::BackendLayout> {
        (!type_name.name.is_empty())
            .then_some(actus::codegen::BackendLayout { size: 16, alignment: 8 })
    }
}

fn type_name(name: &str, role: Option<Role>) -> TypeName {
    TypeName::unresolved(name, Vec::new(), role, SourceSpan::new(0, name.len()))
}

fn verb_with_signature() -> VerbDecl {
    let mut node_ids = NodeIds::default();
    VerbDecl {
        is_open: false,
        doc: None,
        contract: None,
        metadata: Vec::new(),
        name: "process".to_owned(),
        generic_parameters: Vec::new(),
        instance: None,
        params: vec![
            Param {
                role: Role::Abs,
                name: "view".to_owned(),
                dispatch: DispatchMode::Static,
                ty: type_name("Region", Some(Role::Abs)),
                span: SourceSpan::new(0, 5),
            },
            Param {
                role: Role::Ins,
                name: "loan".to_owned(),
                dispatch: DispatchMode::Static,
                ty: type_name("Region", Some(Role::Ins)),
                span: SourceSpan::new(6, 10),
            },
            Param {
                role: Role::Dat,
                name: "resource".to_owned(),
                dispatch: DispatchMode::Static,
                ty: type_name("Region", Some(Role::Dat)),
                span: SourceSpan::new(11, 19),
            },
            Param {
                role: Role::Erg,
                name: "value".to_owned(),
                dispatch: DispatchMode::Static,
                ty: type_name("u32", Some(Role::Erg)),
                span: SourceSpan::new(20, 25),
            },
        ],
        return_type: Some(ReturnType {
            access: ReturnAccess::Owned,
            ty: type_name("Result", None),
            span: SourceSpan::new(26, 32),
        }),
        body: Block { statements: Vec::new(), span: SourceSpan::new(0, 32), id: node_ids.fresh() },
        span: SourceSpan::new(0, 32),
        identity: None,
        node_ids,
    }
}

fn unit_function(parameters: Vec<BackendParameter>, blocks: Vec<BackendBlock>) -> BackendFunction {
    BackendFunction {
        symbol: verb_symbol(),
        hosted_entry_return: false,
        parameters,
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Unit,
            passing: BackendReturnMode::Direct,
        },
        entry: BackendBlockId(0),
        blocks,
    }
}

#[test]
fn reports_unsupported_operations_with_target_context() {
    let error = BackendContractError::Unsupported(BackendUnsupportedOperation::new(
        "aggregate-return",
        SourceSpan::new(12, 20),
        BackendTargetContext {
            backend: "llvm".to_owned(),
            target: "thumbv7em-none-eabihf".to_owned(),
        },
        "aggregate return lowering is not implemented",
    ));
    let rendered = error.to_string();
    assert!(rendered.contains("aggregate-return"));
    assert!(rendered.contains("thumbv7em-none-eabihf"));
    assert!(rendered.contains("12"));
}

#[test]
fn enriches_neutral_lowering_errors_with_selected_backend_context() {
    let error = BackendContractError::Unsupported(BackendUnsupportedOperation::new(
        "body-lowering",
        SourceSpan::new(4, 9),
        BackendTargetContext {
            backend: "neutral-contract".to_owned(),
            target: "semantic-model".to_owned(),
        },
        "drop statement has no neutral lowering contract yet",
    ))
    .with_backend_context("cranelift", "x86_64-unknown-linux-gnu");

    let rendered = error.to_string();
    assert!(rendered.contains("backend `cranelift`"));
    assert!(rendered.contains("target `x86_64-unknown-linux-gnu`"));
    assert!(rendered.contains("body-lowering"));
    assert!(rendered.contains("start: 4"));
    assert!(rendered.contains("end: 9"));
}

#[test]
fn validates_aligned_aggregate_layouts() {
    assert!(BackendLayout { size: 16, alignment: 8 }.validate().is_ok());
    assert!(BackendLayout { size: 12, alignment: 8 }.validate().is_err());
    assert!(BackendLayout { size: 16, alignment: 3 }.validate().is_err());
}

#[test]
fn validates_direct_aggregate_abi_fragments_for_parameters_and_returns() {
    let layout = BackendLayout { size: 16, alignment: 8 };
    let abi = BackendDirectAggregateAbi {
        layout,
        parameter_fragments: vec![
            BackendAggregateFragment {
                offset: 0,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Register { index: 0 },
            },
            BackendAggregateFragment {
                offset: 8,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Register { index: 1 },
            },
        ],
        return_fragments: vec![
            BackendAggregateFragment {
                offset: 0,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Register { index: 0 },
            },
            BackendAggregateFragment {
                offset: 8,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Stack { offset: 0 },
            },
        ],
    };
    assert!(abi.validate().is_ok());
}

#[test]
fn rejects_direct_aggregate_abi_gaps_and_overlapping_locations() {
    let layout = BackendLayout { size: 16, alignment: 8 };
    let abi = BackendDirectAggregateAbi {
        layout,
        parameter_fragments: vec![BackendAggregateFragment {
            offset: 8,
            size: 8,
            alignment: 8,
            location: BackendAggregateLocation::Register { index: 0 },
        }],
        return_fragments: vec![
            BackendAggregateFragment {
                offset: 0,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Stack { offset: 0 },
            },
            BackendAggregateFragment {
                offset: 8,
                size: 8,
                alignment: 8,
                location: BackendAggregateLocation::Stack { offset: 4 },
            },
        ],
    };
    assert!(matches!(abi.validate(), Err(BackendContractError::InvalidAggregateAbi(_))));
}

#[test]
fn rejects_zero_or_misaligned_memory_copy_extents() {
    let function = unit_function(
        Vec::new(),
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: vec![BackendInstruction::MemoryCopy {
                destination: BackendValueId(0),
                source: BackendValueId(1),
                size: 12,
                alignment: 8,
                span: SourceSpan::new(0, 1),
            }],
        }],
    );
    assert_eq!(function.validate(), Err(BackendContractError::InvalidMemoryCopy));
}

/// REQ-CG-0121
#[test]
fn rejects_a_frame_slot_outside_the_entry_block() {
    let span = SourceSpan::new(0, 1);
    let slot = BackendInstruction::FrameSlot {
        result: BackendValueId(0),
        layout: BackendLayout { size: 16, alignment: 8 },
        span,
    };
    let leave = BackendInstruction::Return { value: None, span };
    let jump = BackendInstruction::Jump { target: BackendBlockId(1), arguments: vec![], span };
    let verdict = |first: Vec<BackendInstruction>, second: Vec<BackendInstruction>| {
        let block = |id, instructions| BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(id),
            instructions,
        };
        unit_function(Vec::new(), vec![block(0, first), block(1, second)]).validate()
    };
    assert_eq!(verdict(vec![slot.clone(), jump.clone()], vec![leave.clone()]), Ok(()));
    let outside = verdict(vec![jump], vec![slot, leave]);
    assert_eq!(outside, Err(BackendContractError::FrameSlotOutsideEntry));
}

/// REQ-CG-0123
#[test]
fn rejects_zeroed_storage_without_bytes() {
    let zero = |size, alignment| {
        let instructions = vec![BackendInstruction::StorageZero {
            address: BackendValueId(0),
            size,
            alignment,
            span: SourceSpan::new(0, 1),
        }];
        let block = BackendBlock { parameters: Vec::new(), id: BackendBlockId(0), instructions };
        unit_function(Vec::new(), vec![block]).validate()
    };
    assert_eq!(zero(12, 8), Ok(()));
    assert_eq!(zero(0, 8), Err(BackendContractError::InvalidStorageZero));
    assert_eq!(zero(12, 3), Err(BackendContractError::InvalidStorageZero));
}

#[test]
fn rejects_aggregate_field_loads_outside_declared_layout() {
    let function = unit_function(
        Vec::new(),
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: vec![BackendInstruction::AggregateFieldLoad {
                result: BackendValueId(0),
                base: BackendValueId(1),
                aggregate_layout: BackendLayout { size: 4, alignment: 4 },
                offset: 4,
                field_layout: BackendLayout { size: 4, alignment: 4 },
                ty: BackendValueType::Integer { signed: true, width: 32 },
                span: SourceSpan::new(0, 1),
            }],
        }],
    );
    assert_eq!(function.validate(), Err(BackendContractError::InvalidAggregateFieldAccess));
}

#[test]
fn validates_niche_pointer_layout_boundaries() {
    let valid = BackendEnumLayout {
        layout: BackendLayout { size: 8, alignment: 8 },
        discriminant_offset: 0,
        discriminant_size: 4,
        payload_offset: 0,
        payload: None,
        niche_pointer: true,
    };
    assert!(valid.validate().is_ok());

    let invalid = BackendEnumLayout { discriminant_offset: 4, ..valid };
    assert!(matches!(invalid.validate(), Err(BackendContractError::InvalidEnumLayout(_))));
}

#[test]
fn rejects_direct_aggregate_descriptor_for_a_scalar() {
    let layout = BackendLayout { size: 8, alignment: 8 };
    let abi = BackendDirectAggregateAbi {
        layout,
        parameter_fragments: vec![BackendAggregateFragment {
            offset: 0,
            size: 8,
            alignment: 8,
            location: BackendAggregateLocation::Register { index: 0 },
        }],
        return_fragments: vec![BackendAggregateFragment {
            offset: 0,
            size: 8,
            alignment: 8,
            location: BackendAggregateLocation::Register { index: 0 },
        }],
    };
    let function = BackendFunction {
        symbol: verb_symbol(),
        hosted_entry_return: false,
        parameters: Vec::new(),
        return_value: BackendReturn {
            role: Some(Role::Erg),
            ty: BackendValueType::Integer { signed: false, width: 64 },
            passing: BackendReturnMode::DirectAggregate { abi },
        },
        entry: BackendBlockId(0),
        blocks: vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    };
    assert_eq!(function.validate(), Err(BackendContractError::DirectAggregateTypeMismatch));
}

#[test]
fn rejects_zero_width_values_and_invalid_parameter_aggregates() {
    let zero_width = unit_function(
        vec![BackendParameter {
            name: "value".to_owned(),
            role: Role::Erg,
            ty: BackendValueType::Integer { signed: false, width: 0 },
            passing: BackendPassingMode::Direct,
        }],
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    );
    assert_eq!(zero_width.validate(), Err(BackendContractError::InvalidValueType));

    let invalid_aggregate = unit_function(
        vec![BackendParameter {
            name: "value".to_owned(),
            role: Role::Erg,
            ty: BackendValueType::Aggregate { layout: BackendLayout { size: 12, alignment: 8 } },
            passing: BackendPassingMode::Direct,
        }],
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    );
    assert_eq!(
        invalid_aggregate.validate(),
        Err(BackendContractError::InvalidLayout(
            "aggregate size must be aligned to its declared alignment",
        ))
    );
}

#[test]
fn preserves_role_metadata_without_a_machine_backend() {
    let function = unit_function(
        vec![BackendParameter {
            name: "input".to_owned(),
            role: Role::Abs,
            ty: BackendValueType::Integer { signed: false, width: 32 },
            passing: BackendPassingMode::Borrowed {
                layout: BackendLayout { size: 4, alignment: 4 },
            },
        }],
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: vec![BackendInstruction::Return {
                value: None,
                span: SourceSpan::new(0, 1),
            }],
        }],
    );
    assert_eq!(function.parameters[0].role, Role::Abs);
    assert!(function.validate().is_ok());
}

#[test]
fn rejects_role_and_passing_mode_mismatches() {
    let function = unit_function(
        vec![BackendParameter {
            name: "loan".to_owned(),
            role: Role::Ins,
            ty: BackendValueType::Pointer,
            passing: BackendPassingMode::Borrowed {
                layout: BackendLayout { size: 8, alignment: 8 },
            },
        }],
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    );
    assert_eq!(function.validate(), Err(BackendContractError::RolePassingMismatch));
}

#[test]
fn preserves_capability_passing_modes() {
    let layout = BackendLayout { size: 16, alignment: 8 };
    let function = unit_function(
        vec![
            BackendParameter {
                name: "view".to_owned(),
                role: Role::Abs,
                ty: BackendValueType::Region { layout },
                passing: BackendPassingMode::Borrowed { layout },
            },
            BackendParameter {
                name: "loan".to_owned(),
                role: Role::Ins,
                ty: BackendValueType::Region { layout },
                passing: BackendPassingMode::ExclusiveLoan { layout },
            },
            BackendParameter {
                name: "resource".to_owned(),
                role: Role::Dat,
                ty: BackendValueType::Region { layout },
                passing: BackendPassingMode::OwnershipTransfer { layout },
            },
        ],
        vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: vec![BackendInstruction::Return {
                value: None,
                span: SourceSpan::new(4, 10),
            }],
        }],
    );
    assert!(function.validate().is_ok());
}

#[test]
fn validates_aggregate_return_slots_without_a_backend() {
    let layout = BackendLayout { size: 16, alignment: 8 };
    let function = BackendFunction {
        symbol: verb_symbol(),
        hosted_entry_return: false,
        parameters: Vec::new(),
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Aggregate { layout },
            passing: BackendReturnMode::ReturnSlot { layout },
        },
        entry: BackendBlockId(0),
        blocks: vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    };
    assert!(function.validate().is_ok());
}

/// REQ-CG-0122
#[test]
fn rejects_a_value_that_is_returned_beside_the_return_slot() {
    let layout = BackendLayout { size: 16, alignment: 8 };
    let span = SourceSpan::new(0, 1);
    let verdict = |passing, value| {
        let mut function = unit_function(
            vec![BackendParameter {
                name: "value".to_owned(),
                role: Role::Erg,
                ty: BackendValueType::Aggregate { layout },
                passing: BackendPassingMode::Indirect { layout },
            }],
            vec![BackendBlock {
                parameters: Vec::new(),
                id: BackendBlockId(0),
                instructions: vec![BackendInstruction::Return { value, span }],
            }],
        );
        function.return_value =
            BackendReturn { role: None, ty: BackendValueType::Aggregate { layout }, passing };
        function.validate()
    };
    let slot = BackendReturnMode::ReturnSlot { layout };
    assert_eq!(verdict(slot.clone(), None), Ok(()));
    let beside = verdict(slot, Some(BackendValueId(0)));
    assert_eq!(beside, Err(BackendContractError::ReturnedBesideSlot));
    assert_eq!(verdict(BackendReturnMode::Direct, Some(BackendValueId(0))), Ok(()));
}

#[test]
fn rejects_return_slots_for_non_aggregate_values() {
    let function = BackendFunction {
        symbol: verb_symbol(),
        hosted_entry_return: false,
        parameters: Vec::new(),
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Integer { signed: false, width: 32 },
            passing: BackendReturnMode::ReturnSlot {
                layout: BackendLayout { size: 4, alignment: 4 },
            },
        },
        entry: BackendBlockId(0),
        blocks: vec![BackendBlock {
            parameters: Vec::new(),
            id: BackendBlockId(0),
            instructions: Vec::new(),
        }],
    };
    assert_eq!(function.validate(), Err(BackendContractError::ReturnSlotTypeMismatch));
}

#[test]
fn rejects_duplicate_parameters_and_blocks() {
    let parameter = BackendParameter {
        name: "value".to_owned(),
        role: Role::Erg,
        ty: BackendValueType::Integer { signed: false, width: 32 },
        passing: BackendPassingMode::Direct,
    };
    let function = unit_function(
        vec![parameter.clone(), parameter],
        vec![
            BackendBlock {
                parameters: Vec::new(),
                id: BackendBlockId(0),
                instructions: Vec::new(),
            },
            BackendBlock {
                parameters: Vec::new(),
                id: BackendBlockId(1),
                instructions: Vec::new(),
            },
        ],
    );
    assert_eq!(function.validate(), Err(BackendContractError::DuplicateParameterName));

    let mut blocks_only = function;
    blocks_only.parameters.clear();
    blocks_only.blocks[1].id = BackendBlockId(0);
    assert_eq!(blocks_only.validate(), Err(BackendContractError::DuplicateBlockId));
}

#[test]
fn validates_control_flow_targets_without_a_machine_backend() {
    let valid = unit_function(
        Vec::new(),
        vec![
            BackendBlock {
                parameters: Vec::new(),
                id: BackendBlockId(0),
                instructions: vec![BackendInstruction::Jump {
                    target: BackendBlockId(1),
                    arguments: vec![BackendEdgeArgument {
                        value: BackendValueId(4),
                        ty: BackendValueType::Integer { signed: false, width: 32 },
                        span: SourceSpan::new(0, 1),
                    }],
                    span: SourceSpan::new(0, 1),
                }],
            },
            BackendBlock {
                parameters: vec![BackendBlockParameter {
                    value: BackendValueId(5),
                    ty: BackendValueType::Integer { signed: false, width: 32 },
                    span: SourceSpan::new(0, 1),
                }],
                id: BackendBlockId(1),
                instructions: Vec::new(),
            },
        ],
    );
    assert!(valid.validate().is_ok());

    let mut mismatch = valid.clone();
    mismatch.blocks[0].instructions[0] = BackendInstruction::Jump {
        target: BackendBlockId(1),
        arguments: Vec::new(),
        span: SourceSpan::new(0, 1),
    };
    assert!(matches!(mismatch.validate(), Err(BackendContractError::InvalidBlockArguments(_))));

    let mut invalid = valid;
    invalid.blocks[0].instructions[0] = BackendInstruction::Jump {
        target: BackendBlockId(2),
        arguments: Vec::new(),
        span: SourceSpan::new(0, 1),
    };
    assert_eq!(invalid.validate(), Err(BackendContractError::InvalidBlockReference));
}

#[test]
fn lowers_callable_roles_and_layouts_without_a_machine_backend() {
    let signature = lower_verb_signature("app", &verb_with_signature(), &TestLayouts)
        .expect("signature should lower through the neutral provider");
    assert_eq!(signature.symbol.as_str(), "app__verb_process");
    assert!(matches!(signature.parameters[0].passing, BackendPassingMode::Borrowed { .. }));
    assert!(matches!(signature.parameters[1].passing, BackendPassingMode::ExclusiveLoan { .. }));
    assert!(matches!(
        signature.parameters[2].passing,
        BackendPassingMode::OwnershipTransfer { .. }
    ));
    assert!(matches!(signature.return_value.passing, BackendReturnMode::ReturnSlot { .. }));
    assert_eq!(signature.return_value.role, Some(Role::Erg));

    let mut immutable_return = verb_with_signature();
    immutable_return.return_type.as_mut().expect("return type").access = ReturnAccess::Abs;
    let signature = lower_verb_signature("app", &immutable_return, &TestLayouts)
        .expect("immutable return should lower");
    assert_eq!(signature.return_value.role, Some(Role::Abs));
}

#[test]
fn lowers_transferred_scalar_without_an_aggregate_layout() {
    let mut verb = verb_with_signature();
    verb.params[2].ty = type_name("u32", Some(Role::Dat));
    let signature = lower_verb_signature("app", &verb, &TestLayouts)
        .expect("scalar ownership transfer should use direct ABI passing");
    assert!(matches!(signature.parameters[2].passing, BackendPassingMode::Direct));
}

#[test]
fn validates_functions_and_external_symbols_as_one_neutral_module() {
    let external_symbol =
        SymbolIdentity::new("runtime", SymbolKind::External, "write_byte").expect("valid symbol");
    let module = BackendModule {
        externals: vec![BackendExternal {
            symbol: external_symbol,
            parameters: Vec::new(),
            return_value: BackendReturn {
                role: None,
                ty: BackendValueType::Unit,
                passing: BackendReturnMode::Direct,
            },
        }],
        functions: vec![unit_function(
            Vec::new(),
            vec![BackendBlock {
                parameters: Vec::new(),
                id: BackendBlockId(0),
                instructions: Vec::new(),
            }],
        )],
        ..Default::default()
    };
    assert!(module.validate().is_ok());

    let duplicate = BackendModule {
        externals: Vec::new(),
        functions: vec![
            unit_function(
                Vec::new(),
                vec![BackendBlock {
                    parameters: Vec::new(),
                    id: BackendBlockId(0),
                    instructions: Vec::new(),
                }],
            ),
            unit_function(
                Vec::new(),
                vec![BackendBlock {
                    parameters: Vec::new(),
                    id: BackendBlockId(0),
                    instructions: Vec::new(),
                }],
            ),
        ],
        ..Default::default()
    };
    assert_eq!(duplicate.validate(), Err(BackendContractError::DuplicateModuleSymbol));
}

#[test]
fn lowers_a_side_effect_free_range_loop_into_typed_blocks() {
    let source = "verb main() -> Int { for erg index: u32 in 0u32 .. 4u32 { } return 42; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "range fixture should lex: {errors:?}");
    let program = parse(tokens).expect("range fixture should parse");
    let module = lower_scalar_program("test", &program, Some("main"))
        .expect("side-effect-free range loop should lower through the neutral contract");
    let function = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    assert!(function.blocks.iter().any(|block| !block.parameters.is_empty()));
    module.validate().expect("range loop contract should validate");
}

#[test]
fn lowers_range_loop_with_a_carried_owner() {
    let source = "verb main() -> Int { erg total: u32 = 0u32; for erg index: u32 in 0u32 .. 4u32 { total += index; } return total as Int; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "carried range fixture should lex: {errors:?}");
    let program = parse(tokens).expect("carried range fixture should parse");
    let module = lower_scalar_program("test", &program, Some("main"))
        .expect("carried owner should use typed loop edge arguments");
    assert!(
        module
            .functions
            .iter()
            .any(|function| { function.blocks.iter().any(|block| block.parameters.len() >= 2) })
    );
    module.validate().expect("carried range loop contract should validate");
}

#[test]
fn lowers_fixed_array_iteration_with_a_carried_owner_and_index_load() {
    let source = "verb inspect(abs values: Array[u32, 4]) -> Int { erg total: u32 = 0u32; for erg index: u32 in values { total += values[index]; } return total as Int; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "array fixture should lex: {errors:?}");
    let program = parse(tokens).expect("array fixture should parse");
    let module = lower_scalar_program("test", &program, Some("inspect"))
        .expect("fixed-array iteration should lower through the neutral contract");
    let function = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("inspect"))
        .expect("inspect function should be present");
    assert!(function.blocks.iter().any(|block| {
        block.instructions.iter().any(|instruction| {
            matches!(instruction, BackendInstruction::ArrayElementLoad { capacity: 4, .. })
        })
    }));
    module.validate().expect("fixed-array loop contract should validate");
}

#[test]
fn validates_loop_edge_argument_shape_before_backend_lowering() {
    let span = SourceSpan::new(10, 18);
    let parameters = [BackendBlockParameter {
        value: BackendValueId(7),
        ty: BackendValueType::Integer { signed: false, width: 32 },
        span,
    }];
    let arguments = [BackendEdgeArgument {
        value: BackendValueId(9),
        ty: BackendValueType::Integer { signed: false, width: 32 },
        span,
    }];

    assert!(validate_edge_arguments(&parameters, &arguments).is_ok());
    assert!(matches!(
        validate_edge_arguments(&parameters, &[]),
        Err(BackendContractError::InvalidBlockArguments(_))
    ));
}

#[test]
fn runtime_check_reporting_names_the_check_and_its_location() {
    let span = SourceSpan::new(4, 9);
    let check = BackendInstruction::TrapIfZero {
        value: BackendValueId(0),
        reason: "integer division or remainder by zero".to_owned(),
        span,
    };
    assert_eq!(runtime_check(&check), Some(("division by zero", span)));
    assert_eq!(RuntimeCheckReporting::Trap.failure(&check), None);

    let located = RuntimeCheckReporting::Report {
        locations: [((4, 9), "src/main.act:3:5".to_owned())].into_iter().collect(),
    };
    assert_eq!(located.failure(&check).as_deref(), Some("division by zero at src/main.act:3:5"));
    let unlocated = RuntimeCheckReporting::Report { locations: Default::default() };
    assert_eq!(unlocated.failure(&check).as_deref(), Some("division by zero"));

    let wrapping = BackendInstruction::Constant {
        result: BackendValueId(1),
        ty: BackendValueType::Bool,
        value: 0,
        span,
    };
    assert_eq!(runtime_check(&wrapping), None);
}
