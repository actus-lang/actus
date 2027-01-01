use crate::codegen::shared_lowering::errors::unsupported;
use crate::codegen::shared_lowering::{
    BackendContractError, BackendExternal, BackendFunction, BackendInstruction, BackendLayout,
    BackendParameter, BackendPassingMode, BackendReturn, BackendReturnMode, BackendValueType,
    SymbolIdentity, SymbolKind,
};

/// Declares every console runtime symbol that the functions call: the plain, the formatted and
/// the flush symbols.
pub(crate) fn append_console_externals(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    append_print_externals(externals, required_symbols)?;
    append_format_externals(externals, required_symbols)?;
    append_flush_external(externals, required_symbols)
}

fn append_print_externals(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    for (symbol, ty) in print_symbol_value_types() {
        if !required_symbols.contains(symbol) {
            continue;
        }
        if externals.iter().any(|external| external.symbol.as_str() == symbol) {
            continue;
        }
        externals.push(BackendExternal {
            symbol: SymbolIdentity::external_raw(symbol).map_err(|error| {
                unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string())
            })?,
            parameters: vec![BackendParameter {
                name: "value".to_owned(),
                role: crate::ast::Role::Erg,
                ty,
                passing: crate::codegen::shared_lowering::BackendPassingMode::Direct,
            }],
            return_value: crate::codegen::shared_lowering::BackendReturn {
                role: None,
                ty: BackendValueType::Integer { signed: true, width: 32 },
                passing: crate::codegen::shared_lowering::BackendReturnMode::Direct,
            },
        });
    }
    Ok(())
}

/// Each plain-print runtime symbol with the type of its value parameter.
fn print_symbol_value_types() -> [(&'static str, BackendValueType); 22] {
    [
        (crate::runtime::PRINT_INT_SYMBOL, BackendValueType::Integer { signed: true, width: 32 }),
        (crate::runtime::PRINT_I64_SYMBOL, BackendValueType::Integer { signed: true, width: 64 }),
        (crate::runtime::PRINT_U64_SYMBOL, BackendValueType::Integer { signed: false, width: 64 }),
        (
            crate::runtime::PRINT_I64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (
            crate::runtime::PRINT_U64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
        (crate::runtime::PRINT_BOOL_SYMBOL, BackendValueType::Integer { signed: true, width: 32 }),
        (
            crate::runtime::PRINT_INT_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 32 },
        ),
        (
            crate::runtime::PRINT_BOOL_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 32 },
        ),
        (crate::runtime::PRINT_STRING_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::PRINT_STRING_STDERR_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::WRITE_STRING_STDOUT_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::PRINT_BUFFER_STDOUT_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::PRINT_BUFFER_STDERR_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::PRINT_LINE_BUFFER_STDOUT_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::PRINT_LINE_BUFFER_STDERR_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::WRITE_STRING_STDERR_SYMBOL, BackendValueType::Pointer),
        (crate::runtime::WRITE_I64_SYMBOL, BackendValueType::Integer { signed: true, width: 64 }),
        (
            crate::runtime::WRITE_I64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (crate::runtime::WRITE_U64_SYMBOL, BackendValueType::Integer { signed: false, width: 64 }),
        (
            crate::runtime::WRITE_U64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
        (crate::runtime::WRITE_BOOL_SYMBOL, BackendValueType::Integer { signed: true, width: 32 }),
        (
            crate::runtime::WRITE_BOOL_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 32 },
        ),
    ]
}

/// Each formatted-print runtime symbol with the type of its value parameter.
fn format_symbol_value_types() -> [(&'static str, BackendValueType); 14] {
    let int32 = BackendValueType::Integer { signed: true, width: 32 };
    [
        (crate::runtime::PRINT_FORMAT_INT_SYMBOL, int32),
        (crate::runtime::PRINT_FORMAT_BOOL_SYMBOL, int32),
        (crate::runtime::PRINT_FORMAT_INT_STDERR_SYMBOL, int32),
        (crate::runtime::PRINT_FORMAT_BOOL_STDERR_SYMBOL, int32),
        (
            crate::runtime::PRINT_FORMAT_I64_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (
            crate::runtime::PRINT_FORMAT_I64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (
            crate::runtime::PRINT_FORMAT_U64_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
        (
            crate::runtime::PRINT_FORMAT_U64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
        (crate::runtime::WRITE_FORMAT_BOOL_SYMBOL, int32),
        (crate::runtime::WRITE_FORMAT_BOOL_STDERR_SYMBOL, int32),
        (
            crate::runtime::WRITE_FORMAT_I64_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (
            crate::runtime::WRITE_FORMAT_I64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: true, width: 64 },
        ),
        (
            crate::runtime::WRITE_FORMAT_U64_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
        (
            crate::runtime::WRITE_FORMAT_U64_STDERR_SYMBOL,
            BackendValueType::Integer { signed: false, width: 64 },
        ),
    ]
}

/// REQ-STD-0014: declares the runtime symbol of the intrinsic `flush()`, which takes no
/// argument and returns an `i32` status.
fn append_flush_external(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    let symbol = crate::runtime::FLUSH_STDOUT_SYMBOL;
    if !required_symbols.contains(symbol)
        || externals.iter().any(|external| external.symbol.as_str() == symbol)
    {
        return Ok(());
    }
    externals.push(BackendExternal {
        symbol: SymbolIdentity::external_raw(symbol)
            .map_err(|error| unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string()))?,
        parameters: Vec::new(),
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Integer { signed: true, width: 32 },
            passing: BackendReturnMode::Direct,
        },
    });
    Ok(())
}

fn append_format_externals(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    for (symbol, value_type) in format_symbol_value_types() {
        if !required_symbols.contains(symbol)
            || externals.iter().any(|external| external.symbol.as_str() == symbol)
        {
            continue;
        }
        externals.push(BackendExternal {
            symbol: SymbolIdentity::external_raw(symbol).map_err(|error| {
                unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string())
            })?,
            parameters: vec![
                BackendParameter {
                    name: "format".to_owned(),
                    role: crate::ast::Role::Abs,
                    ty: BackendValueType::Pointer,
                    passing: BackendPassingMode::Direct,
                },
                BackendParameter {
                    name: "value".to_owned(),
                    role: crate::ast::Role::Erg,
                    ty: value_type,
                    passing: BackendPassingMode::Direct,
                },
            ],
            return_value: BackendReturn {
                role: None,
                ty: BackendValueType::Integer { signed: true, width: 32 },
                passing: BackendReturnMode::Direct,
            },
        });
    }
    Ok(())
}

pub(crate) fn referenced_runtime_symbols(
    functions: &[BackendFunction],
) -> std::collections::BTreeSet<String> {
    let mut symbols = functions
        .iter()
        .flat_map(|function| function.blocks.iter())
        .flat_map(|block| block.instructions.iter())
        .filter_map(|instruction| match instruction {
            BackendInstruction::Call { callee, .. } if callee.kind() == SymbolKind::External => {
                Some(callee.as_str().to_owned())
            }
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    if symbols.contains(crate::runtime::REGION_OPEN_SYMBOL)
        || functions.iter().any(|function| {
            function.parameters.iter().any(|parameter| {
                parameter.ty == BackendValueType::Pointer
                    && matches!(parameter.passing, BackendPassingMode::OwnershipTransfer { .. })
            })
        })
    {
        symbols.insert(crate::runtime::BUFFER_DROP_SYMBOL.to_owned());
    }
    symbols
}
pub(crate) fn append_performance_externals(
    externals: &mut Vec<BackendExternal>,
    performance_externals: &[BackendExternal],
) -> Result<(), BackendContractError> {
    let mut known = externals
        .iter()
        .map(|external| external.symbol.clone())
        .collect::<std::collections::BTreeSet<_>>();
    for external in performance_externals {
        if let Some(existing) =
            externals.iter().find(|candidate| candidate.symbol == external.symbol)
        {
            if existing.parameters != external.parameters
                || existing.return_value != external.return_value
            {
                return Err(BackendContractError::InvalidExternalSymbol);
            }
            continue;
        }
        if known.insert(external.symbol.clone()) {
            externals.push(external.clone());
        }
    }
    Ok(())
}
pub(crate) fn append_buffer_allocate_external(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    if !required_symbols.contains(crate::runtime::BUFFER_ALLOCATE_SYMBOL) {
        return Ok(());
    }
    if externals
        .iter()
        .any(|external| external.symbol.as_str() == crate::runtime::BUFFER_ALLOCATE_SYMBOL)
    {
        return Ok(());
    }
    externals.push(buffer_allocate_external()?);
    Ok(())
}

pub(crate) fn append_buffer_drop_external(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
) -> Result<(), BackendContractError> {
    let symbol = crate::runtime::BUFFER_DROP_SYMBOL;
    if !required_symbols.contains(symbol)
        || externals.iter().any(|external| external.symbol.as_str() == symbol)
    {
        return Ok(());
    }
    externals.push(BackendExternal {
        symbol: SymbolIdentity::external_raw(symbol)
            .map_err(|error| unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string()))?,
        parameters: vec![BackendParameter {
            name: "handle".to_owned(),
            role: crate::ast::Role::Erg,
            ty: BackendValueType::Pointer,
            passing: BackendPassingMode::Direct,
        }],
        return_value: BackendReturn {
            role: None,
            ty: BackendValueType::Unit,
            passing: BackendReturnMode::Direct,
        },
    });
    Ok(())
}

/// REQ-STD-0018: declares the runtime symbol that lends a box its block. It
/// writes `Result[Boxed[T], BoxedError]`, a tag and one pointer, into the slot
/// of its caller (REQ-FFI-0001).
pub(crate) fn append_boxed_allocate_external(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
    layouts: &crate::codegen::shared_lowering::layout::ProgramLayouts<'_>,
) -> Result<(), BackendContractError> {
    let symbol = crate::runtime::BOXED_ALLOCATE_SYMBOL;
    if !required_symbols.contains(symbol) {
        return Ok(());
    }
    let pointer = layouts.handle_layout();
    let layout = BackendLayout { size: pointer.size * 2, alignment: pointer.alignment };
    let word = |name: &str| BackendParameter {
        name: name.to_owned(),
        role: crate::ast::Role::Erg,
        ty: BackendValueType::Integer { signed: false, width: 64 },
        passing: BackendPassingMode::Direct,
    };
    externals.push(BackendExternal {
        symbol: SymbolIdentity::external_raw(symbol)
            .map_err(|error| unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string()))?,
        parameters: vec![word("size"), word("alignment")],
        return_value: BackendReturn {
            role: Some(crate::ast::Role::Erg),
            ty: BackendValueType::Enum {
                layout: crate::codegen::BackendEnumLayout {
                    layout,
                    discriminant_offset: 0,
                    discriminant_size: 4,
                    payload_offset: pointer.size,
                    payload: Some(pointer),
                    niche_pointer: false,
                },
            },
            passing: BackendReturnMode::ReturnSlot { layout },
        },
    });
    Ok(())
}

fn buffer_allocate_external() -> Result<BackendExternal, BackendContractError> {
    Ok(BackendExternal {
        symbol: SymbolIdentity::external_raw(crate::runtime::BUFFER_ALLOCATE_SYMBOL)
            .map_err(|error| unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string()))?,
        parameters: vec![BackendParameter {
            name: "length".to_owned(),
            role: crate::ast::Role::Erg,
            ty: BackendValueType::Integer { signed: false, width: 64 },
            passing: crate::codegen::shared_lowering::BackendPassingMode::Direct,
        }],
        return_value: crate::codegen::shared_lowering::BackendReturn {
            role: Some(crate::ast::Role::Erg),
            ty: BackendValueType::Pointer,
            passing: crate::codegen::shared_lowering::BackendReturnMode::Direct,
        },
    })
}

/// Declares the functions that give a large value its block and take it back, and those that
/// perform the ends of owners. The numbers of bytes are as wide as an address.
/// REQ-CLEAN-0031, REQ-CG-0125
pub(crate) fn append_storage_externals(
    externals: &mut Vec<BackendExternal>,
    required_symbols: &std::collections::BTreeSet<String>,
    layouts: &crate::codegen::shared_lowering::layout::ProgramLayouts<'_>,
) -> Result<(), BackendContractError> {
    let width = (layouts.handle_layout().size * 8) as u8;
    let parameter = |name: &str, ty| BackendParameter {
        name: name.to_owned(),
        role: crate::ast::Role::Erg,
        ty,
        passing: BackendPassingMode::Direct,
    };
    let number = |name| parameter(name, BackendValueType::Integer { signed: false, width });
    let (size, alignment) = (number("size"), number("alignment"));
    let block = parameter("pointer", BackendValueType::Pointer);
    let status = BackendValueType::Integer { signed: true, width: 32 };
    let functions = [
        (crate::runtime::REGION_DROP_SYMBOL, vec![block.clone()], status),
        (
            crate::runtime::BOXED_DROP_SYMBOL,
            vec![block.clone(), size.clone(), alignment.clone()],
            BackendValueType::Unit,
        ),
        (
            crate::runtime::SECURE_ZERO_SYMBOL,
            vec![block.clone(), size.clone()],
            BackendValueType::Unit,
        ),
        (
            crate::runtime::AGGREGATE_ALLOCATE_SYMBOL,
            vec![size.clone(), alignment.clone()],
            BackendValueType::Pointer,
        ),
        (
            crate::runtime::AGGREGATE_DROP_SYMBOL,
            vec![block, size, alignment],
            BackendValueType::Unit,
        ),
    ];
    for (symbol, parameters, ty) in functions {
        let is_declared = externals.iter().any(|external| external.symbol.as_str() == symbol);
        if required_symbols.contains(symbol) && !is_declared {
            let symbol = SymbolIdentity::external_raw(symbol).map_err(|error| {
                unsupported(crate::lexer::SourceSpan::new(0, 0), error.to_string())
            })?;
            let return_value = BackendReturn { role: None, ty, passing: BackendReturnMode::Direct };
            externals.push(BackendExternal { symbol, parameters, return_value });
        }
    }
    Ok(())
}
