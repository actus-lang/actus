//! The canonical lines of the interface text, in the vocabulary of Actus
//! source: roles by name, types as written.

use super::model::{
    FieldSignature, InterfaceItem, ItemShape, MethodSignature, ParamSignature, VariantSignature,
    VerbSignature,
};

/// The line of one declaration.
///
/// REQ-PKG-0048
pub(super) fn item_line(item: &InterfaceItem) -> String {
    let qualified = format!("{}::{}", item.module, item.name);
    match &item.shape {
        ItemShape::Constant { ty } => format!("const {qualified}: {ty}"),
        ItemShape::Verb(signature) => {
            let word = if signature.external { "extern verb" } else { "verb" };
            format!("{word} {qualified}{}", signature_text(signature))
        }
        ItemShape::Struct { generics, fields } => {
            format!("struct {qualified}{generics} {{ {} }}", fields_text(fields))
        }
        ItemShape::Pack { fields } => format!("pack {qualified} {{ {} }}", fields_text(fields)),
        ItemShape::Enum { generics, variants } => {
            format!("enum {qualified}{generics} {{ {} }}", variants_text(variants))
        }
        ItemShape::Role { methods } => format!("role {qualified} {{ {} }}", methods_text(methods)),
        ItemShape::Perform { methods } => {
            format!("perform {qualified} {{ {} }}", methods_text(methods))
        }
        ItemShape::Serialize { source } => format!("serialize {qualified} from {source}"),
    }
}

/// `[T](abs value: T) -> Int effects(filesystem)`: everything after the name.
fn signature_text(signature: &VerbSignature) -> String {
    let params = signature.params.iter().map(param_text).collect::<Vec<_>>().join(", ");
    let mut text = format!("{}({params})", signature.generics);
    if let Some(returns) = &signature.returns {
        text.push_str(&format!(" -> {returns}"));
    }
    if !signature.effects.is_empty() {
        text.push_str(&format!(" effects({})", signature.effects.join(", ")));
    }
    text
}

fn param_text(param: &ParamSignature) -> String {
    format!("{} {}: {}", param.role, param.name, param.ty)
}

fn fields_text(fields: &[FieldSignature]) -> String {
    fields
        .iter()
        .map(|field| format!("{} {}: {}", field.role, field.name, field.ty))
        .collect::<Vec<_>>()
        .join(", ")
}

fn variants_text(variants: &[VariantSignature]) -> String {
    variants
        .iter()
        .map(|variant| format!("{}{}", variant.name, variant.payload))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The methods of a role, by name, so the order of the source does not matter.
fn methods_text(methods: &[MethodSignature]) -> String {
    let mut sorted = methods.iter().collect::<Vec<_>>();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    sorted
        .iter()
        .map(|method| format!("verb {}{}", method.name, signature_text(&method.signature)))
        .collect::<Vec<_>>()
        .join("; ")
}
