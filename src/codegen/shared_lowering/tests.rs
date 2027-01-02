use target_lexicon::PointerWidth;

use super::{BackendLayout, BackendLayoutProvider, ProgramLayouts};
use crate::codegen::{BackendInstruction, BackendPassingMode, BackendReturnMode, BackendValueType};
use crate::lexer::scan;
use crate::parser::parse;
use crate::runtime::{BUFFER_DROP_SYMBOL, REGION_DROP_SYMBOL};

#[test]
fn lowers_result_layouts_for_scalar_and_region_payloads() {
    let source = "verb scalar() -> Result[Int, Error] { return Ok(1); } verb region() -> Result[Region[u32], Error] { return Err(Error.Lost); }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "Result layout fixture should lex: {errors:?}");
    let program = parse(tokens).expect("Result layout fixture should parse");
    let scalar = super::super::signature::lower_verb_signature(
        "test",
        match &program.declarations[0] {
            crate::ast::TopLevelDecl::Verb(verb) => verb,
            _ => unreachable!(),
        },
        &ProgramLayouts::new(&program, "test", "root", PointerWidth::U64),
    )
    .expect("scalar Result signature should lower");
    let region = super::super::signature::lower_verb_signature(
        "test",
        match &program.declarations[1] {
            crate::ast::TopLevelDecl::Verb(verb) => verb,
            _ => unreachable!(),
        },
        &ProgramLayouts::new(&program, "test", "root", PointerWidth::U64),
    )
    .expect("Region Result signature should lower");

    assert!(matches!(
        scalar.return_value.ty,
        crate::codegen::BackendValueType::Enum {
            layout: crate::codegen::BackendEnumLayout {
                layout: BackendLayout { size: 8, alignment: 4 },
                discriminant_offset: 0,
                discriminant_size: 4,
                payload_offset: 4,
                ..
            }
        }
    ));
    assert!(matches!(
        scalar.return_value.passing,
        crate::codegen::BackendReturnMode::ReturnSlot {
            layout: BackendLayout { size: 8, alignment: 4 }
        }
    ));
    assert!(matches!(
        region.return_value.ty,
        crate::codegen::BackendValueType::Enum {
            layout: crate::codegen::BackendEnumLayout {
                layout: BackendLayout { size: 16, alignment: 8 },
                payload_offset: 8,
                payload: Some(BackendLayout { size: 8, alignment: 8 }),
                ..
            }
        }
    ));
}

#[test]
fn derives_array_layout_from_pack_storage_in_the_neutral_contract() {
    let source = "pack Register { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs _reserved: u31 at 1 = 0; } } verb main() -> Int { return 0; }";
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "pack layout fixture should lex: {errors:?}");
    let program = crate::parser::parse(tokens).expect("pack layout fixture should parse");
    let layouts = ProgramLayouts::new(&program, "test", "root", PointerWidth::U64);
    let array = crate::semantic::parse_type_name_key(
        "Array[Register, 2]",
        crate::lexer::SourceSpan::new(0, 0),
    )
    .expect("pack array type should parse");
    assert_eq!(layouts.layout_for(&array), Some(BackendLayout { size: 8, alignment: 4 }));
}

#[test]
fn exposes_pack_bit_field_metadata_to_the_neutral_contract() {
    let source = "pack Register { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs _reserved: u31 at 1 = 0; } } verb main() -> Int { return 0; }";
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "pack field fixture should lex: {errors:?}");
    let program = crate::parser::parse(tokens).expect("pack field fixture should parse");
    let layouts = ProgramLayouts::new(&program, "test", "root", PointerWidth::U64);
    let register =
        crate::semantic::parse_type_name_key("Register", crate::lexer::SourceSpan::new(0, 0))
            .expect("pack type should parse");
    let field = layouts
        .packed_field_for(&register, "enabled")
        .expect("packed field metadata should be available");
    assert_eq!(field.storage, BackendLayout { size: 4, alignment: 4 });
    assert_eq!(field.bit_offset, 0);
    assert_eq!(field.width, 1);
    assert!(!field.big_endian);
}

#[test]
fn lowers_plain_result_case_into_neutral_branches() {
    let source = "verb produce() -> Result[Int, Int] { return Result[Int, Int].Ok(7); } verb main() -> Int { erg result = produce(); return case result { Result.Ok(_) => 0, Result.Err(_) => 1, }; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "Result case fixture should lex: {errors:?}");
    let program = parse(tokens).expect("Result case fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("plain Result case should lower through the neutral contract");
    let main = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    assert!(main.blocks.iter().any(|block| {
        block
            .instructions
            .iter()
            .any(|instruction| matches!(instruction, BackendInstruction::Branch { .. }))
    }));
}

#[test]
fn lowers_drop_cleanup_with_case_branch_and_loop_control_flow() {
    let source = "struct Resource { erg handle: Int, } perform Drop for Resource { verb drop(ins self: Resource) { } } verb produce() -> Result[Resource, Int] { return Result[Resource, Int].Ok(Resource { handle: 1, }); } verb main() -> Int { erg result = produce(); return case dat result { Result.Ok(resource) => { for erg index: u32 in 0u32 .. 2u32 { if index == 1u32 { return 0; } } 1; }, Result.Err(_) => 2, }; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "Drop CFG fixture should lex: {errors:?}");
    let program = parse(tokens).expect("Drop CFG fixture should parse");
    let module =
        super::super::lower_program_to_backend_module("actus_root", &program, Some("main"), None)
            .expect("branch-aware Drop cleanup should lower without non-dominating SSA values");
    let main = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    let drops = |block: &crate::codegen::BackendBlock| {
        let called = |made: &&BackendInstruction| matches!(made, BackendInstruction::Call { callee, .. } if callee.kind() == crate::codegen::SymbolKind::Performance);
        block.instructions.iter().filter(called).count()
    };
    let counts = main.blocks.iter().map(drops).collect::<Vec<_>>();
    assert!(counts.contains(&1), "{counts:?}");
    assert!(counts.iter().all(|count| *count <= 1), "{counts:?}");
}

#[test]
fn lowers_drop_cleanup_when_case_branch_falls_through() {
    let source = "struct Resource { erg handle: Int, } perform Drop for Resource { verb drop(ins self: Resource) { } } verb produce() -> Result[Resource, Int] { return Result[Resource, Int].Ok(Resource { handle: 1, }); } verb main() -> Int { erg result = produce(); case dat result { Result.Ok(resource) => { }, Result.Err(_) => { }, }; return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "fallthrough Drop fixture should lex: {errors:?}");
    let program = parse(tokens).expect("fallthrough Drop fixture should parse");
    let module =
        super::super::lower_program_to_backend_module("actus_root", &program, Some("main"), None)
            .expect("case fallthrough should retain a valid cleanup owner");
    let main = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    assert!(!main.blocks.is_empty());
}

#[test]
fn lowers_statement_case_calls_as_discarded_calls() {
    let source = "verb consume() { } verb dispatch(erg flag: Bool) { case flag { true => { consume(); }, _ => { }, }; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unit case fixture should lex: {errors:?}");
    let program = parse(tokens).expect("unit case fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("statement case should lower through the neutral contract");
    let dispatch = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("dispatch"))
        .expect("dispatch function should be present");
    assert!(
        dispatch.blocks.iter().flat_map(|block| block.instructions.iter()).any(
            |instruction| matches!(instruction, BackendInstruction::Call { result: None, .. })
        )
    );
}

/// How many calls of `symbol` stand in each function.
fn calls_of(module: &crate::codegen::BackendModule, symbol: &str) -> Vec<usize> {
    let calls = |function: &crate::codegen::BackendFunction| {
        let instructions = function.blocks.iter().flat_map(|block| &block.instructions);
        instructions
            .filter(|made| matches!(made, BackendInstruction::Call { callee, .. } if callee.as_str() == symbol))
            .count()
    };
    module.functions.iter().map(calls).collect()
}

#[test]
fn lowers_region_signature_and_cleanup_through_shared_pipeline() {
    let source = "verb inspect(erg region: Region[u32]) { }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = parse(tokens).expect("Region fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("Region signature should lower through the shared pipeline");
    let function = &module.functions[0];
    assert!(matches!(function.parameters[0].ty, BackendValueType::Region { .. }));
    assert!(matches!(function.parameters[0].passing, BackendPassingMode::Indirect { .. }));
    assert!(matches!(function.return_value.passing, BackendReturnMode::Direct));
    assert_eq!(calls_of(&module, REGION_DROP_SYMBOL), [1]);
}

#[test]
fn lowers_region_call_and_return_through_shared_pipeline() {
    let source = "verb forward(dat region: Region[u32]) -> Region[u32] { return region; } verb main(dat region: Region[u32]) -> Region[u32] { return forward(region: dat region); }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = parse(tokens).expect("Region call fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("Region call should lower through the shared pipeline");
    let main = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    assert!(main.blocks.iter().flat_map(|block| &block.instructions).any(
        |instruction| matches!(instruction, BackendInstruction::Call { callee, .. } if callee.as_str().ends_with("forward"))
    ));
    assert_eq!(calls_of(&module, REGION_DROP_SYMBOL), [0, 0]);
}

#[test]
fn lowers_buffer_cleanup_before_shared_return() {
    let source = "verb inspect(erg buffer: Buffer) { }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = parse(tokens).expect("Buffer fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("Buffer cleanup should lower through the shared pipeline");
    assert_eq!(calls_of(&module, BUFFER_DROP_SYMBOL), [1]);
}

#[test]
fn lowers_partial_aggregate_cleanup_with_remaining_field_descriptor() {
    let source = "struct Inner { erg first: Buffer, erg second: Buffer, } struct Outer { erg inner: Inner, } verb consume(dat payload: Buffer) { drop(payload); } verb main() -> Int { erg holder = Outer { inner: Inner { first: Buffer[1], second: Buffer[2], }, }; consume(payload: dat holder.inner.first); return 42; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "partial aggregate fixture should lex: {errors:?}");
    let program = parse(tokens).expect("partial aggregate fixture should parse");
    let module =
        super::super::lower_program_to_backend_module("actus_root", &program, Some("main"), None)
            .expect("partial aggregate cleanup should lower through the shared pipeline");
    let main = module
        .functions
        .iter()
        .find(|function| function.symbol.as_str().ends_with("main"))
        .expect("main function should be present");
    let instructions = main.blocks.iter().flat_map(|block| &block.instructions).collect::<Vec<_>>();
    let dropped = instructions.iter().filter_map(|made| match made {
        BackendInstruction::Call { callee, arguments, .. }
            if callee.as_str() == BUFFER_DROP_SYMBOL =>
        {
            Some(arguments[0])
        }
        _ => None,
    });
    let dropped = dropped.collect::<Vec<_>>();
    let second = instructions.iter().filter_map(|made| match made {
        BackendInstruction::AggregateFieldLoad { result, offset: 8, .. } => Some(*result),
        _ => None,
    });
    assert_eq!(dropped, second.collect::<Vec<_>>(), "only the buffer that did not leave ends");
    assert_eq!(dropped.len(), 1);
}

#[test]
fn lowers_compile_time_integer_casts_as_typed_constants() {
    let source = "verb main() -> u32 { return 4 as u32; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = parse(tokens).expect("cast fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("compile-time cast should lower through the shared pipeline");
    assert!(matches!(
        module.functions[0].blocks[0].instructions.as_slice(),
        [
            BackendInstruction::Constant {
                ty: BackendValueType::Integer { signed: false, width: 32 },
                ..
            },
            BackendInstruction::Return { value: Some(_), .. }
        ]
    ));
}

#[test]
fn lowers_runtime_integer_casts_with_checked_neutral_instruction() {
    let source = "verb identity(erg value: Int) -> u32 { return value as u32; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "lexer errors: {errors:?}");
    let program = parse(tokens).expect("runtime cast fixture should parse");
    let module = super::super::lower_program_to_backend_module("actus_root", &program, None, None)
        .expect("runtime cast should lower through the shared contract");
    assert!(matches!(
        module.functions[0].blocks[0].instructions.as_slice(),
        [
            BackendInstruction::IntegerCast {
                source_type: BackendValueType::Integer { signed: true, width: 32 },
                target_type: BackendValueType::Integer { signed: false, width: 32 },
                ..
            },
            BackendInstruction::Return { value: Some(_), .. }
        ]
    ));
}

fn imported_size(provider: &str) -> crate::ast::ExternalVerbDecl {
    let (tokens, errors) = scan("unsafe extern \"C\" verb size() -> Int;");
    assert!(errors.is_empty());
    let program = parse(tokens).expect("extern fixture should parse");
    let crate::ast::TopLevelDecl::ExternalVerb(external) = &program.declarations[0] else {
        panic!("expected an external verb");
    };
    let mut imported = external.clone();
    imported.module_import = true;
    imported.name = "module::size".to_owned();
    imported.native_symbol = Some("size".to_owned());
    imported.provider_namespace = Some(provider.to_owned());
    imported
}

/// REQ-CG-0016, BUG-0187
#[test]
fn an_imported_verb_takes_the_symbol_of_its_provider_not_of_its_source_name() {
    let bindings = crate::codegen::BackendSymbolBindings::new([
        ("actus_mod_4_left".to_owned(), "size".to_owned(), "left_size".to_owned()),
        ("actus_mod_5_right".to_owned(), "size".to_owned(), "right_size".to_owned()),
    ]);
    for (provider, expected) in
        [("actus_mod_4_left", "left_size"), ("actus_mod_5_right", "right_size")]
    {
        let imported = imported_size(provider);
        let symbols = super::declarations::scalar_external_symbols(
            "actus_root",
            &[&imported],
            Some(&bindings),
        )
        .expect("the provider has a symbol");
        assert_eq!(symbols[0].as_str(), expected);
    }
}

/// REQ-CG-0016
#[test]
fn an_imported_verb_whose_provider_has_no_symbol_is_an_error_not_a_raw_name() {
    let bindings = crate::codegen::BackendSymbolBindings::new([(
        "actus_mod_4_left".to_owned(),
        "size".to_owned(),
        "left_size".to_owned(),
    )]);
    let imported = imported_size("actus_mod_5_right");
    let error =
        super::declarations::scalar_external_symbols("actus_root", &[&imported], Some(&bindings))
            .expect_err("a provider without a symbol must not fall back to the source name");
    assert!(format!("{error:?}").contains("actus_mod_5_right"), "{error:?}");
}

/// REQ-TYPE-0026
#[test]
fn two_structs_of_one_spelled_name_have_their_own_layouts() {
    let source = "import left; import right; struct Header { length: Int, } struct Other { length: Int, flags: Int, } verb main() -> Int { return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "layout fixture should lex: {errors:?}");
    let mut program = parse(tokens).expect("layout fixture should parse");
    // The spelling that plan annotation gives two types that share the name `Header`.
    let spellings = ["left::Header", "right::Header"];
    let structs = program.declarations.iter_mut().filter_map(|declaration| match declaration {
        crate::ast::TopLevelDecl::Struct(definition) => Some(definition),
        _ => None,
    });
    for (definition, spelling) in structs.zip(spellings) {
        definition.name = spelling.to_owned();
    }
    let layouts = ProgramLayouts::new(&program, "test", "root", PointerWidth::U64);
    let layout = |name: &str| {
        let type_name =
            crate::semantic::parse_type_name_key(name, crate::lexer::SourceSpan::new(0, 0))
                .expect("a spelled type name parses");
        layouts.layout_for(&type_name)
    };
    assert_eq!(layout("left::Header"), Some(BackendLayout { size: 4, alignment: 4 }));
    assert_eq!(layout("right::Header"), Some(BackendLayout { size: 8, alignment: 4 }));
}

/// REQ-CG-0021
#[test]
fn a_view_return_fills_a_slot_of_the_caller_unless_a_c_function_returns_it() {
    let source = "verb head(abs input: Buffer) -> abs Buffer { return input; } \
                  unsafe extern \"C\" verb view_of(abs input: Buffer) -> abs Buffer;";
    let program = parse(scan(source).0).expect("view return fixture should parse");
    let layouts = ProgramLayouts::new(&program, "test", "root", PointerWidth::U64);
    let crate::ast::TopLevelDecl::Verb(verb) = &program.declarations[0] else { panic!() };
    let crate::ast::TopLevelDecl::ExternalVerb(c) = &program.declarations[1] else { panic!() };
    let slot = BackendReturnMode::ReturnSlot { layout: BackendLayout { size: 24, alignment: 8 } };
    let verb = super::super::signature::lower_verb_signature("test", verb, &layouts).unwrap();
    assert_eq!(
        (verb.return_value.ty, verb.return_value.passing),
        (BackendValueType::Pointer, slot.clone())
    );
    let imported_c = crate::ast::ExternalVerbDecl { module_import: true, ..c.clone() };
    let provider = Some("actus_mod_4_views".to_owned());
    let imported_verb =
        crate::ast::ExternalVerbDecl { provider_namespace: provider, ..imported_c.clone() };
    let direct = BackendReturnMode::Direct;
    for (external, expected) in [(c, &direct), (&imported_c, &direct), (&imported_verb, &slot)] {
        let lowered = super::declarations::lower_external_signature(external, &layouts).unwrap();
        assert_eq!(&lowered.return_value.passing, expected, "{:?}", external.provider_namespace);
    }
}
