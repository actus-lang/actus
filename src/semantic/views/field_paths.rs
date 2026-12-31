//! Where a value holds its view: the field path that an escaping-view
//! diagnostic names (ADR-0046 4, REQ-DIAG-0001).

use std::collections::BTreeSet;

use crate::ast::{EnumPayload, Expr, StructFieldRole, TypeName};
use crate::lexer::SourceSpan;

use crate::semantic::analyzer::{Analyzer, expression_span};
use crate::semantic::errors::{
    EscapingFieldView, SemanticError, SemanticErrorKind, TEMPORARY_ORIGIN,
};

impl Analyzer {
    /// REQ-DIAG-0001: the `E1018` error of a value `escaping` whose field holds a view of the
    /// binding `origin` (`None` for a temporary value): it names the field path, the origin and
    /// the end of the scope that ends the origin.
    pub(in crate::semantic) fn escaping_field_view(
        &self,
        escaping: &Expr,
        origin: Option<usize>,
        span: SourceSpan,
    ) -> SemanticError {
        let value_span = expression_span(escaping);
        // The value of a step belongs to the statement, whatever a later part of it does.
        let origin = origin.filter(|index| !self.steps_of_fresh_values.contains(index));
        let (name, origin_span, scope_end) = match origin {
            Some(index) => {
                let depth = self.binding_scope_depth.get(&index).copied().unwrap_or(1);
                let block = self.scopes.get(depth.saturating_sub(1)).map_or(value_span, |s| s.span);
                let last = SourceSpan::new(block.end.saturating_sub(1), block.end);
                (self.written_name(index), self.model.bindings[index].span, last)
            }
            None => (TEMPORARY_ORIGIN.to_owned(), value_span, value_span),
        };
        SemanticError {
            kind: SemanticErrorKind::EscapingFieldView(Box::new(EscapingFieldView {
                origin: name,
                field_path: self.view_field_path(escaping),
                origin_span,
                scope_end,
                left_in: None,
            })),
            span,
        }
    }

    /// [`Analyzer::escaping_field_view`] of `value`, which is stored in a place of `lent`, an
    /// `ins` participant.
    /// REQ-VIEW-0104
    pub(in crate::semantic) fn view_left_in(
        &self,
        lent: String,
        value: &Expr,
        origin: Option<usize>,
    ) -> SemanticError {
        let mut error = self.escaping_field_view(value, origin, expression_span(value));
        if let SemanticErrorKind::EscapingFieldView(escape) = &mut error.kind {
            escape.left_in = Some(lent);
        }
        error
    }

    /// The field path inside the value of `expression` that holds a view: the `abs` field of a
    /// struct literal, the variant of an enum constructor and the path inside its payload, or the
    /// first view-holding field of the value's declared type. Empty when none is found.
    fn view_field_path(&self, expression: &Expr) -> String {
        match expression {
            Expr::Grouping { expression, .. }
            | Expr::Borrow { expression, .. }
            | Expr::Try { expression, .. } => self.view_field_path(expression),
            Expr::StructLit { name, fields, .. } => fields
                .iter()
                .find_map(|field| {
                    let declared = self.struct_field(name, &field.name)?;
                    if declared.role == StructFieldRole::Abs {
                        return Some(field.name.clone());
                    }
                    let inner = self.view_field_path(&field.value);
                    (!inner.is_empty()).then(|| join(&field.name, &inner))
                })
                .unwrap_or_default(),
            Expr::Constructor { variant, arguments, .. } => {
                let inner = arguments
                    .iter()
                    .map(|argument| self.view_field_path(&argument.expression))
                    .find(|path| !path.is_empty())
                    .unwrap_or_default();
                join(variant, &inner)
            }
            _ => self
                .spelled_type(expression)
                .and_then(|ty| self.type_view_path(&ty, &mut BTreeSet::new()))
                .unwrap_or_default(),
        }
    }

    fn named_view_path<'a>(
        &'a self,
        name: &str,
        searched: &mut BTreeSet<&'a str>,
    ) -> Option<String> {
        if let Some((name, definition)) = self.struct_types.get_key_value(name) {
            if !searched.insert(name) {
                return None;
            }
            return definition.fields.iter().find_map(|field| {
                if matches!(field.role, StructFieldRole::Abs | StructFieldRole::Ins) {
                    return Some(field.name.clone());
                }
                let inner = self.type_view_path(&field.ty, searched)?;
                Some(join(&field.name, &inner))
            });
        }
        let (name, definition) = self.enum_types.get_key_value(name)?;
        if !searched.insert(name) {
            return None;
        }
        definition.variants.iter().find_map(|variant| {
            let inner = match &variant.payload {
                EnumPayload::Unit => None,
                EnumPayload::Tuple(types) => {
                    types.iter().find_map(|ty| self.type_view_path(ty, searched))
                }
                EnumPayload::Struct(fields) => fields.iter().find_map(|field| {
                    let inner = self.type_view_path(&field.ty, searched)?;
                    Some(join(&field.name, &inner))
                }),
            }?;
            Some(join(&variant.name, &inner))
        })
    }

    /// The view path inside a value of `ty`: empty for a view itself (`abs T`), else the path of
    /// its declaration.
    fn type_view_path<'a>(
        &'a self,
        ty: &TypeName,
        searched: &mut BTreeSet<&'a str>,
    ) -> Option<String> {
        if ty.reference_role.is_some()
            || ty.arguments.iter().any(|argument| argument.reference_role.is_some())
        {
            return Some(String::new());
        }
        self.named_view_path(&ty.name, searched)
    }
}

fn join(outer: &str, inner: &str) -> String {
    if inner.is_empty() { outer.to_owned() } else { format!("{outer}.{inner}") }
}
