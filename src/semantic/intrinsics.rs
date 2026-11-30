use std::collections::HashSet;

use crate::ast::{
    Argument, Expr, IntrinsicKind, PrimitiveType, Role, TypeName, lookup_call_intrinsic,
    lookup_intrinsic, primitive_type,
};
use crate::lexer::SourceSpan;

use super::analyzer::Analyzer;
use super::calls::is_console_name;
use super::errors::{SemanticError, SemanticErrorKind};

/// REQ-TYPE-0014: the intrinsic names `place`, `raw_slice` and `copy` are reserved for every
/// top-level verb, like the other intrinsic names. The four console names stay unreserved
/// until the console API replaces the standard library verbs of those names.
pub(super) fn is_reserved_name(name: &str) -> bool {
    matches!(name, "allocate" | "place" | "raw_slice")
        || (lookup_intrinsic(name).is_some() && !is_console_name(name))
}

impl Analyzer {
    pub(super) fn visit_intrinsic_call(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        self.visit_intrinsic_call_with_types(callee, arguments, span, &[])
    }

    pub(super) fn visit_intrinsic_call_with_types(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        generic_arguments: &[TypeName],
    ) -> Result<bool, SemanticError> {
        let Some(kind) = lookup_call_intrinsic(callee) else { return Ok(false) };
        self.dispatch_intrinsic(kind, callee, arguments, span, generic_arguments)
    }

    fn dispatch_intrinsic(
        &mut self,
        kind: IntrinsicKind,
        callee: &str,
        arguments: &[Argument],
        span: SourceSpan,
        generic_arguments: &[TypeName],
    ) -> Result<bool, SemanticError> {
        match kind {
            IntrinsicKind::Append => self.validate_append(arguments, callee, span),
            IntrinsicKind::BufferLength => self.validate_buffer_length(arguments, callee, span),
            IntrinsicKind::Crc32 => self.validate_crc32(arguments, callee, span),
            IntrinsicKind::Crc32Matches => self.validate_crc32_matches(arguments, callee, span),
            IntrinsicKind::ValidateFixedFrame => self.validate_fixed_frame(arguments, callee, span),
            IntrinsicKind::Copy => self.validate_copy(arguments, callee, span),
            IntrinsicKind::Print
            | IntrinsicKind::Eprint
            | IntrinsicKind::Println
            | IntrinsicKind::Eprintln => self.validate_print(callee, arguments, span),
            IntrinsicKind::Drop => unreachable!("call lookup excludes statement intrinsics"),
            IntrinsicKind::SizeOf => {
                self.validate_size_of(callee, arguments, generic_arguments, span)
            }
            IntrinsicKind::AlignOf => {
                self.validate_align_of(callee, arguments, generic_arguments, span)
            }
        }
    }

    fn validate_append(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        for argument in &arguments {
            self.visit_expression(&argument.expression)?;
        }
        let handle = &arguments[0].expression;
        let parameters = IntrinsicKind::Append.spec().parameters;
        if !self.is_owner_argument(handle)
            || self.expression_type(handle) != Some(crate::ast::BuiltinType::Buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: callee.to_owned(),
                    parameter: parameters[0].to_owned(),
                },
                span: expression_span(handle),
            });
        }
        self.reject_write_to_pending_place(handle, "", expression_span(handle))?;
        self.require_append_byte_type(callee, parameters[1], &arguments[1].expression)?;
        Ok(true)
    }

    fn validate_buffer_length(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        for argument in &arguments {
            self.visit_expression(&argument.expression)?;
        }
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        Ok(true)
    }

    fn validate_size_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        if !arguments.is_empty() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let Some(type_name) = generic_arguments.first().cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "type".to_owned(),
                },
                span,
            });
        };
        self.validate_fixed_size_type(&type_name, &mut Vec::new())?;
        self.validate_type_reference(&type_name)?;
        self.inferred_expression_types.insert(
            self.expression_cache_key(span),
            TypeName::builtin("u64", Vec::new(), None, span),
        );
        Ok(true)
    }

    fn validate_align_of(
        &mut self,
        callee: &str,
        arguments: &[Argument],
        generic_arguments: &[TypeName],
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        if !arguments.is_empty() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let Some(type_name) = generic_arguments.first().cloned() else {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "type".to_owned(),
                },
                span,
            });
        };
        self.validate_fixed_size_type(&type_name, &mut Vec::new())?;
        self.validate_type_reference(&type_name)?;
        self.inferred_expression_types.insert(
            self.expression_cache_key(span),
            TypeName::builtin("u64", Vec::new(), None, span),
        );
        Ok(true)
    }

    fn validate_crc32(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        for argument in &arguments {
            self.visit_expression(&argument.expression)?;
        }
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        for argument in &arguments[1..] {
            if !self.is_integer_expression(&argument.expression) {
                return Err(SemanticError {
                    kind: SemanticErrorKind::InvalidIntrinsicArgument {
                        callee: callee.to_owned(),
                        parameter: "range".to_owned(),
                    },
                    span: expression_span(&argument.expression),
                });
            }
        }
        Ok(true)
    }

    fn validate_crc32_matches(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        for argument in &arguments {
            self.visit_expression(&argument.expression)?;
        }
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "buffer".to_owned(),
                },
                span: expression_span(buffer),
            });
        }
        if arguments[1..].iter().any(|argument| !self.is_integer_expression(&argument.expression)) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "range".to_owned(),
                },
                span,
            });
        }
        Ok(true)
    }

    fn validate_fixed_frame(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        for argument in &arguments {
            self.visit_expression(&argument.expression)?;
        }
        let buffer = &arguments[0].expression;
        if self.expression_type(buffer) != Some(crate::ast::BuiltinType::Buffer)
            || !self.is_readable_owner(buffer)
            || arguments[1..]
                .iter()
                .any(|argument| !self.is_integer_expression(&argument.expression))
        {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: "frame".to_owned(),
                },
                span,
            });
        }
        Ok(true)
    }

    fn is_integer_expression(&self, expression: &Expr) -> bool {
        if matches!(expression, Expr::Integer { .. }) {
            return true;
        }
        self.expression_type_name(expression).is_some_and(|name| {
            primitive_type(&name)
                .is_some_and(|primitive| matches!(primitive, PrimitiveType::Integer { .. }))
        })
    }

    /// REQ-COPY-0003: the written copy duplicates a value of a copy type. REQ-COPY-0006: its
    /// argument must be an `abs` view. REQ-COPY-0004, REQ-COPY-0005, REQ-COPY-0007: a type that is
    /// not a copy type, such as a buffer or any type with a cleanup obligation, is rejected
    /// (REQ-DIAG-0002).
    /// REQ-COPY-0015, REQ-COPY-0024, REQ-COPY-0025: a pack that is not `meta copy` is rejected and
    /// an array is a copy type when its elements are. REQ-COPY-0020, REQ-COPY-0021, REQ-COPY-0022:
    /// the copy of a scalar is an owned value.
    fn validate_copy(
        &mut self,
        arguments: &[Argument],
        callee: &str,
        span: SourceSpan,
    ) -> Result<bool, SemanticError> {
        let arguments = self.bind_intrinsic_arguments(callee, arguments, span)?;
        let argument = arguments[0];
        self.visit_expression(&argument.expression)?;
        if argument.role != Some(Role::Abs) || !self.is_readable_owner(&argument.expression) {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidArgumentRole {
                    callee: callee.to_owned(),
                    parameter: IntrinsicKind::Copy.spec().parameters[0].to_owned(),
                },
                span: expression_span(&argument.expression),
            });
        }
        let type_name = self
            .expression_type_name(&argument.expression)
            .map(|name| self.normalize_imported_type_key(&name));
        // An array of copy types is a copy type (ADR-0124); its type carries the
        // element type and the capacity, which the copy keeps.
        let array_type = self
            .resolved_type_name(&argument.expression)
            .filter(|resolved| resolved.name == "Array" && self.type_is_copy(resolved));
        let copyable = array_type.is_some()
            || type_name.as_deref().is_some_and(|name| self.named_type_is_copy_operand(name));
        if !copyable {
            return Err(SemanticError {
                kind: SemanticErrorKind::InvalidIntrinsicArgument {
                    callee: callee.to_owned(),
                    parameter: IntrinsicKind::Copy.spec().parameters[0].to_owned(),
                },
                span: expression_span(&argument.expression),
            });
        }
        // The copy has the type of its operand, including the type arguments
        // of a generic `meta copy` declaration.
        let head = type_name.as_deref().and_then(|name| name.split('[').next()).unwrap_or("");
        let aggregate = self.struct_types.contains_key(head)
            || self.enum_types.contains_key(head)
            || self.pack_types.contains_key(head);
        let result_type = (aggregate.then(|| self.resolved_type_name(&argument.expression)))
            .flatten()
            .or(array_type)
            .or_else(|| type_name.map(|name| TypeName::builtin(name, Vec::new(), None, span)));
        if let Some(result_type) = result_type {
            self.inferred_expression_types.insert(self.expression_cache_key(span), result_type);
        }
        Ok(true)
    }

    fn require_append_byte_type(
        &self,
        callee: &str,
        parameter: &str,
        expression: &Expr,
    ) -> Result<(), SemanticError> {
        let is_integer = self.expression_type_name(expression).is_some_and(|name| {
            name == "Int"
                || primitive_type(&name)
                    .is_some_and(|primitive| matches!(primitive, PrimitiveType::Integer { .. }))
        });
        if is_integer {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::InvalidIntrinsicArgument {
                callee: callee.to_owned(),
                parameter: parameter.to_owned(),
            },
            span: expression_span(expression),
        })
    }

    fn bind_intrinsic_arguments<'a>(
        &self,
        callee: &str,
        arguments: &'a [Argument],
        span: SourceSpan,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        let parameter_names = lookup_call_intrinsic(callee)
            .expect("intrinsic call should resolve before argument binding")
            .spec()
            .parameters;
        self.validate_intrinsic_shape(callee, arguments, parameter_names, span)?;
        let named = arguments.iter().any(|argument| argument.name.is_some());
        if !named {
            return Ok(arguments.iter().collect());
        }
        self.bind_named_intrinsic_arguments(callee, arguments, parameter_names, span)
    }

    pub(in crate::semantic) fn validate_intrinsic_shape(
        &self,
        callee: &str,
        arguments: &[Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if arguments.len() != parameter_names.len() {
            return Err(SemanticError {
                kind: SemanticErrorKind::WrongArgumentCount { callee: callee.to_owned() },
                span,
            });
        }
        let named = arguments.iter().any(|argument| argument.name.is_some());
        let positional = arguments.iter().any(|argument| argument.name.is_none());
        if named && positional {
            return Err(SemanticError {
                kind: SemanticErrorKind::MixedArgumentModes { callee: callee.to_owned() },
                span,
            });
        }
        Ok(())
    }

    pub(in crate::semantic) fn bind_named_intrinsic_arguments<'a>(
        &self,
        callee: &str,
        arguments: &'a [Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<Vec<&'a Argument>, SemanticError> {
        self.validate_named_intrinsic_arguments(callee, arguments, parameter_names, span)?;
        let mut ordered = Vec::with_capacity(parameter_names.len());
        for parameter_name in parameter_names {
            let Some(argument) =
                arguments.iter().find(|argument| argument.name.as_deref() == Some(*parameter_name))
            else {
                return Err(SemanticError {
                    kind: SemanticErrorKind::UnknownParameter {
                        callee: callee.to_owned(),
                        name: parameter_name.to_string(),
                    },
                    span,
                });
            };
            ordered.push(argument);
        }
        Ok(ordered)
    }

    fn validate_named_intrinsic_arguments(
        &self,
        callee: &str,
        arguments: &[Argument],
        parameter_names: &[&str],
        span: SourceSpan,
    ) -> Result<(), SemanticError> {
        if let Some(name) = arguments.iter().find_map(|argument| {
            argument.name.as_deref().filter(|name| !parameter_names.contains(name))
        }) {
            return Err(SemanticError {
                kind: SemanticErrorKind::UnknownParameter {
                    callee: callee.to_owned(),
                    name: name.to_owned(),
                },
                span,
            });
        }
        let unique_names = arguments
            .iter()
            .filter_map(|argument| argument.name.as_deref())
            .collect::<HashSet<_>>();
        if unique_names.len() == arguments.len() {
            return Ok(());
        }
        Err(SemanticError {
            kind: SemanticErrorKind::DuplicateArgument { name: "intrinsic parameter".to_owned() },
            span,
        })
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
        | Expr::Cast { span, .. }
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
        | Expr::If { span, .. } => *span,
    }
}
