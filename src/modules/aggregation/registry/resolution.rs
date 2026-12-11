use crate::ast::DeclarationId;

use super::declarations::DeclarationRegistry;

impl DeclarationRegistry {
    /// Whether `importer` imports the module that declares `provider` only for other names than
    /// `name`: a selection leaves every name out that it does not write.
    pub(super) fn leaves_out(&self, importer: &str, provider: DeclarationId, name: &str) -> bool {
        let module = provider.declaration_parts().map(|(_, module, _)| module);
        let imports = self.imports.get(importer).into_iter().flatten();
        let mut imports = imports.filter(|import| Some(import.path.as_str()) == module).peekable();
        imports.peek().is_some()
            && imports.all(|import| {
                !import.selected.is_empty() && !import.selected.iter().any(|item| item == name)
            })
    }

    /// Whether a program that opens the module `module_path`, or selects `name` of it, gets
    /// `name`: a private declaration is not offered, so it never stands before one that is.
    ///
    /// REQ-MOD-0026
    pub(super) fn offers(&self, module_path: &str, name: &str) -> bool {
        self.exports.get(module_path).is_none_or(|names| names.contains(name))
    }

    /// The module that the path `prefix` leads to in `module_path`: the one that an import binds
    /// under this name, whatever the paths of the other imports are, or the one with this path.
    ///
    /// REQ-MOD-0026
    pub(super) fn imported_module(&self, module_path: &str, prefix: Option<&str>) -> Option<&str> {
        let prefix = prefix?;
        let imports = self.imports.get(module_path)?;
        let binding = |import: &&crate::ast::ImportDecl| {
            import.alias.as_deref().or_else(|| import.path.rsplit("::").next()) == Some(prefix)
        };
        let bound = imports.iter().find(binding);
        bound
            .or_else(|| imports.iter().find(|import| import.path == prefix))
            .map(|import| import.path.as_str())
    }
}

pub(super) fn is_builtin_name(name: &str) -> bool {
    matches!(
        name,
        "Result"
            | "Option"
            | "Arena"
            | "Box"
            | "Boxed"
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

/// Whether `name` is the name of a type that the compiler declares itself.
pub(in crate::modules::aggregation) fn names_a_language_type(name: &str) -> bool {
    matches!(name, "Arena" | "Region" | crate::ast::BOXED_TYPE_NAME)
        || is_builtin_enum_name(name)
        || crate::ast::lookup_builtin_type(name).is_some()
        || crate::ast::primitive_type(name).is_some()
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
