pub(super) fn is_builtin_name(name: &str) -> bool {
    matches!(
        name,
        "Result"
            | "Option"
            | "Arena"
            | "Box"
            | "Array"
            | "Buffer"
            | "Int"
            | "Bool"
            | "String"
            | "Usize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
    )
}

/// Whether `name` is an enum that the compiler declares itself (`Option`,
/// `Result`, `SerializationError`), so a program does not declare it.
pub(super) fn is_builtin_enum_name(name: &str) -> bool {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES
        .get_or_init(|| {
            crate::ast::builtin_enum_definitions()
                .into_iter()
                .map(|definition| definition.name)
                .collect()
        })
        .iter()
        .any(|builtin| builtin == name)
}
