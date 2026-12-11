use std::collections::BTreeSet;

use crate::ast::{Expr, ReturnAccess, TypeName};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::errors::{SemanticError, SemanticErrorKind};
use super::model::{Origin, OriginRecord, OriginRoot};

impl Analyzer {
    /// REQ-VIEW-0058: an `abs self` receiver is the source. REQ-VIEW-0060: a scalar is not an origin.
    pub(super) fn initialize_origin_parameter_map(&mut self, parameters: &[crate::ast::Param]) {
        self.current_abs_origins.clear();
        for (index, parameter) in parameters.iter().enumerate() {
            let number = self.is_numeric_parameter(&parameter.ty.name);
            if parameter.role == crate::ast::Role::Abs && !number && is_view_source(&parameter.ty) {
                self.current_abs_origins.insert(parameter.name.clone(), index);
            }
        }
    }

    /// REQ-VIEW-0062: a parameter, a field of it or a view call on it keeps its origin. REQ-VIEW-0063: a
    /// value derived from a local owner has none. REQ-VIEW-0065: only `raw_slice` and a verb declared
    /// `-> abs` preserve the origin of their arguments. REQ-VIEW-0072: nested views keep the root origin.
    /// REQ-OWN-0081: the explicit `raw_slice(buffer: abs b, ..)` keeps the origin of `b`.
    /// REQ-VIEW-0092: so an `abs` binding of it freezes `b`, and a view of it keeps `b` as its root.
    pub(super) fn origin_of(&self, expression: &Expr) -> Origin {
        match expression {
            Expr::Identifier { name, span } => self.binding_origin(name, *span),
            Expr::Borrow { expression, .. } | Expr::Grouping { expression, .. } => {
                self.origin_of(expression)
            }
            Expr::Try { expression, .. } => self.origin_of(expression),
            Expr::FieldAccess { object, .. } => derive_from(self.origin_of(object)),
            Expr::Index { target, .. } => derive_from(self.origin_of(target)),
            Expr::Call { callee, arguments, .. } => {
                if self.makes_raw_slice_view(callee)
                    && let Some(buffer) = arguments.first()
                {
                    return derive_from(self.origin_of(&buffer.expression));
                }
                let Some(signature) = self.signatures.get(callee) else { return Origin::Unknown };
                if signature.return_access != Some(ReturnAccess::Abs) {
                    return Origin::None;
                }
                self.origin_from_abs_call(arguments.iter().map(|argument| &argument.expression))
            }
            Expr::Binary { left, right, .. } => {
                combine([self.origin_of(left), self.origin_of(right)])
            }
            Expr::Unary { expression, .. } | Expr::Cast { expression, .. } => {
                self.origin_of(expression)
            }
            // A constructor builds a value of its own, so no origin of its payload
            // is tracked.
            Expr::Case { .. } | Expr::If { .. } | Expr::Constructor { .. } => Origin::Unknown,
            Expr::DottedCall { .. } => crate::semantic::dotted_call_reached_analysis(),
            Expr::BufferLiteral { .. }
            | Expr::BoolLiteral { .. }
            | Expr::Integer { .. }
            | Expr::FloatLiteral { .. }
            | Expr::StringLiteral { .. }
            | Expr::StructLit { .. } => Origin::None,
        }
    }

    /// Whether a call of `callee` is the intrinsic `raw_slice`, whose result is an `abs` view of
    /// its buffer argument; a verb the program declares under that name is an ordinary call.
    pub(super) fn makes_raw_slice_view(&self, callee: &str) -> bool {
        callee == "raw_slice" && !self.signatures.contains_key(callee)
    }

    pub(super) fn record_origin(&mut self, expression: &Expr) -> Origin {
        let origin = self.origin_of(expression);
        self.model
            .expression_origins
            .push(OriginRecord { span: expression_span(expression), origin: origin.clone() });
        origin
    }

    /// REQ-VIEW-0057, REQ-VIEW-0059: an `abs` return has exactly one non-scalar `abs` source parameter.
    /// REQ-VIEW-0061: two or more are rejected. REQ-VIEW-0064: an unknown, local or mixed origin is rejected.
    /// REQ-VIEW-0093: a view made by `raw_slice` is returned under the same rule.
    pub(super) fn validate_abs_return(&self, expression: &Expr) -> Result<(), SemanticError> {
        if self.current_abs_origins.len() != 1 {
            return Err(abs_origin_error(
                "an abs return requires exactly one non-scalar abs parameter",
                expression,
            ));
        }
        let expected = *self.current_abs_origins.values().next().expect("one origin");
        let origin = self.origin_of(expression);
        let valid = matches!(origin, Origin::AbsParameter { parameter_index } if parameter_index == expected)
            || matches!(origin, Origin::Derived { root_parameter } if root_parameter == expected);
        if valid {
            return Ok(());
        }
        let reason = match origin {
            Origin::Multiple { .. } => "the returned view has multiple origins",
            Origin::Unknown => "the returned view has an unknown origin",
            Origin::None | Origin::Binding { .. } => {
                "the returned view has no abs parameter origin"
            }
            _ => "the returned view does not preserve its abs parameter origin",
        };
        Err(abs_origin_error(reason, expression))
    }

    fn binding_origin(&self, name: &str, span: SourceSpan) -> Origin {
        let Some(index) = self.binding(name, span).ok() else { return Origin::Unknown };
        self.binding_origins.get(&index).cloned().unwrap_or_else(|| {
            self.current_abs_origins.get(name).copied().map_or_else(
                || {
                    matches!(
                        self.model.bindings[index].role,
                        crate::ast::Role::Erg | crate::ast::Role::Dat
                    )
                    .then_some(Origin::Binding { binding_index: index })
                    .unwrap_or(Origin::None)
                },
                |parameter_index| Origin::AbsParameter { parameter_index },
            )
        })
    }

    pub(super) fn origin_binding_index(&self, origin: &Origin) -> Option<usize> {
        match origin {
            Origin::Binding { binding_index } => Some(*binding_index),
            _ => None,
        }
    }

    fn origin_from_abs_call<'a>(&self, expressions: impl Iterator<Item = &'a Expr>) -> Origin {
        combine(expressions.map(|expression| self.origin_of(expression)))
    }
}

fn is_view_source(type_name: &TypeName) -> bool {
    !matches!(type_name.name.as_str(), "Int" | "Bool" | "String")
}

pub(super) fn derive_from(origin: Origin) -> Origin {
    match origin {
        Origin::AbsParameter { parameter_index }
        | Origin::Derived { root_parameter: parameter_index } => {
            Origin::Derived { root_parameter: parameter_index }
        }
        other => other,
    }
}

pub(super) fn combine<I>(origins: I) -> Origin
where
    I: IntoIterator<Item = Origin>,
{
    let mut roots = BTreeSet::new();
    let mut saw_unknown = false;
    for origin in origins {
        match origin {
            Origin::AbsParameter { parameter_index }
            | Origin::Derived { root_parameter: parameter_index } => {
                roots.insert(OriginRoot::Parameter(parameter_index));
            }
            Origin::Binding { binding_index } => {
                roots.insert(OriginRoot::Binding(binding_index));
            }
            Origin::Unknown => saw_unknown = true,
            Origin::Multiple { roots: nested } => roots.extend(nested),
            Origin::None => {}
        }
    }
    if roots.len() > 1 {
        return Origin::Multiple { roots: roots.into_iter().collect() };
    }
    if saw_unknown {
        return Origin::Unknown;
    }
    match roots.into_iter().next() {
        Some(OriginRoot::Parameter(root_parameter)) => Origin::Derived { root_parameter },
        Some(OriginRoot::Binding(binding_index)) => Origin::Binding { binding_index },
        None => Origin::None,
    }
}

fn abs_origin_error(reason: &str, expression: &Expr) -> SemanticError {
    SemanticError {
        kind: SemanticErrorKind::InvalidAbsReturnOrigin { reason: reason.to_owned() },
        span: expression_span(expression),
    }
}

fn expression_span(expression: &Expr) -> SourceSpan {
    match expression {
        Expr::Identifier { span, .. }
        | Expr::Integer { span, .. }
        | Expr::BoolLiteral { span, .. }
        | Expr::BufferLiteral { span, .. }
        | Expr::FloatLiteral { span, .. }
        | Expr::StringLiteral { span, .. }
        | Expr::Grouping { span, .. }
        | Expr::Unary { span, .. }
        | Expr::Binary { span, .. }
        | Expr::Borrow { span, .. }
        | Expr::Try { span, .. }
        | Expr::Call { span, .. }
        | Expr::DottedCall { span, .. }
        | Expr::Constructor { span, .. }
        | Expr::StructLit { span, .. }
        | Expr::FieldAccess { span, .. }
        | Expr::Index { span, .. }
        | Expr::Case { span, .. }
        | Expr::Cast { span, .. }
        | Expr::If { span, .. } => *span,
    }
}
