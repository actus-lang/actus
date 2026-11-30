use std::collections::HashMap;

use cranelift_module::DataId;
use cranelift_module::{DataDescription, Linkage, Module};
use cranelift_object::ObjectModule;

use super::super::layout::LayoutRegistry;
use super::super::native::{BackendEmitError, FunctionMeta};
use super::super::performance::{PerformanceDefinition, dispatch_key};
use super::super::types::NativeType;

pub(crate) type VtableDataIds = HashMap<String, DataId>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::codegen::cranelift) struct VtableDefinition {
    pub(in crate::codegen::cranelift) role_name: String,
    pub(in crate::codegen::cranelift) target_type: String,
    pub(in crate::codegen::cranelift) symbol: String,
    pub(in crate::codegen::cranelift) method_symbols: Vec<String>,
}

pub(in crate::codegen::cranelift) fn define_vtables(
    module: &mut ObjectModule,
    definitions: &[PerformanceDefinition<'_>],
    functions: &HashMap<String, FunctionMeta>,
    layouts: &LayoutRegistry,
    namespace_prefix: &str,
) -> Result<VtableDataIds, BackendEmitError> {
    let mut vtables = group_definitions(definitions, layouts, namespace_prefix)?;
    vtables.sort_by(|left, right| left.symbol.cmp(&right.symbol));
    let mut data_ids = HashMap::new();
    for vtable in &vtables {
        let data_id = module
            .declare_data(&vtable.symbol, Linkage::Local, false, false)
            .map_err(|error| BackendEmitError(error.to_string()))?;
        let mut description = DataDescription::new();
        let pointer_bytes = module.isa().pointer_type().bytes() as usize;
        description.define(vec![0; pointer_bytes * vtable.method_symbols.len()].into_boxed_slice());
        for (index, method_symbol) in vtable.method_symbols.iter().enumerate() {
            let function = functions.get(method_symbol).ok_or_else(|| {
                BackendEmitError(format!("missing vtable method `{method_symbol}`"))
            })?;
            let reference = module.declare_func_in_data(function.id, &mut description);
            description.write_function_addr((index * pointer_bytes) as u32, reference);
        }
        module
            .define_data(data_id, &description)
            .map_err(|error| BackendEmitError(error.to_string()))?;
        data_ids.insert(vtable.symbol.clone(), data_id);
    }
    Ok(data_ids)
}

pub(crate) fn declare_vtable_values(
    module: &mut ObjectModule,
    function: &mut cranelift_codegen::ir::Function,
    data_ids: &VtableDataIds,
) -> HashMap<String, cranelift_codegen::ir::GlobalValue> {
    data_ids
        .iter()
        .map(|(symbol, data_id)| (symbol.clone(), module.declare_data_in_func(*data_id, function)))
        .collect()
}

fn group_definitions(
    definitions: &[PerformanceDefinition<'_>],
    layouts: &LayoutRegistry,
    namespace_prefix: &str,
) -> Result<Vec<VtableDefinition>, BackendEmitError> {
    let mut grouped = HashMap::<(String, String), VtableDefinition>::new();
    for definition in definitions {
        let target = NativeType::from_type_name_with_layout(Some(definition.target), layouts)?;
        let key = (definition.role_name.clone(), definition.target.name.clone());
        grouped
            .entry(key)
            .or_insert_with(|| VtableDefinition {
                role_name: definition.role_name.clone(),
                target_type: definition.target.name.clone(),
                symbol: vtable_symbol_for_native_in_namespace(
                    namespace_prefix,
                    &definition.role_name,
                    target,
                ),
                method_symbols: Vec::new(),
            })
            .method_symbols
            .push(dispatch_key(target, &definition.method.name));
    }
    let mut vtables = grouped.into_values().collect::<Vec<_>>();
    for vtable in &mut vtables {
        super::super::super::canonical_slot_order(&mut vtable.method_symbols, |symbol| {
            symbol.as_str()
        });
    }
    Ok(vtables)
}

pub(in crate::codegen::cranelift) fn vtable_symbol_for_native_in_namespace(
    namespace_prefix: &str,
    role: &str,
    target: NativeType,
) -> String {
    let target = match target {
        NativeType::Struct(id) => format!("struct_{id}"),
        NativeType::Enum(id) => format!("enum_{id}"),
        NativeType::Int => "int".to_owned(),
        NativeType::Integer { signed, width } => {
            format!("{}int{width}", if signed { "i" } else { "u" })
        }
        NativeType::Float { width } => format!("float{width}"),
        NativeType::Void => "void".to_owned(),
        NativeType::String => "string".to_owned(),
        NativeType::Buffer => "buffer".to_owned(),
        NativeType::FatPointer => "fat_pointer".to_owned(),
        NativeType::Pack(id) => format!("pack_{id}"),
        NativeType::Array(id) => format!("array_{id}"),
        NativeType::Arena(capacity) => format!("arena_{capacity}"),
        NativeType::Region => "region".to_owned(),
    };
    super::super::super::vtable_symbol(namespace_prefix, role, &target)
        .expect("vtable names are validated by semantic analysis")
        .as_str()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{NativeType, vtable_symbol_for_native_in_namespace};

    #[test]
    fn names_vtables_deterministically() {
        assert_eq!(
            vtable_symbol_for_native_in_namespace("actus_root", "Writer", NativeType::Struct(7)),
            "actus_root__vtable_Writer__struct_5f7"
        );
    }
}
