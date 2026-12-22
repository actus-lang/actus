use crate::lexer::SourceSpan;

use super::data::{EnumDef, EnumPayload, EnumVariant};
use super::types::{GenericParam, GenericParamKind, TypeName};

pub fn builtin_enum_definitions() -> Vec<EnumDef> {
    vec![option_definition(), result_definition(), serialization_error_definition()]
}

/// Whether `name` is an enum that the language declares itself (`Option`,
/// `Result`, `SerializationError`), so a program does not declare it.
pub(crate) fn is_builtin_enum_name(name: &str) -> bool {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            builtin_enum_definitions().into_iter().map(|definition| definition.name).collect()
        })
        .iter()
        .any(|builtin| builtin == name)
}

fn serialization_error_definition() -> EnumDef {
    EnumDef {
        is_open: false,
        doc: Some("Errors returned by generated fixed-frame serialization operations.".to_owned()),
        name: "SerializationError".to_owned(),
        generic_parameters: Vec::new(),
        metadata: Vec::new(),
        variants: [
            "BufferTooSmall",
            "InvalidVersion",
            "InvalidChecksum",
            "InvalidLayout",
            "UnsupportedVersion",
        ]
        .into_iter()
        .map(|name| EnumVariant {
            doc: None,
            name: name.to_owned(),
            payload: EnumPayload::Unit,
            span: zero_span(),
        })
        .collect(),
        identity: None,
        span: zero_span(),
    }
}

fn option_definition() -> EnumDef {
    EnumDef {
        is_open: false,
        doc: None,
        name: "Option".to_owned(),
        generic_parameters: vec![generic_parameter("T")],
        metadata: Vec::new(),
        variants: vec![
            EnumVariant {
                doc: None,
                name: "Some".to_owned(),
                payload: EnumPayload::Tuple(vec![type_name("Option", "T")]),
                span: zero_span(),
            },
            EnumVariant {
                doc: None,
                name: "None".to_owned(),
                payload: EnumPayload::Unit,
                span: zero_span(),
            },
        ],
        identity: None,
        span: zero_span(),
    }
}

fn result_definition() -> EnumDef {
    EnumDef {
        is_open: false,
        doc: None,
        name: "Result".to_owned(),
        generic_parameters: vec![generic_parameter("T"), generic_parameter("E")],
        metadata: Vec::new(),
        variants: vec![
            EnumVariant {
                doc: None,
                name: "Ok".to_owned(),
                payload: EnumPayload::Tuple(vec![type_name("Result", "T")]),
                span: zero_span(),
            },
            EnumVariant {
                doc: None,
                name: "Err".to_owned(),
                payload: EnumPayload::Tuple(vec![type_name("Result", "E")]),
                span: zero_span(),
            },
        ],
        identity: None,
        span: zero_span(),
    }
}

fn generic_parameter(name: &str) -> GenericParam {
    GenericParam {
        name: name.to_owned(),
        kind: GenericParamKind::Type,
        bound: None,
        bounds: Vec::new(),
        span: zero_span(),
    }
}

fn type_name(owner: &str, name: &str) -> TypeName {
    TypeName::resolved(
        super::types::DeclarationIdentity::GenericParameter {
            owner: format!("builtin::{owner}"),
            name: name.to_owned(),
        },
        name,
        Vec::new(),
        None,
        zero_span(),
    )
}

fn zero_span() -> SourceSpan {
    SourceSpan::new(0, 0)
}
