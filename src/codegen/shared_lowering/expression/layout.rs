use crate::lexer::SourceSpan;
use crate::semantic::LanguageAction;

use super::super::super::{
    BackendContractError, BackendInstruction, BackendLayout, BackendValueId, BackendValueType,
};
use super::super::errors::unsupported;
use super::SharedExpressionProvider;

/// The size or the alignment of the type `measured`, as `action` asks for it: a constant.
pub(super) fn lower_measure(
    provider: &mut SharedExpressionProvider<'_>,
    action: LanguageAction,
    measured: Option<&crate::ast::TypeName>,
    span: SourceSpan,
    instructions: &mut Vec<BackendInstruction>,
) -> Result<BackendValueId, BackendContractError> {
    let layout = measured
        .and_then(|type_name| layout_for_type(type_name, provider.layouts))
        .ok_or_else(|| unsupported(span, "layout intrinsic type has no backend layout"))?;
    let value = match action {
        LanguageAction::AlignOf(_) => layout.alignment,
        _ => layout.size,
    };
    let result = provider.allocate();
    let ty = BackendValueType::Integer { signed: false, width: 64 };
    instructions.push(BackendInstruction::Constant { result, ty, value: u64::from(value), span });
    provider.remember_value(result, ty);
    Ok(result)
}

fn layout_for_type(
    type_name: &crate::ast::TypeName,
    layouts: &dyn super::super::BackendLayoutProvider,
) -> Option<BackendLayout> {
    if let Some(layout) = layouts.layout_for(type_name) {
        return Some(layout);
    }
    let layout = match type_name.name.as_str() {
        "Bool" | "u8" | "i8" => BackendLayout { size: 1, alignment: 1 },
        "u16" | "i16" => BackendLayout { size: 2, alignment: 2 },
        "Int" | "u32" | "i32" => BackendLayout { size: 4, alignment: 4 },
        "Usize" | "u64" | "i64" => BackendLayout { size: 8, alignment: 8 },
        "Array" if type_name.arguments.len() == 2 => {
            let element = layout_for_type(&type_name.arguments[0], layouts)?;
            let count = type_name.arguments[1].name.parse::<u32>().ok()?;
            BackendLayout { size: element.size.checked_mul(count)?, alignment: element.alignment }
        }
        _ => return None,
    };
    Some(layout)
}
