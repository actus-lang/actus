use crate::ast::Expr;
use crate::lexer::SourceSpan;

use super::super::analyzer::Analyzer;
use super::super::errors::{SemanticError, SemanticErrorKind};

pub(super) fn root_binding(expression: &Expr) -> Option<(&String, SourceSpan)> {
    match expression {
        Expr::Identifier { name, span } => Some((name, *span)),
        Expr::FieldAccess { object, .. } => root_binding(object),
        _ => None,
    }
}

pub(super) fn format_field_path(object: &Expr, field: &str) -> String {
    let prefix = format_expression_path(object);
    if prefix.is_empty() { field.to_owned() } else { format!("{prefix}.{field}") }
}

fn format_expression_path(expression: &Expr) -> String {
    match expression {
        Expr::Identifier { .. } => String::new(),
        Expr::FieldAccess { object, field, .. } => {
            let prefix = format_expression_path(object);
            if prefix.is_empty() { field.clone() } else { format!("{prefix}.{field}") }
        }
        _ => String::new(),
    }
}

pub(super) fn paths_overlap(left: &str, right: &str) -> bool {
    left == right
        || left.strip_prefix(right).is_some_and(|suffix| suffix.starts_with('.'))
        || right.strip_prefix(left).is_some_and(|suffix| suffix.starts_with('.'))
}

impl Analyzer {
    /// The signature a call spelling names, resolving an import namespace
    /// such as `cli::print_help` the same way call analysis does.
    pub(in crate::semantic) fn call_signature_name(&self, callee: &str) -> Option<String> {
        if self.signatures.contains_key(callee) {
            return Some(callee.to_owned());
        }
        self.qualified_call_lookup_name(callee, SourceSpan::new(0, 0)).ok()
    }

    /// The verb that the spelling `callee` of a call names: the one that the module declares or
    /// opens, or the one of the module that the path before its name leads to. A verb with the
    /// same name in another module is another verb.
    /// REQ-MOD-0026
    pub(in crate::semantic) fn qualified_call_lookup_name(
        &self,
        callee: &str,
        span: SourceSpan,
    ) -> Result<String, SemanticError> {
        let Some((namespace, member)) = callee.rsplit_once("::") else {
            return Ok(callee.to_owned());
        };
        let module = self.imported_namespaces.get(namespace);
        if module.is_some() && self.signatures.contains_key(callee) {
            return Ok(callee.to_owned());
        }
        let module_name = module.and_then(|module| module.rsplit("::").next());
        let qualified = module_name.map(|module_name| format!("{module_name}::{member}"));
        qualified.filter(|name| self.signatures.contains_key(name)).ok_or_else(|| SemanticError {
            kind: SemanticErrorKind::UnknownVerb { name: callee.to_owned() },
            span,
        })
    }
}
