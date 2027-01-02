use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::Once;

use ::object::{Object, ObjectSection, ObjectSymbol, RelocationTarget};
use llvm_sys::core::{
    LLVMCloneModule, LLVMDisposeMemoryBuffer, LLVMDisposeMessage, LLVMGetBufferSize,
    LLVMGetBufferStart, LLVMSetTarget,
};
use llvm_sys::prelude::LLVMModuleRef;
use llvm_sys::target_machine::{
    LLVMCodeGenFileType, LLVMCodeModel, LLVMCreateTargetDataLayout, LLVMCreateTargetMachine,
    LLVMDisposeTargetMachine, LLVMGetTargetFromTriple, LLVMRelocMode, LLVMTargetHasTargetMachine,
    LLVMTargetMachineEmitToMemoryBuffer,
};
use target_lexicon::BinaryFormat;

use super::super::BackendEmitError;
use super::emission::{ObjectEmissionOptions, ObjectOptimizationLevel};
use super::{byte_actions, context::LlvmModule};
use crate::target::{EntryContract, TargetSpec};

static LLVM_TARGETS_INITIALIZED: Once = Once::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackSizeRecord {
    pub symbol: String,
    pub address: u64,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackSizeParseError {
    InvalidUleb128,
    Uleb128Overflow,
    TruncatedRecord { offset: usize },
    MissingRelocation { offset: usize },
    InvalidRelocationWidth { offset: usize, bits: u8 },
    UnknownSymbol { offset: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StackSizeRelocation {
    offset: usize,
    width: usize,
    symbol: String,
    address: u64,
}

pub fn parse_stack_sizes<'data>(
    file: &::object::File<'data>,
) -> Result<Vec<StackSizeRecord>, StackSizeParseError> {
    file.sections().filter(|section| section.name_bytes().ok() == Some(b".stack_sizes")).try_fold(
        Vec::new(),
        |mut records, section| {
            records.extend(parse_stack_size_section(file, &section)?);
            Ok(records)
        },
    )
}

fn parse_stack_size_section<'data>(
    file: &::object::File<'data>,
    section: &::object::Section<'data, 'data>,
) -> Result<Vec<StackSizeRecord>, StackSizeParseError> {
    let data = section.data().map_err(|_| StackSizeParseError::InvalidUleb128)?;
    let relocations = section
        .relocations()
        .map(|(offset, relocation)| {
            let (symbol, address) = resolve_stack_relocation(
                file,
                relocation.target(),
                relocation.addend(),
                offset as usize,
            )?;
            let width = relocation.size() / 8;
            if !matches!(width, 4 | 8) {
                return Err(StackSizeParseError::InvalidRelocationWidth {
                    offset: offset as usize,
                    bits: relocation.size(),
                });
            }
            Ok(StackSizeRelocation {
                offset: offset as usize,
                width: width as usize,
                symbol,
                address,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    parse_stack_size_records(data, &relocations)
}

fn resolve_stack_relocation<'data>(
    file: &::object::File<'data>,
    target: RelocationTarget,
    addend: i64,
    offset: usize,
) -> Result<(String, u64), StackSizeParseError> {
    let symbol = match target {
        RelocationTarget::Symbol(index) => file.symbol_by_index(index).ok(),
        RelocationTarget::Section(index) => file
            .symbols()
            .find(|symbol| symbol.section_index() == Some(index) && symbol.is_definition()),
        _ => None,
    };
    let symbol = symbol.ok_or(StackSizeParseError::UnknownSymbol { offset })?;
    let address =
        u64::try_from(addend).ok().and_then(|addend| symbol.address().checked_add(addend));
    let symbol = if symbol.kind() == ::object::SymbolKind::Section {
        file.symbols().find(|candidate| {
            candidate.section_index() == symbol.section_index()
                && candidate.is_definition()
                && address == Some(candidate.address())
        })
    } else {
        Some(symbol)
    };
    let symbol = symbol.ok_or(StackSizeParseError::UnknownSymbol { offset })?;
    let name = symbol.name().ok().filter(|name| !name.is_empty());
    let name = name.ok_or(StackSizeParseError::UnknownSymbol { offset })?;
    Ok((name.to_owned(), symbol.address()))
}

fn parse_stack_size_records(
    data: &[u8],
    relocations: &[StackSizeRelocation],
) -> Result<Vec<StackSizeRecord>, StackSizeParseError> {
    let mut records = Vec::new();
    let mut offset = 0usize;
    while offset < data.len() {
        let record_offset = offset;
        let relocation = relocations
            .iter()
            .find(|relocation| relocation.offset == offset)
            .ok_or(StackSizeParseError::MissingRelocation { offset })?;
        if relocation.symbol.is_empty() {
            return Err(StackSizeParseError::UnknownSymbol { offset });
        }
        let size_offset = offset
            .checked_add(relocation.width)
            .ok_or(StackSizeParseError::TruncatedRecord { offset: record_offset })?;
        if size_offset > data.len() {
            return Err(StackSizeParseError::TruncatedRecord { offset: record_offset });
        }
        let (size, end) = read_uleb128(data, size_offset)?;
        records.push(StackSizeRecord {
            symbol: relocation.symbol.clone(),
            address: relocation.address,
            size,
        });
        offset = end;
    }
    Ok(records)
}

fn read_uleb128(data: &[u8], mut offset: usize) -> Result<(u64, usize), StackSizeParseError> {
    let mut value = 0u64;
    let mut shift = 0u32;
    while offset < data.len() {
        let byte = data[offset];
        offset += 1;
        if shift >= 64 || (shift == 63 && byte > 1) {
            return Err(StackSizeParseError::Uleb128Overflow);
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok((value, offset));
        }
        shift += 7;
    }
    Err(StackSizeParseError::TruncatedRecord { offset })
}

/// Says in `module` which target it is built for, before anything is lowered
/// into it: the alignment that a load or a store of a pointer claims is the
/// one of the target, not of the machine the compiler runs on.
pub(super) fn set_target(
    module: LLVMModuleRef,
    target: &TargetSpec,
) -> Result<(), BackendEmitError> {
    let machine = TargetMachine::new(target, true, ObjectEmissionOptions::default())?;
    let triple = target_triple(target)?;
    let data_layout = unsafe { LLVMCreateTargetDataLayout(machine.raw) };
    if data_layout.is_null() {
        return Err(BackendEmitError("LLVM failed to create target data layout".to_owned()));
    }
    unsafe {
        LLVMSetTarget(module, triple.as_ptr());
        llvm_sys::target::LLVMSetModuleDataLayout(module, data_layout);
        llvm_sys::target::LLVMDisposeTargetData(data_layout);
    }
    Ok(())
}

fn target_triple(target: &TargetSpec) -> Result<CString, BackendEmitError> {
    CString::new(target.triple().to_string())
        .map_err(|_| BackendEmitError("LLVM target triple contains NUL".to_owned()))
}

pub(super) fn emit_object(
    module: LLVMModuleRef,
    target: &TargetSpec,
    output: &Path,
    position_independent: bool,
    options: ObjectEmissionOptions,
) -> Result<(), BackendEmitError> {
    let bytes = emit_object_bytes(module, target, position_independent, options)?;
    std::fs::write(output, bytes)
        .map_err(|error| BackendEmitError(format!("LLVM object emission failed: {error}")))
}

/// The object of `module` for `target`. Where the target has no C library, the object has every
/// action on bytes that its code calls.
/// REQ-CG-0126
pub(super) fn emit_object_bytes(
    module: LLVMModuleRef,
    target: &TargetSpec,
    position_independent: bool,
    options: ObjectEmissionOptions,
) -> Result<Vec<u8>, BackendEmitError> {
    let machine = TargetMachine::new(target, position_independent, options)?;
    run_pipeline(module, &machine, options.optimization_level)?;
    if target.entry_contract() != EntryContract::Freestanding {
        return generated(module, &machine);
    }
    // Code generation changes the module, and only its result says what the code calls.
    let whole = LlvmModule { raw: unsafe { LLVMCloneModule(module) } };
    let object = generated(module, &machine)?;
    let called = byte_actions::called_by(&object)?;
    if called.is_empty() {
        return Ok(object);
    }
    for action in called {
        byte_actions::define(whole.raw, action, target)?;
    }
    generated(whole.raw, &machine)
}

/// The object that code generation makes of `module`.
fn generated(module: LLVMModuleRef, machine: &TargetMachine) -> Result<Vec<u8>, BackendEmitError> {
    let mut error = ptr::null_mut();
    let mut buffer = ptr::null_mut();
    let failed = unsafe {
        LLVMTargetMachineEmitToMemoryBuffer(
            machine.raw,
            module,
            LLVMCodeGenFileType::LLVMObjectFile,
            &mut error,
            &mut buffer,
        ) != 0
    };
    if failed {
        if !buffer.is_null() {
            unsafe { LLVMDisposeMemoryBuffer(buffer) };
        }
        return Err(BackendEmitError(format_llvm_error(error, "LLVM object emission failed")));
    }
    if buffer.is_null() {
        return Err(BackendEmitError("LLVM returned no object memory buffer".to_owned()));
    }
    let size = unsafe { LLVMGetBufferSize(buffer) };
    let start = unsafe { LLVMGetBufferStart(buffer) };
    if size != 0 && start.is_null() {
        unsafe { LLVMDisposeMemoryBuffer(buffer) };
        return Err(BackendEmitError("LLVM returned an invalid object memory buffer".to_owned()));
    }
    let bytes = unsafe { std::slice::from_raw_parts(start.cast::<u8>(), size).to_vec() };
    unsafe { LLVMDisposeMemoryBuffer(buffer) };
    Ok(bytes)
}

fn initialize_targets() -> Result<(), BackendEmitError> {
    LLVM_TARGETS_INITIALIZED.call_once(|| {
        unsafe {
            llvm_sys::target::LLVM_InitializeAllTargetInfos();
            llvm_sys::target::LLVM_InitializeAllTargets();
            llvm_sys::target::LLVM_InitializeAllTargetMCs();
            llvm_sys::target::LLVM_InitializeAllAsmPrinters();
        }
        // LLVM exposes this control as a process-global cl::opt rather than a
        // TargetMachine option. Set it before any TargetMachine is created so
        // every LLVM emission in this process has the same frame accounting.
        super::shim::disable_x86_call_frame_optimization();
    });
    Ok(())
}

/// Marks every defined function `minsize` and `optsize`, so the pipeline and
/// code generation choose the smaller form wherever they have a choice.
fn mark_functions_for_size(module: LLVMModuleRef) {
    use llvm_sys::core::{
        LLVMAddAttributeAtIndex, LLVMCreateEnumAttribute, LLVMGetEnumAttributeKindForName,
        LLVMGetFirstFunction, LLVMGetModuleContext, LLVMGetNextFunction, LLVMIsDeclaration,
    };
    let context = unsafe { LLVMGetModuleContext(module) };
    let attributes = [c"minsize", c"optsize"].map(|name| unsafe {
        let kind = LLVMGetEnumAttributeKindForName(name.as_ptr(), name.count_bytes());
        LLVMCreateEnumAttribute(context, kind, 0)
    });
    let mut function = unsafe { LLVMGetFirstFunction(module) };
    while !function.is_null() {
        if unsafe { LLVMIsDeclaration(function) } == 0 {
            for attribute in attributes {
                unsafe {
                    LLVMAddAttributeAtIndex(
                        function,
                        llvm_sys::LLVMAttributeFunctionIndex,
                        attribute,
                    );
                }
            }
        }
        function = unsafe { LLVMGetNextFunction(function) };
    }
}

/// Runs the IR pipeline of `level` on the verified module, with the target
/// machine attached so cost models and the data layout match the target
/// (ADR-0114). The pipeline string is fixed per level and LLVM runs it on one
/// thread, so the optimized module is deterministic.
fn run_pipeline(
    module: LLVMModuleRef,
    machine: &TargetMachine,
    level: ObjectOptimizationLevel,
) -> Result<(), BackendEmitError> {
    let Some(pipeline) = level.pipeline() else {
        return Ok(());
    };
    if level == ObjectOptimizationLevel::Size {
        mark_functions_for_size(module);
    }
    let options = unsafe { llvm_sys::transforms::pass_builder::LLVMCreatePassBuilderOptions() };
    let error = unsafe {
        llvm_sys::transforms::pass_builder::LLVMRunPasses(
            module,
            pipeline.as_ptr(),
            machine.raw,
            options,
        )
    };
    unsafe { llvm_sys::transforms::pass_builder::LLVMDisposePassBuilderOptions(options) };
    if error.is_null() {
        return Ok(());
    }
    let message = unsafe { llvm_sys::error::LLVMGetErrorMessage(error) };
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned();
    unsafe { llvm_sys::error::LLVMDisposeErrorMessage(message) };
    Err(BackendEmitError(format!("LLVM optimization pipeline failed: {text}")))
}

struct TargetMachine {
    raw: llvm_sys::target_machine::LLVMTargetMachineRef,
}

impl TargetMachine {
    fn new(
        target: &TargetSpec,
        position_independent: bool,
        options: super::emission::ObjectEmissionOptions,
    ) -> Result<Self, BackendEmitError> {
        initialize_targets()?;
        let triple = target_triple(target)?;
        let is_elf = target.object_format == BinaryFormat::Elf;
        let mut llvm_target = ptr::null_mut();
        let mut error = ptr::null_mut();
        let failed =
            unsafe { LLVMGetTargetFromTriple(triple.as_ptr(), &mut llvm_target, &mut error) != 0 };
        if failed {
            return Err(BackendEmitError(format_llvm_error(error, "LLVM target lookup failed")));
        }
        if llvm_target.is_null() || unsafe { LLVMTargetHasTargetMachine(llvm_target) == 0 } {
            return Err(BackendEmitError("LLVM target has no target machine".to_owned()));
        }
        let cpu = CString::new("").expect("empty CPU string cannot contain NUL");
        let features = CString::new("").expect("empty feature string cannot contain NUL");
        let raw = unsafe {
            LLVMCreateTargetMachine(
                llvm_target,
                triple.as_ptr(),
                cpu.as_ptr(),
                features.as_ptr(),
                options.optimization_level.code_generation_level(),
                if position_independent {
                    LLVMRelocMode::LLVMRelocPIC
                } else {
                    LLVMRelocMode::LLVMRelocStatic
                },
                LLVMCodeModel::LLVMCodeModelDefault,
            )
        };
        if raw.is_null() {
            return Err(BackendEmitError("LLVM failed to create target machine".to_owned()));
        }
        super::shim::apply(
            raw,
            // The stack-size section and function sections are ELF-only; the
            // optimization level applies to every object format.
            super::shim::TargetMachineOptions {
                emit_stack_size_section: is_elf && options.emit_stack_size_section,
                function_sections: is_elf && options.function_sections,
            },
        );
        Ok(Self { raw })
    }
}

impl Drop for TargetMachine {
    fn drop(&mut self) {
        unsafe { LLVMDisposeTargetMachine(self.raw) }
    }
}

pub(super) fn format_llvm_error(message: *mut std::ffi::c_char, fallback: &str) -> String {
    if message.is_null() {
        return fallback.to_owned();
    }
    let text = unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned();
    unsafe { LLVMDisposeMessage(message) };
    format!("{fallback}: {text}")
}

#[cfg(test)]
mod stack_size_tests {
    use super::*;

    fn relocation(offset: usize, width: usize, symbol: &str, address: u64) -> StackSizeRelocation {
        StackSizeRelocation { offset, width, symbol: symbol.to_owned(), address }
    }

    #[test]
    fn empty_section_has_no_records() {
        assert_eq!(parse_stack_size_records(&[], &[]), Ok(Vec::new()));
    }

    #[test]
    fn parses_multiple_uleb128_records_and_symbols() {
        let data = [0, 0, 0, 0, 0x81, 0x01, 0, 0, 0, 0, 0x7f];
        let relocations = [relocation(0, 4, "first", 0x1000), relocation(6, 4, "second", 0x2000)];
        assert_eq!(
            parse_stack_size_records(&data, &relocations),
            Ok(vec![
                StackSizeRecord { symbol: "first".to_owned(), address: 0x1000, size: 129 },
                StackSizeRecord { symbol: "second".to_owned(), address: 0x2000, size: 127 },
            ])
        );
    }

    #[test]
    fn rejects_uleb128_overflow() {
        let data = [0, 0, 0, 0, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02];
        let relocations = [relocation(0, 4, "overflow", 0x1000)];
        assert_eq!(
            parse_stack_size_records(&data, &relocations),
            Err(StackSizeParseError::Uleb128Overflow)
        );
    }

    #[test]
    fn rejects_a_record_truncated_after_relocation() {
        let data = [0, 0, 0, 0, 0x80];
        let relocations = [relocation(0, 4, "truncated", 0x1000)];
        assert_eq!(
            parse_stack_size_records(&data, &relocations),
            Err(StackSizeParseError::TruncatedRecord { offset: 5 })
        );
    }

    #[test]
    fn rejects_unknown_symbol() {
        let data = [0, 0, 0, 0, 0x01];
        let relocations =
            [StackSizeRelocation { offset: 0, width: 4, symbol: String::new(), address: 0 }];
        assert_eq!(
            parse_stack_size_records(&data, &relocations),
            Err(StackSizeParseError::UnknownSymbol { offset: 0 })
        );
    }
}
